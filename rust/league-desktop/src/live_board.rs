//! Bind a single manual scoreboard read to the same account, game and roster.
//! The game endpoint is shared across local clients, so ambiguity is unsafe.
use super::{known_puuid, ClientInstance, ClientRuntime, HistorySession, RuntimeState, Value};
use crate::lcu::{live_details, player_tab_read::PlayerTabRead, LiveRecentMatch};
use crate::profile::DesktopProfile;
use std::collections::BTreeMap;
use std::time::Duration;

const UNAVAILABLE: &str = "当前对局记分板暂不可用。";
const PLAYER_UNAVAILABLE: &str = "当前无法确认该玩家的公开资料。";

// The renderer sends back only the tickets of cards still on screen. A
// stopped queue or a re-mounted panel cannot include unacknowledged reads.
// Keep at most one acknowledged row set per slot and one pending replacement.
#[derive(Default)]
pub(super) struct LiveSamples {
    owner: Option<(HistorySession, u64, Value)>,
    next: u64,
    rows: BTreeMap<u64, LiveCard>,
}

struct LiveCard {
    key: String,
    games: Vec<LiveRecentMatch>,
    // Only the verified public lookup can provide an identity. It must
    // never be serialized to the live renderer or inferred from a name.
    peer: Option<String>,
}

impl LiveSamples {
    pub(super) fn clear(&mut self) {
        self.owner = None;
        self.rows.clear();
    }

    fn collect(
        &mut self,
        tickets: &[u64],
        key: String,
        games: Vec<LiveRecentMatch>,
        peer: Option<String>,
    ) -> (u64, BTreeMap<String, Vec<LiveRecentMatch>>) {
        self.rows.retain(|id, _| tickets.contains(id));
        let mut visible: BTreeMap<_, _> = self
            .rows
            .values()
            .map(|r| (r.key.clone(), r.games.clone()))
            .collect();
        self.next += 1;
        visible.insert(key.clone(), games.clone());
        self.rows.insert(self.next, LiveCard { key, games, peer });
        (self.next, visible)
    }
}

// Spell metadata can arrive later without changing the players.
fn same_roster(a: &Value, b: &Value) -> bool {
    ["local", "teams", "parties"]
        .iter()
        .all(|key| a[*key] == b[*key])
}

