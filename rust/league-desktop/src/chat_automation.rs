//! Decisions for opt-in chat automation. The monitor owns reads and sends.

use crate::{
    aram_automation::SelectionScope, client_discovery::ClientInstance, lcu::GameflowSession,
};
use maxgamestudio_league_core::known_puuid;
use serde_json::Value;
use std::collections::VecDeque;

const DRAFT_HISTORY_LIMIT: usize = 64;
const MESSAGE_HISTORY_LIMIT: usize = 512;
const MAX_CHAT_ID_BYTES: usize = 256;

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct ChatOptions {
    pub(super) team_side_enabled: bool,
    pub(super) team_side_visible: bool,
    pub(super) reply_enabled: bool,
    pub(super) reply_on_away: bool,
    pub(super) reply_text: String,
}

impl ChatOptions {
    pub(super) fn from_saved(gameflow: &Value, misc: &Value) -> Self {
        Self {
            team_side_enabled: gameflow["autoSendARAMTeamSideEnabled"] == true,
            team_side_visible: gameflow["autoSendARAMTeamSideVisibleToTeam"] == true,
            reply_enabled: misc["autoReplyEnabled"] == true,
            reply_on_away: misc["autoReplyEnableOnAway"] == true,
            reply_text: misc["autoReplyText"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ChatOwner {
    pub(super) instance: ClientInstance,
    pub(super) player: String,
    pub(super) summoner_id: Option<u64>,
}

impl ChatOwner {
    fn valid(&self) -> bool {
        known_puuid(Some(&self.player)).is_some()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ChatSend {
    pub(super) conversation_id: String,
    pub(super) body: String,
    pub(super) message_type: &'static str,
}

#[derive(Clone)]
pub(super) struct IncomingMessage {
    conversation_id: String,
    message_id: String,
    sender_summoner_id: u64,
}

impl IncomingMessage {
    pub(super) fn from_event(uri: &str, event_type: &str, data: &Value) -> Option<Self> {
        if event_type != "Create" || data["type"] != "chat" || data["isHistorical"] != false {
            return None;
        }
        let route = uri.strip_prefix("/lol-chat/v1/conversations/")?;
        let (conversation, message) = route.split_once("/messages/")?;
        let conversation_id = decode_chat_id(conversation)?;
        let message_id = decode_chat_id(message)?;
        // In a private conversation the peer is also the conversation ID. Reject
        // outgoing echoes, room messages, malformed routes and historical data.
        if data["id"].as_str()? != message_id
            || data["fromId"].as_str()? != conversation_id
            || data["body"].as_str()?.trim().is_empty()
        {
            return None;
        }
        let sender_summoner_id = data["fromSummonerId"].as_u64().filter(|&id| id > 0)?;
        Some(Self {
            conversation_id,
            message_id,
            sender_summoner_id,
        })
    }
}

// IDs are opaque path segments. Accept the LCU's ordinary ASCII IDs and encoded
// versions of those IDs without permitting route separators or query fragments.
fn valid_chat_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_CHAT_ID_BYTES
        && id != "."
        && id != ".."
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.@:+".contains(&b))
}

fn decode_chat_id(encoded: &str) -> Option<String> {
    if encoded.len() > MAX_CHAT_ID_BYTES * 3 {
        return None;
    }
    let mut result = Vec::with_capacity(encoded.len());
    let mut bytes = encoded.bytes();
    while let Some(byte) = bytes.next() {
        let decoded = if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        };
        result.push(decoded);
    }
    let id = String::from_utf8(result).ok()?;
    valid_chat_id(&id).then_some(id)
}

fn selection_conversation<'a>(selection: &Value, conversations: &'a Value) -> Option<&'a str> {
    let expected = selection["chatDetails"]["multiUserChatId"]
        .as_str()
        .filter(|id| !id.is_empty());
    let mut candidates = conversations.as_array()?.iter().filter_map(|conversation| {
        let id = conversation["id"].as_str()?;
        (conversation["type"] == "championSelect"
            && id.contains("lol-champ-select")
            && valid_chat_id(id)
            && expected.is_none_or(|expected| {
                id == expected || id.split_once('@').is_some_and(|(name, _)| name == expected)
            }))
        .then_some(id)
    });
    let id = candidates.next()?;
    candidates.next().is_none().then_some(id)
}

#[derive(Default)]
pub(super) struct ChatAutomation {
    sent_drafts: VecDeque<(ClientInstance, String, u64)>,
    seen_messages: VecDeque<(ClientInstance, String, String, String)>,
}

impl ChatAutomation {
    pub(super) fn team_side(
        &mut self,
        owner: &ChatOwner,
        options: &ChatOptions,
        flow: &GameflowSession,
        selection: &Value,
        conversations: &Value,
        region: Option<&str>,
    ) -> Option<ChatSend> {
        if !options.team_side_enabled || !owner.valid() || selection["benchEnabled"] != true {
            return None;
        }
        let scope = SelectionScope::from_sample(owner.instance, flow, selection)?;
        if !scope.matches_player(selection, &owner.player) {
            return None;
        }
        let game = flow.game_data.as_ref()?.game_id?;
        let cell = selection["localPlayerCellId"].as_i64()?;
        let mut local_rows = selection["myTeam"]
            .as_array()?
            .iter()
            .filter(|row| row["cellId"].as_i64() == Some(cell));
        let local = local_rows.next()?;
        if local_rows.next().is_some() {
            return None;
        }
        if local["summonerId"]
            .as_u64()
            .filter(|&id| id > 0)
            .zip(owner.summoner_id)
            .is_some_and(|(row, own)| row != own)
        {
            return None;
        }
        let message = match (local["team"].as_u64()?, region == Some("TW2")) {
            (1, false) => "本局游戏你的队伍位于 🟦蓝色方 (↙️ 左下侧)",
            (2, false) => "本局游戏你的队伍位于 🟥红色方 (↗️ 右上侧)",
            (1, true) => "本局遊戲你的隊伍位於 🟦藍色方 (↙️ 左下側)",
            (2, true) => "本局遊戲你的隊伍位於 🟥紅色方 (↗️ 右上側)",
            _ => return None,
        };
        let id = selection_conversation(selection, conversations)?;
        let key = (owner.instance, owner.player.clone(), game);
        if !remember(&mut self.sent_drafts, key, DRAFT_HISTORY_LIMIT) {
            return None;
        }
        let (body, message_type) = if options.team_side_visible {
            (message.to_owned(), "chat")
        } else {
            (format!("[HKsLGT] {message}"), "celebration")
        };
        Some(ChatSend {
            conversation_id: id.to_owned(),
            body,
            message_type,
        })
    }

    pub(super) fn private_reply(
        &mut self,
        owner: &ChatOwner,
        options: &ChatOptions,
        chat_me: &Value,
        event: &IncomingMessage,
    ) -> Option<ChatSend> {
        let own_id = owner.summoner_id.filter(|&id| id > 0)?;
        if !owner.valid()
            || event.sender_summoner_id == own_id
            || chat_me["id"].as_str() == Some(event.conversation_id.as_str())
            || known_puuid(chat_me["puuid"].as_str()).is_some_and(|id| id != owner.player)
            || chat_me["summonerId"]
                .as_u64()
                .filter(|&id| id > 0)
                .is_some_and(|id| id != own_id)
        {
            return None;
        }
        let key = (
            owner.instance,
            owner.player.clone(),
            event.conversation_id.clone(),
            event.message_id.clone(),
        );
        // An incoming event gets one decision, including when the feature is
        // disabled. Claim before sending, so an uncertain HTTP result cannot
        // cause the same message to be sent again.
        if !remember(&mut self.seen_messages, key, MESSAGE_HISTORY_LIMIT)
            || !options.reply_enabled
            || options.reply_text.trim().is_empty()
            || (options.reply_on_away && chat_me["availability"] != "away")
        {
            return None;
        }
        Some(ChatSend {
            conversation_id: event.conversation_id.clone(),
            body: options.reply_text.clone(),
            message_type: "chat",
        })
    }
}

fn remember<T: PartialEq>(history: &mut VecDeque<T>, key: T, limit: usize) -> bool {
    if history.contains(&key) {
        return false;
    }
    if history.len() == limit {
        history.pop_front();
    }
    history.push_back(key);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn owner() -> ChatOwner {
        ChatOwner {
            instance: ClientInstance {
                pid: 42,
                created_at: 1,
            },
            player: "owner".to_owned(),
            summoner_id: Some(42),
        }
    }

    fn draft(game_id: u64, queue: u64, team: u64) -> (GameflowSession, Value, Value) {
        let mode = if queue == 2400 { "KIWI" } else { "ARAM" };
        let flow = serde_json::from_value(json!({
            "phase":"ChampSelect", "gameData": {
                "gameId":game_id, "queue":{"id":queue,"gameMode":mode,"type":mode},
                "isCustomGame":false
            }, "map":{"gameMode":mode}
        }))
        .unwrap();
        let selection = json!({
            "gameId":game_id, "queueId":queue, "benchEnabled":true,
            "isCustomGame":false, "isSpectating":false, "localPlayerCellId":0,
            "myTeam":[{"cellId":0,"puuid":"owner","team":team}]
        });
        let conversations = json!([{
            "type":"championSelect", "id":format!("lol-champ-select-{game_id}@fixture")
        }]);
        (flow, selection, conversations)
    }

    fn incoming_data(id: &str) -> Value {
        json!({"id":id,"type":"chat","fromId":"peer@fixture", "fromSummonerId":99,
            "isHistorical":false,"body":"hello"})
    }

    fn message(id: &str) -> IncomingMessage {
        IncomingMessage::from_event(
            &format!("/lol-chat/v1/conversations/peer%40fixture/messages/{id}"),
            "Create",
            &incoming_data(id),
        )
        .unwrap()
    }

    fn chat_me() -> Value {
        json!({"puuid":"owner","summonerId":42,"id":"owner@fixture","availability":"away"})
    }

    #[test]
    fn settings_are_opt_in_with_independent_visibility_and_away_flags() {
        let disabled = ChatOptions::from_saved(&Value::Null, &Value::Null);
        assert!(disabled == ChatOptions::default());
        let enabled = ChatOptions::from_saved(
            &json!({"autoSendARAMTeamSideEnabled":true,"autoSendARAMTeamSideVisibleToTeam":true}),
            &json!({"autoReplyEnabled":true,"autoReplyEnableOnAway":true,"autoReplyText":"稍后回复"}),
        );
        assert!(enabled.team_side_enabled && enabled.team_side_visible);
        assert!(enabled.reply_enabled && enabled.reply_on_away);
        assert_eq!(enabled.reply_text, "稍后回复");
    }

    #[test]
    fn side_notice_is_once_per_game_and_uses_correct_visibility_and_region() {
        let mut state = ChatAutomation::default();
        let mut options = ChatOptions::default();
        let (flow, select, rooms) = draft(8521, 450, 1);
        let owner = owner();
        assert!(state
            .team_side(&owner, &options, &flow, &select, &rooms, None)
            .is_none());
        options.team_side_enabled = true;
        let effect = state
            .team_side(&owner, &options, &flow, &select, &rooms, None)
            .unwrap();
        assert_eq!(effect.conversation_id, "lol-champ-select-8521@fixture");
        assert_eq!(effect.message_type, "celebration");
        assert!(effect.body.starts_with("[HKsLGT] ") && effect.body.contains("蓝色方"));
        options.team_side_visible = true;
        assert!(state
            .team_side(&owner, &options, &flow, &select, &rooms, None)
            .is_none());

        let (new_flow, new_select, new_rooms) = draft(8522, 2400, 2);
        let effect = state
            .team_side(
                &owner,
                &options,
                &new_flow,
                &new_select,
                &new_rooms,
                Some("TW2"),
            )
            .unwrap();
        assert_eq!(effect.message_type, "chat");
        assert!(effect.body.starts_with("本局遊戲") && effect.body.contains("紅色方"));
        assert!(state
            .team_side(&owner, &options, &flow, &select, &rooms, None)
            .is_none());
    }

    #[test]
    fn side_notice_rejects_unknown_owner_wrong_queue_side_or_room() {
        let mut state = ChatAutomation::default();
        let options = ChatOptions {
            team_side_enabled: true,
            ..Default::default()
        };
        let owner = owner();
        let (flow, select, rooms) = draft(8521, 450, 1);
        for (key, value) in [
            ("benchEnabled", json!(false)),
            ("queueId", json!(2400)),
            ("gameId", json!(8522)),
            ("isSpectating", json!(true)),
            ("localPlayerCellId", json!(2)),
        ] {
            let mut bad = select.clone();
            bad[key] = value;
            assert!(
                state
                    .team_side(&owner, &options, &flow, &bad, &rooms, None)
                    .is_none(),
                "{key}"
            );
        }
        let mut bad = select.clone();
        bad["myTeam"][0]["puuid"] = json!("other");
        assert!(state
            .team_side(&owner, &options, &flow, &bad, &rooms, None)
            .is_none());
        bad = select.clone();
        bad["myTeam"][0]["team"] = json!(100);
        assert!(state
            .team_side(&owner, &options, &flow, &bad, &rooms, None)
            .is_none());
        bad = select.clone();
        bad["chatDetails"] = json!({"multiUserChatId":"lol-champ-select-8522"});
        assert!(state
            .team_side(&owner, &options, &flow, &bad, &rooms, None)
            .is_none());
        assert!(state
            .team_side(
                &owner,
                &options,
                &flow,
                &select,
                &json!([rooms[0], rooms[0]]),
                None
            )
            .is_none());
        let (wrong_flow, wrong_select, wrong_rooms) = draft(8521, 420, 1);
        assert!(state
            .team_side(
                &owner,
                &options,
                &wrong_flow,
                &wrong_select,
                &wrong_rooms,
                None
            )
            .is_none());
        assert!(state
            .team_side(&owner, &options, &flow, &select, &rooms, None)
            .is_some());
    }

    #[test]
    fn incoming_message_requires_a_new_private_message_on_a_safe_route() {
        let uri = "/lol-chat/v1/conversations/peer%40fixture/messages/message-1";
        let source = incoming_data("message-1");
        assert!(IncomingMessage::from_event(uri, "Create", &source).is_some());
        for kind in ["Update", "Delete"] {
            assert!(IncomingMessage::from_event(uri, kind, &source).is_none());
        }
        for (key, value) in [
            ("type", json!("groupchat")),
            ("fromSummonerId", json!(0)),
            ("fromId", json!("owner@fixture")),
            ("id", json!("another-message")),
            ("isHistorical", json!(true)),
            ("isHistorical", Value::Null),
            ("body", json!("")),
        ] {
            let mut bad = source.clone();
            bad[key] = value;
            assert!(
                IncomingMessage::from_event(uri, "Create", &bad).is_none(),
                "{key}"
            );
        }
        for invalid_route in [
            "/lol-chat/v1/conversations/%2f/messages/message-1",
            "/lol-chat/v1/conversations/peer%40fixture/messages/message-1/other",
            "/lol-chat/v1/conversations/%2e%2e/messages/message-1",
            "/lol-chat/v1/conversations/peer%ZZfixture/messages/message-1",
            "/lol-chat/v1/conversations/peer%40fixture/messages/message-1?query",
        ] {
            assert!(IncomingMessage::from_event(invalid_route, "Create", &source).is_none());
        }
    }

    #[test]
    fn private_reply_checks_away_opt_in_and_deduplicates_even_after_settings_change() {
        let mut state = ChatAutomation::default();
        let owner = owner();
        let mut options = ChatOptions {
            reply_text: "稍后回复".to_owned(),
            ..Default::default()
        };
        let me = chat_me();
        assert!(state
            .private_reply(&owner, &options, &me, &message("m1"))
            .is_none());
        options.reply_enabled = true;
        assert!(state
            .private_reply(&owner, &options, &me, &message("m1"))
            .is_none());
        options.reply_on_away = true;
        let mut online = me.clone();
        online["availability"] = json!("chat");
        assert!(state
            .private_reply(&owner, &options, &online, &message("m2"))
            .is_none());
        assert!(state
            .private_reply(&owner, &options, &me, &message("m2"))
            .is_none());
        let effect = state
            .private_reply(&owner, &options, &me, &message("m3"))
            .unwrap();
        assert_eq!(effect.conversation_id, "peer@fixture");
        assert_eq!(effect.body, "稍后回复");
        assert_eq!(effect.message_type, "chat");
        assert!(state
            .private_reply(&owner, &options, &me, &message("m3"))
            .is_none());
        options.reply_on_away = false;
        assert!(state
            .private_reply(&owner, &options, &online, &message("m4"))
            .is_some());
        options.reply_text = "   ".to_owned();
        assert!(state
            .private_reply(&owner, &options, &me, &message("m5"))
            .is_none());
    }

    #[test]
    fn private_reply_rejects_self_echo_and_contradictory_owner_and_scopes_dedup() {
        let mut state = ChatAutomation::default();
        let options = ChatOptions {
            reply_enabled: true,
            reply_text: "Reply".to_owned(),
            ..Default::default()
        };
        let owner = owner();
        let me = chat_me();
        let mut echo = message("echo");
        echo.sender_summoner_id = 42;
        assert!(state.private_reply(&owner, &options, &me, &echo).is_none());
        let mut other_me = me.clone();
        other_me["puuid"] = json!("another-owner");
        assert!(state
            .private_reply(&owner, &options, &other_me, &message("m1"))
            .is_none());
        let mut unknown_owner = owner.clone();
        unknown_owner.summoner_id = None;
        assert!(state
            .private_reply(&unknown_owner, &options, &me, &message("m1"))
            .is_none());
        assert!(state
            .private_reply(&owner, &options, &me, &message("m1"))
            .is_some());
        let mut next_client = owner.clone();
        next_client.instance.created_at = 2;
        assert!(state
            .private_reply(&next_client, &options, &me, &message("m1"))
            .is_some());
        assert!(state
            .private_reply(&owner, &options, &me, &message("m1"))
            .is_none());
    }

    #[test]
    fn history_is_bounded() {
        let mut state = ChatAutomation::default();
        let options = ChatOptions {
            reply_enabled: true,
            reply_text: "Reply".to_owned(),
            ..Default::default()
        };
        let owner = owner();
        let me = chat_me();
        for n in 0..MESSAGE_HISTORY_LIMIT + 2 {
            assert!(state
                .private_reply(&owner, &options, &me, &message(&format!("id-{n}")))
                .is_some());
        }
        assert_eq!(state.seen_messages.len(), MESSAGE_HISTORY_LIMIT);
        assert!(state
            .private_reply(&owner, &options, &me, &message("id-3"))
            .is_none());
        let options = ChatOptions {
            team_side_enabled: true,
            ..Default::default()
        };
        for n in 1..=(DRAFT_HISTORY_LIMIT as u64 + 2) {
            let (flow, select, rooms) = draft(n, 450, 1);
            assert!(state
                .team_side(&owner, &options, &flow, &select, &rooms, None)
                .is_some());
        }
        assert_eq!(state.sent_drafts.len(), DRAFT_HISTORY_LIMIT);
    }
}
