use maxgamestudio_league_core::{aram_queue::AramMode, known_puuid};
use serde_json::{json, Value};
use std::{
    collections::{hash_map::RandomState, HashSet},
    hash::BuildHasher,
};

/// A decision based on a fresh observation. The caller owns transport, account
/// isolation and revalidation if the client changes before sending the request.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum LobbyEffect {
    Accept(String),
    Decline(String),
    Promote(u64),
    Invite(u64),
}

#[derive(Default)]
pub(super) struct LobbyAutomation {
    party_id: Option<String>,
    promotion_pending: Option<u64>,
    handled_invitations: HashSet<String>,
}

impl LobbyAutomation {
    /// Polling equivalent of the original invitation controller. A missing read
    /// is unknown and must not be interpreted as an empty lobby or friend list.
    pub(super) fn update(
        &mut self,
        phase: &str,
        lobby: Option<&Value>,
        invitations: Option<&Value>,
        friends: Option<&Value>,
        presence: Option<&str>,
        settings: &Value,
        selected: &mut Vec<String>,
    ) -> Vec<LobbyEffect> {
        self.observe_party(phase, lobby, selected);

        if let Some(invitations) = invitations.and_then(Value::as_array) {
            // One response per invitation while it remains pending, including
            // an uncertain transport result. A confirmed new invitation can
            // still be handled.
            self.handled_invitations.retain(|id| {
                invitations.iter().any(|invite| {
                    invite["invitationId"].as_str() == Some(id.as_str())
                        && invite["state"] == "Pending"
                })
            });

            let phase_eligible = match phase {
                "None" => lobby.is_none_or(|room| room.is_null() || valid_lobby(room)),
                "Lobby" => lobby.is_some_and(valid_lobby),
                _ => false,
            };
            let presence_eligible = settings["rejectInvitationWhenAway"] != true
                || matches!(
                    presence,
                    Some("chat" | "dnd" | "offline" | "mobile" | "online" | "spectating")
                );
            if phase_eligible
                && presence_eligible
                && settings["autoHandleInvitationsEnabled"] == true
            {
                if let Some((id, accept)) = preferred_invitation(invitations, settings) {
                    // Never accept multiple invitations from one unchanged
                    // observation, since accepting changes the lobby.
                    if self.handled_invitations.insert(id.to_owned()) {
                        return vec![if accept {
                            LobbyEffect::Accept(id.to_owned())
                        } else {
                            LobbyEffect::Decline(id.to_owned())
                        }];
                    }
                    if accept {
                        return Vec::new();
                    }
                }
            }
        }

        let Some(lobby) = lobby.filter(|room| phase == "Lobby" && valid_lobby(room)) else {
            return Vec::new();
        };
        if party_id(lobby).is_none() {
            return Vec::new();
        }
        let local = &lobby["localMember"];
        let (Some(local_id), Some(members)) = (summoner_id(local), lobby["members"].as_array())
        else {
            return Vec::new();
        };
        if !members
            .iter()
            .any(|member| summoner_id(member) == Some(local_id))
        {
            return Vec::new();
        }

        // A teammate can leave before promotion reaches LCU. Only rearm on
        // loss of leadership or a complete roster missing the previous target.
        if local["isLeader"] == false
            || self.promotion_pending.is_some_and(|target| {
                members
                    .iter()
                    .all(|m| summoner_id(m).is_some_and(|id| id != target))
            })
        {
            self.promotion_pending = None;
        }
        if self.promotion_pending.is_none()
            && local["isLeader"] == true
            && settings["autoSkipLeaderEnabled"] == true
        {
            if let Some(target) = promotion_target(members, local_id, puuid(local)) {
                self.promotion_pending = Some(target);
                return vec![LobbyEffect::Promote(target)];
            }
        }

        let Some(friends) = friends.and_then(Value::as_array) else {
            return Vec::new();
        };
        if friends.iter().all(Value::is_object) {
            // The complete roster no longer contains deleted friends.
            selected.retain(|selected| {
                friends
                    .iter()
                    .any(|friend| puuid(friend) == Some(selected.as_str()))
            });
        }
        if local["allowedInviteOthers"] != true || lobby["gameConfig"]["isLobbyFull"] == true {
            return Vec::new();
        }
        if members
            .iter()
            .any(|member| summoner_id(member).is_none() && member["isBot"] != true)
        {
            return Vec::new();
        }

        for friend in friends {
            let (Some(id), Some(friend_puuid)) = (summoner_id(friend), puuid(friend)) else {
                continue;
            };
            if friend["availability"] != "chat"
                || !selected.iter().any(|selected| selected == friend_puuid)
                || friends
                    .iter()
                    .filter(|other| puuid(other) == Some(friend_puuid))
                    .count()
                    != 1
                || members.iter().any(|member| {
                    summoner_id(member) == Some(id) || puuid(member) == Some(friend_puuid)
                })
                || id == local_id
            {
                continue;
            }

            // A scheduled invitation is one-shot (also on request failure).
            // Pending outgoing invitations already fulfill the schedule.
            selected.retain(|selected| selected != friend_puuid);
            let already_pending = lobby["invitations"].as_array().is_some_and(|outgoing| {
                outgoing.iter().any(|invite| {
                    invite["toSummonerId"].as_u64() == Some(id) && invite["state"] == "Pending"
                })
            });
            if !already_pending {
                return vec![LobbyEffect::Invite(id)];
            }
        }
        Vec::new()
    }