impl RuntimeState {
    pub(super) fn live_samples_current(&self) -> bool {
        let Some((owner, game, roster)) = &self.live_samples.owner else {
            return true;
        };
        self.snapshot.active.as_ref().is_some_and(|a| {
            a.phase == "InProgress"
                && a.session["gameData"]["gameId"].as_u64() == Some(*game)
                && same_roster(&a.session["lineup"], roster)
                && self.history_session().as_ref() == Some(owner)
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum NoteCard {
    Live { game: u64, ticket: u64 },
    Search(u64),
}

const NOTE_CHANGED: &str = "当前账号或玩家资料已变化，请重新读取。";
const NOTE_FAILED: &str = "本地备注保存失败，请重试。";

impl RuntimeState {
    fn note_owner(&self, card: NoteCard) -> Option<(HistorySession, String)> {
        let (session, player) = match card {
            NoteCard::Live { game, ticket } => {
                let (session, active_game, _) = self.live_samples.owner.as_ref()?;
                if game != *active_game || !self.live_samples_current() {
                    return None;
                }
                let row = self.live_samples.rows.get(&ticket)?;
                (session, row.peer.as_ref()?)
            }
            NoteCard::Search(expected) => {
                let (session, player) = self.note_search.as_ref()?;
                if expected != self.note_search_ticket {
                    return None;
                }
                (session, player)
            }
        };
        let current = self.history_session()?;
        (session == &current && !player.eq_ignore_ascii_case(&session.player))
            .then(|| (current, player.clone()))
    }
}

impl ClientRuntime {
    fn note_binding(&self, card: NoteCard) -> Option<(HistorySession, String)> {
        self.state.lock().ok()?.note_owner(card)
    }

    pub(crate) fn attach_note(&self, profile: &DesktopProfile, card: NoteCard, data: &mut Value) {
        let Some((session, peer)) = self.note_binding(card) else {
            return;
        };
        let Some(text) = profile.database.lock().ok().and_then(|db| {
            db.player_note(
                &session.player,
                &peer,
                &session.shard.region,
                &session.shard.rso_platform,
            )
            .ok()
        }) else {
            return;
        };
        // A failed read must never look like an empty, editable note.
        if self.note_binding(card) == Some((session, peer)) {
            data["note"] = Value::from(text);
        }
    }

    pub(crate) async fn save_note(
        &self,
        profile: &DesktopProfile,
        card: NoteCard,
        input: &Value,
    ) -> Result<Value, &'static str> {
        let text = match input {
            Value::String(v) if !v.trim().is_empty() && v.chars().count() <= 500 => {
                Some(v.as_str())
            }
            Value::Null => None,
            _ => return Err("请输入 1 至 500 个字符。"),
        };
        let binding = self.note_binding(card).ok_or(NOTE_CHANGED)?;
        let (session, peer) = &binding;
        let client = self
            .selected_client()
            .filter(|c| c.instance == session.instance)
            .ok_or(NOTE_CHANGED)?;
        let target = client.target().map_err(|_| NOTE_CHANGED)?;
        // The snapshot is polled. Check the actual signed-in account before
        // persisting, and recheck the retained card after the asynchronous read.
        let observed = self
            .transport
            .read_player_search_shard(&target, &session.player)
            .await
            .map_err(|_| NOTE_CHANGED)?;
        if observed != session.shard
            || !client.alive()
            || self.note_binding(card).as_ref() != Some(&binding)
        {
            return Err(NOTE_CHANGED);
        }
        let db = profile.database.lock().map_err(|_| NOTE_FAILED)?;
        db.set_player_note(
            &session.player,
            peer,
            &session.shard.region,
            &session.shard.rso_platform,
            text,
        )
        .map_err(|_| NOTE_FAILED)?;
        Ok(serde_json::json!({"note": text}))
    }

    // Accept an acknowledged card and a row number, never a client-supplied
    // historical game ID. A detailed read has the same lifetime as the card.
    pub(crate) async fn read_live_detail(
        &self,
        game: u64,
        ticket: u64,
        index: usize,
        tickets: &[u64],
    ) -> Result<Value, &'static str> {
        const MISSING: &str = "当前无法核实该场战绩。";
        let _read = self.live_profile_read.try_lock().map_err(|_| MISSING)?;
        let client = self.selected_client().ok_or(MISSING)?;
        let (session, lineup, sample) = {
            let state = self.state.lock().map_err(|_| MISSING)?;
            let (session, id, lineup) = state.live_samples.owner.as_ref().ok_or(MISSING)?;
            if !state.live_samples_current()
                || *id != game
                || client.instance != session.instance
                || !tickets.contains(&ticket)
            {
                return Err(MISSING);
            }
            let games = &state.live_samples.rows.get(&ticket).ok_or(MISSING)?.games;
            (
                state.history_session().ok_or(MISSING)?,
                lineup.clone(),
                games.get(index).ok_or(MISSING)?.clone(),
            )
        };
        let [side, slot]: [usize; 2] =
            serde_json::from_value(lineup["local"].clone()).map_err(|_| MISSING)?;
        let champion = lineup["teams"][side][slot]
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .filter(|&id| id > 0)
            .ok_or(MISSING)?;
        let request = PlayerTabRead::parse(
            &format!("/lol-match-history/v1/games/{}", sample.game_id),
            &Value::Null,
        )
        .ok_or(MISSING)?;
        let target = client.target().map_err(|_| MISSING)?;
        let reply = tokio::time::timeout(
            Duration::from_secs(3),
            self.transport
                .read_player_tab(&target, &request, &session.player, &session.shard),
        )
        .await
        .map_err(|_| MISSING)?
        .map_err(|_| MISSING)?;
        let (mut detail, performance, team_id) =
            live_details::project(&reply, &sample, &session.shard).ok_or(MISSING)?;
        if !self
            .verify_live_self(&target, &session, game, champion, Some(&lineup))
            .await
            || !client.alive()
        {
            return Err(MISSING);
        }
        detail["performance"] = serde_json::to_value(&performance).map_err(|_| MISSING)?;
        let parties: Vec<Vec<String>> = match lineup.get("parties") {
            Some(groups) => serde_json::from_value(groups.clone()).map_err(|_| MISSING)?,
            None => Vec::new(),
        };
        let visible = {
            let mut state = self.state.lock().map_err(|_| MISSING)?;
            if !state.live_samples_current() {
                return Err(MISSING);
            }
            let cache = &mut state.live_samples;
            let games = &mut cache.rows.get_mut(&ticket).ok_or(MISSING)?.games;
            let row = games.get_mut(index).ok_or(MISSING)?;
            row.performance = performance;
            row.team_id = Some(team_id);
            cache
                .rows
                .iter()
                .filter(|(id, _)| tickets.contains(id))
                .map(|(_, entry)| (entry.key.clone(), entry.games.clone()))
                .collect()
        };
        let analysis = super::live_analysis::analyze(&visible, &format!("{side}/{slot}"), &parties);
        Ok(serde_json::json!({ "detail": detail, "analysis": analysis }))
    }

    pub(super) fn attach_live_analysis(
        &self,
        game: u64,
        session: &HistorySession,
        peer: Option<(usize, usize, String)>,
        tickets: &[u64],
        (mut card, recent): (Value, Option<Vec<LiveRecentMatch>>),
    ) -> Result<Value, &'static str> {
        // A missing history must not hide a verified player's mastery or note.
        let games = recent.unwrap_or_default();
        let (ticket, visible, local, parties) = {
            let mut state = self.state.lock().map_err(|_| PLAYER_UNAVAILABLE)?;
            let current = state
                .history_session()
                .filter(|s| s == session)
                .ok_or(PLAYER_UNAVAILABLE)?;
            let active = state
                .snapshot
                .active
                .as_ref()
                .filter(|a| {
                    a.phase == "InProgress"
                        && a.session["gameData"]["gameId"].as_u64() == Some(game)
                })
                .ok_or(PLAYER_UNAVAILABLE)?;
            let lineup = &active.session["lineup"];
            let [side, slot]: [usize; 2] =
                serde_json::from_value(lineup["local"].clone()).map_err(|_| PLAYER_UNAVAILABLE)?;
            let local = format!("{side}/{slot}");
            let parties: Vec<Vec<String>> = match lineup.get("parties") {
                Some(groups) => {
                    serde_json::from_value(groups.clone()).map_err(|_| PLAYER_UNAVAILABLE)?
                }
                None => Vec::new(),
            };
            let key = peer
                .as_ref()
                .map_or_else(|| local.clone(), |(s, i, _)| format!("{s}/{i}"));
            let owner = (current, game, lineup.clone());
            let cache = &mut state.live_samples;
            if !cache.owner.as_ref().is_some_and(|(session, game, roster)| {
                session == &owner.0 && *game == owner.1 && same_roster(roster, &owner.2)
            }) {
                cache.clear();
                cache.owner = Some(owner);
            }
            let (ticket, visible) = cache.collect(tickets, key, games, peer.map(|p| p.2));
            (ticket, visible, local, parties)
        };
        card["ticket"] = Value::from(ticket);
        card["analysis"] = super::live_analysis::analyze(&visible, &local, &parties);
        Ok(card)
    }
}

#[derive(PartialEq)]
struct BoardScope {
    instance: ClientInstance,
    generation: u64,
    player: String,
    lineup: Value,
}

impl BoardScope {
    fn champion_at(&self, side: usize, slot: usize) -> Option<u32> {
        let id = self.lineup["teams"].get(side)?.get(slot)?.as_u64()?;
        u32::try_from(id)
            .ok()
            .filter(|id| (1..100_000).contains(id))
    }

    fn own_champion_for_card(&self, side: usize, slot: usize, champion_id: u32) -> Option<u32> {
        let [own_side, own_slot] = self.lineup["local"].as_array()?.as_slice() else {
            return None;
        };
        let own_side = usize::try_from(own_side.as_u64()?).ok()?;
        let own_slot = usize::try_from(own_slot.as_u64()?).ok()?;
        if (side, slot) == (own_side, own_slot) || self.champion_at(side, slot) != Some(champion_id)
        {
            return None;
        }
        self.champion_at(own_side, own_slot)
    }
}

impl RuntimeState {
    fn board_scope(&self, game: u64) -> Option<BoardScope> {
        let active = self.snapshot.active.as_ref()?;
        let session = &active.session;
        if game == 0
            || self.snapshot.known_clients != [active.instance]
            || self.data_client != Some(active.instance)
            || active.phase != "InProgress"
            || session["phase"] != "InProgress"
            || session["gameData"]["gameId"].as_u64() != Some(game)
            || !session["lineup"]["local"].is_array()
        {
            return None;
        }
        Some(BoardScope {
            instance: active.instance,
            generation: self.generation,
            player: known_puuid(active.summoner["puuid"].as_str())?.to_owned(),
            lineup: session["lineup"].clone(),
        })
    }
}

impl ClientRuntime {
    pub(crate) async fn read_live_board(&self, game: u64) -> Result<Value, &'static str> {
        let _read = self.live_board_read.try_lock().map_err(|_| UNAVAILABLE)?;
        let client = self.selected_client().ok_or(UNAVAILABLE)?;
        let (scope, champions) = {
            let state = self.state.lock().map_err(|_| UNAVAILABLE)?;
            let scope = state
                .board_scope(game)
                .filter(|s| s.instance == client.instance)
                .ok_or(UNAVAILABLE)?;
            let catalog = state.game_data.get("champions").ok_or(UNAVAILABLE)?;
            (scope, catalog.clone())
        };
        let board = self
            .transport
            .read_live_scores(&scope.lineup["teams"], &champions)
            .await?;
        let state = self.state.lock().map_err(|_| UNAVAILABLE)?;
        if !client.alive() || state.board_scope(game).as_ref() != Some(&scope) {
            return Err(UNAVAILABLE);
        }
        Ok(board)
    }