    fn observe_party(&mut self, phase: &str, lobby: Option<&Value>, selected: &mut Vec<String>) {
        if matches!(
            phase,
            "None"
                | "ChampSelect"
                | "GameStart"
                | "InProgress"
                | "Reconnect"
                | "WaitingForStats"
                | "PreEndOfGame"
                | "EndOfGame"
        ) {
            self.party_id = None;
            self.promotion_pending = None;
            selected.clear();
            return;
        }
        let Some(lobby) = lobby else { return };
        if lobby.is_null()
            || lobby["gameConfig"]["isCustom"] == true
            || lobby["gameConfig"]["queueId"]
                .as_u64()
                .is_some_and(|queue| AramMode::from_queue_id(queue).is_none())
        {
            self.party_id = None;
            self.promotion_pending = None;
            selected.clear();
            return;
        }
        if !valid_lobby(lobby) {
            return;
        }
        if let Some(id) = party_id(lobby) {
            if self
                .party_id
                .as_deref()
                .is_some_and(|previous| previous != id)
            {
                self.promotion_pending = None;
                selected.clear();
            }
            self.party_id = Some(id.to_owned());
        }
    }
}

pub(super) fn valid_lobby(lobby: &Value) -> bool {
    let config = &lobby["gameConfig"];
    config["isCustom"] == false
        && config["queueId"]
            .as_u64()
            .and_then(AramMode::from_queue_id)
            .is_some()
}

fn party_id(lobby: &Value) -> Option<&str> {
    lobby["partyId"].as_str().filter(|id| !id.trim().is_empty())
}

fn summoner_id(player: &Value) -> Option<u64> {
    player["summonerId"].as_u64().filter(|&id| id > 0)
}

fn puuid(player: &Value) -> Option<&str> {
    known_puuid(player["puuid"].as_str()).filter(|id| !id.trim().is_empty() && id.trim() == *id)
}

fn preferred_invitation<'a>(invitations: &'a [Value], settings: &Value) -> Option<(&'a str, bool)> {
    let mut decline = None;
    let strategies = &settings["invitationHandlingStrategies"];
    for invite in invitations {
        let config = &invite["gameConfig"];
        if invite["state"] != "Pending"
            || invite["canAcceptInvitation"] != true
            || config["isCustom"] == true
            || config["queueId"]
                .as_u64()
                .and_then(AramMode::from_queue_id)
                .is_none()
        {
            continue;
        }
        let Some(id) = invite["invitationId"].as_str().filter(|id| {
            // The invitation ID is used as a single LCU path segment.
            !id.is_empty()
                && !matches!(*id, "." | "..")
                && id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b':'))
        }) else {
            continue;
        };
        let Some(kind) = config["inviteGameType"]
            .as_str()
            .filter(|kind| !kind.is_empty())
        else {
            continue;
        };
        let strategy = strategies
            .get(kind)
            .or_else(|| strategies.get("<DEFAULT>"))
            .and_then(Value::as_str);
        match strategy {
            Some("accept") => return Some((id, true)),
            Some("decline") if decline.is_none() => decline = Some((id, false)),
            _ => {}
        }
    }
    decline
}