    pub(crate) async fn read_live_player(
        &self,
        game_id: u64,
        side: usize,
        slot: usize,
        champion_id: u32,
        tickets: &[u64],
    ) -> Result<Value, &'static str> {
        let _read = self
            .live_profile_read
            .try_lock()
            .map_err(|_| PLAYER_UNAVAILABLE)?;
        let client = self.selected_client().ok_or(PLAYER_UNAVAILABLE)?;
        let (scope, session, champions, own_champion) = {
            let state = self.state.lock().map_err(|_| PLAYER_UNAVAILABLE)?;
            let scope = state
                .board_scope(game_id)
                .filter(|scope| scope.instance == client.instance)
                .ok_or(PLAYER_UNAVAILABLE)?;
            let own_champion = scope
                .own_champion_for_card(side, slot, champion_id)
                .ok_or(PLAYER_UNAVAILABLE)?;
            let session = state.history_session().ok_or(PLAYER_UNAVAILABLE)?;
            let champions = state
                .game_data
                .get("champions")
                .ok_or(PLAYER_UNAVAILABLE)?
                .clone();
            (scope, session, champions, own_champion)
        };
        let same_snapshot = || {
            self.state.lock().is_ok_and(|state| {
                state.board_scope(game_id).as_ref() == Some(&scope)
                    && state.history_session().as_ref() == Some(&session)
            })
        };

        let target = client.target().map_err(|_| PLAYER_UNAVAILABLE)?;
        if !self
            .verify_live_self(
                &target,
                &session,
                game_id,
                own_champion,
                Some(&scope.lineup),
            )
            .await
            || !same_snapshot()
        {
            return Err(PLAYER_UNAVAILABLE);
        }
        let alias = self
            .transport
            .read_live_alias(&scope.lineup["teams"], &champions, side, slot)
            .await
            .map_err(|_| PLAYER_UNAVAILABLE)?;
        if !client.alive() || !same_snapshot() {
            return Err(PLAYER_UNAVAILABLE);
        }
        let target = client.target().map_err(|_| PLAYER_UNAVAILABLE)?;
        let (card, player) = tokio::time::timeout(
            Duration::from_secs(5),
            self.transport
                .read_live_player_data(&target, &session.player, &session.shard, &alias),
        )
        .await
        .map_err(|_| PLAYER_UNAVAILABLE)??;

        let target = client.target().map_err(|_| PLAYER_UNAVAILABLE)?;
        if !same_snapshot()
            || !self
                .verify_live_self(
                    &target,
                    &session,
                    game_id,
                    own_champion,
                    Some(&scope.lineup),
                )
                .await
            || !client.alive()
            || !same_snapshot()
        {
            return Err(PLAYER_UNAVAILABLE);
        }
        self.attach_live_analysis(game_id, &session, Some((side, slot, player)), tickets, card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_cancelled_refresh_is_not_counted_and_new_games_forget_old_tickets() {
        let mut cache = LiveSamples::default();
        let (first, _) = cache.collect(&[], "0/1".into(), vec![], Some("peer".into()));
        let (late, _) = cache.collect(&[first], "0/2".into(), vec![], Some("other".into()));
        let (_, shown) = cache.collect(&[first], "0/0".into(), vec![], None);
        assert_eq!(cache.rows[&first].peer.as_deref(), Some("peer"));
        assert_eq!(shown.len(), 2);
        assert!(!shown.contains_key("0/2"));
        assert!(!cache.rows.contains_key(&late));
        cache.clear();
        let (new, shown) = cache.collect(&[first], "1/1".into(), vec![], None);
        assert_ne!(new, first);
        assert_eq!(shown.len(), 1);
    }

    #[test]
    fn a_card_requires_the_exact_non_self_slot_and_a_known_own_champion() {
        let mut scope = BoardScope {
            instance: ClientInstance {
                pid: 1,
                created_at: 1,
            },
            generation: 1,
            player: "fixture".into(),
            lineup: json!({"teams":[[22,55,null],[21,55]],"local":[1,0]}),
        };
        assert_eq!(scope.own_champion_for_card(0, 1, 55), Some(21));
        assert_eq!(scope.own_champion_for_card(1, 1, 55), Some(21));
        for (side, slot, champion) in [(1, 0, 21), (0, 0, 55), (0, 2, 0), (2, 0, 22)] {
            assert_eq!(scope.own_champion_for_card(side, slot, champion), None);
        }
        scope.lineup["teams"][1][0] = Value::Null;
        assert_eq!(scope.own_champion_for_card(0, 1, 55), None);
    }
}