fn promotion_target(members: &[Value], local_id: u64, local_puuid: Option<&str>) -> Option<u64> {
    let eligible = members.iter().filter_map(|member| {
        let id = summoner_id(member)?;
        if id == local_id
            || member["isSpectator"] != false
            || member["isBot"] == true
            || local_puuid.is_some_and(|puuid| Some(puuid) == member["puuid"].as_str())
        {
            return None;
        }
        Some((id, member["ready"].as_bool()?))
    });
    let (ready, not_ready): (Vec<_>, Vec<_>) = eligible.partition(|(_, ready)| *ready);
    let candidates = if ready.is_empty() { &not_ready } else { &ready };
    if candidates.is_empty() {
        return None;
    }
    // RandomState supplies a per-call random seed without adding a dependency.
    let index = (RandomState::new().hash_one(local_id) as usize) % candidates.len();
    Some(candidates[index].0)
}

/// Minimal renderer projection. Never publish private notes, conversation data
/// or rich presence fields along with the invitation controls.
pub(super) fn friend_display(friends: &Value) -> Value {
    let mut seen = HashSet::new();
    let mut display = Vec::new();
    if let Some(friends) = friends.as_array() {
        for friend in friends {
            let (Some(id), Some(puuid)) = (summoner_id(friend), puuid(friend)) else {
                continue;
            };
            if !seen.insert(puuid) {
                continue;
            }
            display.push(json!({
                "puuid": puuid,
                "summonerId": id,
                "gameName": friend["gameName"].as_str().unwrap_or(""),
                "gameTag": friend["gameTag"].as_str().unwrap_or(""),
                "availability": friend["availability"].as_str().unwrap_or("offline"),
                "icon": friend["icon"].as_u64().filter(|&icon| icon > 0).unwrap_or(29)
            }));
        }
    }
    display.sort_by_key(|friend| match friend["availability"].as_str() {
        Some("dnd") => 0,
        Some("away") => 1,
        Some("chat") => 2,
        _ => 3,
    });
    Value::Array(display)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite(id: &str, queue: u64, kind: &str) -> Value {
        json!({
            "invitationId": id, "state": "Pending", "canAcceptInvitation": true,
            "gameConfig": {"queueId": queue, "inviteGameType": kind}
        })
    }

    fn lobby() -> Value {
        json!({
            "partyId": "party-one",
            "gameConfig": {"queueId": 450, "isCustom": false},
            "localMember": {"summonerId": 1, "puuid": "self", "isLeader": true, "allowedInviteOthers": true},
            "members": [
                {"summonerId": 1, "puuid": "self", "ready": true, "isSpectator": false},
                {"summonerId": 2, "puuid": "unready", "ready": false, "isSpectator": false},
                {"summonerId": 3, "puuid": "ready", "ready": true, "isSpectator": false},
                {"summonerId": 4, "puuid": "spectator", "ready": true, "isSpectator": true}
            ]
        })
    }

    #[test]
    fn prioritizes_accept_at_home_and_does_not_repeat_pending_invitation() {
        let settings = json!({
            "autoHandleInvitationsEnabled": true,
            "invitationHandlingStrategies": {"KIWI": "accept", "<DEFAULT>": "decline"}
        });
        let decline = invite("decline", 450, "ARAM_UNRANKED_5x5");
        let pending = json!([
            decline,
            invite("outside", 420, "KIWI"),
            invite("accept", 2400, "KIWI")
        ]);
        let mut automation = LobbyAutomation::default();
        let mut selected = Vec::new();
        let mut sample = |pending: &Value| {
            automation.update(
                "None",
                None,
                Some(pending),
                None,
                Some("chat"),
                &settings,
                &mut selected,
            )
        };
        assert_eq!(sample(&pending), vec![LobbyEffect::Accept("accept".into())]);
        assert!(sample(&pending).is_empty());
        assert_eq!(
            sample(&json!([decline])),
            vec![LobbyEffect::Decline("decline".into())]
        );
        assert!(sample(&json!([decline])).is_empty());
    }

    #[test]
    fn rejects_unsafe_or_unconfirmed_invitation_inputs_and_respects_away() {
        let settings = json!({
            "autoHandleInvitationsEnabled": true, "rejectInvitationWhenAway": true,
            "invitationHandlingStrategies": {"<DEFAULT>": "accept"}
        });
        let pending = json!([invite("good", 450, "ARAM_UNRANKED_5x5")]);
        let mut invalid = invite("cannot", 450, "ARAM_UNRANKED_5x5");
        invalid["canAcceptInvitation"] = json!(false);
        let invalid = json!([
            invalid,
            invite("../bad", 450, "ARAM_UNRANKED_5x5"),
            invite("unknown", 0, "ARAM_UNRANKED_5x5"),
            invite("outside", 420, "ARAM_UNRANKED_5x5")
        ]);
        let mut automation = LobbyAutomation::default();
        let mut selected = Vec::new();
        for availability in [Some("away"), None] {
            assert!(automation
                .update(
                    "None",
                    None,
                    Some(&pending),
                    None,
                    availability,
                    &settings,
                    &mut selected
                )
                .is_empty());
        }
        assert!(automation
            .update(
                "None",
                None,
                Some(&invalid),
                None,
                Some("chat"),
                &settings,
                &mut selected
            )
            .is_empty());
        assert!(automation
            .update(
                "InProgress",
                None,
                Some(&pending),
                None,
                Some("chat"),
                &settings,
                &mut selected
            )
            .is_empty());
        let mut outside = lobby();
        outside["gameConfig"]["queueId"] = json!(420);
        assert!(automation
            .update(
                "Lobby",
                Some(&outside),
                Some(&pending),
                None,
                Some("chat"),
                &settings,
                &mut selected
            )
            .is_empty());
        assert_eq!(
            automation.update(
                "None",
                None,
                Some(&pending),
                None,
                Some("chat"),
                &settings,
                &mut selected
            ),
            vec![LobbyEffect::Accept("good".into())]
        );
    }

    #[test]
    fn away_filter_allows_known_non_away_states() {
        let settings = json!({"autoHandleInvitationsEnabled":true,"rejectInvitationWhenAway":true,
            "invitationHandlingStrategies":{"<DEFAULT>":"accept"}});
        let pending = json!([invite("current", 450, "ARAM_UNRANKED_5x5")]);
        for state in ["chat", "dnd", "offline", "online", "spectating", "mobile"] {
            assert_eq!(
                LobbyAutomation::default().update(
                    "None",
                    None,
                    Some(&pending),
                    None,
                    Some(state),
                    &settings,
                    &mut vec![]
                ),
                vec![LobbyEffect::Accept("current".into())]
            );
        }
    }

    #[test]
    fn departed_leader_target_is_replaced_once_after_a_complete_read() {
        let mut state = LobbyAutomation::default();
        let mut room = lobby();
        let mut sample = |room: &Value| {
            state.update(
                "Lobby",
                Some(room),
                None,
                None,
                None,
                &json!({"autoSkipLeaderEnabled":true}),
                &mut vec![],
            )
        };
        assert_eq!(sample(&room), vec![LobbyEffect::Promote(3)]);
        room["members"][2] = Value::Null;
        assert!(sample(&room).is_empty());
        room["members"].as_array_mut().unwrap().remove(2);
        assert_eq!(sample(&room), vec![LobbyEffect::Promote(2)]);
        assert!(sample(&room).is_empty());
    }

    #[test]
    fn promotes_ready_members_first_and_rearms_after_leadership_changes() {
        let settings = json!({"autoSkipLeaderEnabled": true});
        let mut lobby = lobby();
        let mut automation = LobbyAutomation::default();
        let mut selected = Vec::new();
        let mut sample = |room: &Value| {
            automation.update(
                "Lobby",
                Some(room),
                None,
                None,
                None,
                &settings,
                &mut selected,
            )
        };
        assert_eq!(sample(&lobby), vec![LobbyEffect::Promote(3)]);
        assert!(sample(&lobby).is_empty());

        lobby["localMember"]["isLeader"] = json!(false);
        assert!(sample(&lobby).is_empty());
        lobby["localMember"]["isLeader"] = json!(true);
        lobby["members"][2]["isSpectator"] = json!(true);
        assert_eq!(sample(&lobby), vec![LobbyEffect::Promote(2)]);
    }

    #[test]
    fn selected_friend_is_invited_only_when_online_and_permitted() {
        let settings = json!({});
        let mut lobby = lobby();
        let mut friends = json!([
            {"summonerId": 3, "puuid": "ready", "availability": "chat"},
            {"summonerId": 5, "puuid": "friend", "availability": "dnd"},
            {"summonerId": 6, "puuid": "deleted", "availability": "away"}
        ]);
        let mut automation = LobbyAutomation::default();
        let mut selected = vec![
            "friend".to_owned(),
            "ready".to_owned(),
            "deleted".to_owned(),
        ];
        assert!(automation
            .update(
                "Lobby",
                Some(&lobby),
                None,
                Some(&friends),
                None,
                &settings,
                &mut selected
            )
            .is_empty());
        friends[1]["availability"] = json!("chat");
        friends.as_array_mut().unwrap().pop();
        lobby["localMember"]["allowedInviteOthers"] = json!(false);
        assert!(automation
            .update(
                "Lobby",
                Some(&lobby),
                None,
                Some(&friends),
                None,
                &settings,
                &mut selected
            )
            .is_empty());
        assert_eq!(selected, vec!["friend", "ready"]);
        lobby["localMember"]["allowedInviteOthers"] = json!(true);
        assert_eq!(
            automation.update(
                "Lobby",
                Some(&lobby),
                None,
                Some(&friends),
                None,
                &settings,
                &mut selected
            ),
            vec![LobbyEffect::Invite(5)]
        );
        assert_eq!(selected, vec!["ready"]);
        assert!(automation
            .update(
                "Lobby",
                Some(&lobby),
                None,
                Some(&friends),
                None,
                &settings,
                &mut selected
            )
            .is_empty());
        assert!(automation
            .update("Lobby", None, None, None, None, &settings, &mut selected)
            .is_empty());
        assert_eq!(selected, vec!["ready"]);

        lobby["partyId"] = json!("party-two");
        automation.update(
            "Lobby",
            Some(&lobby),
            None,
            Some(&friends),
            None,
            &settings,
            &mut selected,
        );
        assert!(selected.is_empty());
        selected.push("friend".into());
        automation.update("None", None, None, None, None, &settings, &mut selected);
        assert!(selected.is_empty());
    }

    #[test]
    fn friend_projection_contains_only_display_fields_and_priority_order() {
        let friends = json!([
            {"summonerId": 3, "puuid": "offline", "availability": "offline", "note": "private"},
            {"summonerId": 4, "puuid": "chat", "availability": "chat", "gameName":"A", "gameTag":"B", "icon":8},
            {"summonerId": 5, "puuid": "away", "availability": "away"},
            {"summonerId": 6, "puuid": "dnd", "availability": "dnd"},
            {"summonerId": 0, "puuid": "invalid", "availability": "chat"},
            {"summonerId": 4, "puuid": "chat", "availability": "chat"}
        ]);
        let result = friend_display(&friends);
        let result = result.as_array().unwrap();
        assert_eq!(result.len(), 4);
        assert_eq!(result[0]["puuid"], "dnd");
        assert_eq!(result[1]["puuid"], "away");
        assert_eq!(
            result[2],
            json!({"puuid":"chat","summonerId":4,"availability":"chat","gameName":"A","gameTag":"B","icon":8})
        );
        assert_eq!(result[3]["puuid"], "offline");
        assert!(result[3].get("note").is_none());
    }
}
