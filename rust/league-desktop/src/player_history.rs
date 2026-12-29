//! Projection of the verified same-shard LCU match history for the player search result.

use super::{shard_from_platform, PlayerSearchShard, Puuid};
use crate::lcu::{live_details::LiveParticipantExtras, live_performance, LiveRecentMatch};
use maxgamestudio_league_core::aram_queue::AramMode;
use serde::{de::IgnoredAny, Deserialize, Serialize, Serializer};
use serde_json::Value;
use std::{cmp::Reverse, collections::HashSet};

const DISPLAY_LIMIT: usize = 6;
const MAX_DATE_MS: u64 = 8_640_000_000_000_000; // JavaScript Date limit.

#[derive(Clone, Copy)]
pub(super) enum RecentMatchPage {
    Search,
    Live,
    LiveShort,
}

impl RecentMatchPage {
    pub(super) const fn size(self) -> usize {
        match self {
            Self::Search | Self::LiveShort => 20,
            Self::Live => 50,
        }
    }
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(super) enum RecentAramHistory {
    Ready { matches: Vec<RecentMatch> },
    Unavailable,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct RecentMatch {
    #[serde(serialize_with = "serialize_game_id")]
    game_id: u64,
    #[serde(skip)]
    team_id: Option<u32>,
    game_mode: AramMode,
    started_at: u64,
    duration_seconds: u32,
    champion_id: u32,
    outcome: MatchOutcome,
    kills: u32,
    deaths: u32,
    assists: u32,
}

fn serialize_game_id<S: Serializer>(game_id: &u64, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(game_id)
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum MatchOutcome {
    Win,
    Loss,
    Remake,
    Abort,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MatchHistoryResponse {
    platform_id: String,
    account_id: Option<u64>,
    games: MatchPage,
}

#[derive(Deserialize)]
struct MatchPage {
    games: Vec<Option<HistoryGame>>,
}

// Retain the complete rows only for the on-demand live card projections.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LiveMatchHistoryResponse {
    platform_id: String,
    account_id: Option<u64>,
    games: LiveMatchPage,
}

#[derive(Deserialize)]
struct LiveMatchPage {
    games: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryGame<P = Participant> {
    platform_id: String,
    game_mode: String,
    game_id: u64,
    game_creation: u64,
    game_duration: u32,
    end_of_game_result: Option<String>,
    participant_identities: Vec<Identity>,
    participants: Vec<P>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    participant_id: u32,
    player: IdentityPlayer,
}

#[derive(Deserialize)]
struct IdentityPlayer {
    puuid: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Participant {
    participant_id: u32,
    champion_id: u32,
    #[serde(default)]
    team_id: Value,
    stats: ParticipantStats,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParticipantStats {
    win: bool,
    kills: u32,
    deaths: u32,
    assists: u32,
    #[serde(default)]
    game_ended_in_early_surrender: bool,
    #[serde(default)]
    team_early_surrendered: bool,
}

impl MatchHistoryResponse {
    pub(super) fn project(
        self,
        target: &Puuid,
        shard: &PlayerSearchShard,
        expected_account: Option<u64>,
    ) -> RecentAramHistory {
        let games = self.games.games;
        if !same_shard(&self.platform_id, shard)
            || !account_matches(self.account_id, expected_account)
            || games.len() > RecentMatchPage::Search.size()
        {
            return RecentAramHistory::Unavailable;
        }

        let mut matches = Vec::new();
        let mut incomplete = false;
        for game in games {
            let Some(game) = game.filter(|game| !game.game_mode.is_empty()) else {
                incomplete = true;
                continue;
            };
            let Some(mode) = AramMode::from_label(&game.game_mode) else {
                continue;
            };
            if let Some(row) = game.project(mode, target, shard) {
                matches.push(row);
            } else {
                incomplete = true;
            }
        }
        if incomplete && matches.is_empty() {
            // An unreadable ARAM row is different from a valid page with no ARAM.
            return RecentAramHistory::Unavailable;
        }
        matches.sort_by_key(|game| Reverse(game.started_at));
        let mut seen = HashSet::new();
        matches.retain(|game| seen.insert(game.game_id));
        matches.truncate(DISPLAY_LIMIT);
        RecentAramHistory::Ready { matches }
    }
}

impl LiveMatchHistoryResponse {
    #[cfg(test)]
    pub(super) fn project_live_self(
        self,
        target: &Puuid,
        shard: &PlayerSearchShard,
    ) -> Option<Vec<LiveRecentMatch>> {
        self.project_live(target, shard, None, RecentMatchPage::Live)
    }

    pub(super) fn project_live(
        self,
        target: &Puuid,
        shard: &PlayerSearchShard,
        expected_account: Option<u64>,
        page: RecentMatchPage,
    ) -> Option<Vec<LiveRecentMatch>> {
        let games = self.games.games;
        if !same_shard(&self.platform_id, shard)
            || !account_matches(self.account_id, expected_account)
            || games.len() > page.size()
        {
            return None;
        }

        let mut matches = Vec::new();
        let mut incomplete = false;
        let mut complete_read = false;
        for raw in games {
            let Some(label) = raw["gameMode"].as_str().filter(|mode| !mode.is_empty()) else {
                incomplete = true;
                continue;
            };
            let Some(mode) = AramMode::from_label(label) else {
                continue;
            };
            let Some((row, participant_id, raw_participant)) =
                project_live_row(&raw, mode, target, shard)
            else {
                incomplete = true;
                continue;
            };
            complete_read = true;
            let win = match row.outcome {
                MatchOutcome::Win => true,
                MatchOutcome::Loss => false,
                MatchOutcome::Remake | MatchOutcome::Abort => continue,
            };
            if !(1..100_000).contains(&row.champion_id) {
                continue;
            }
            matches.push(LiveRecentMatch {
                game_id: row.game_id,
                team_id: row.team_id,
                participant_id,
                performance: live_performance::project(&raw, participant_id),
                champion_id: row.champion_id,
                started_at: row.started_at,
                game_mode: row.game_mode,
                duration_seconds: row.duration_seconds,
                win,
                kills: row.kills,
                deaths: row.deaths,
                assists: row.assists,
                extras: LiveParticipantExtras::project(raw_participant),
            });
        }
        if incomplete && !complete_read {
            return None;
        }
        matches.sort_by_key(|game| Reverse(game.started_at));
        let mut seen = HashSet::new();
        matches.retain(|game| seen.insert(game.game_id));
        Some(matches)
    }
}

fn project_live_row<'a>(
    raw: &'a Value,
    mode: AramMode,
    target: &Puuid,
    shard: &PlayerSearchShard,
) -> Option<(RecentMatch, u32, &'a Value)> {
    let game = HistoryGame::<IgnoredAny>::deserialize(raw).ok()?;
    let id = game.verified_participant_id(target, shard)?;
    let raw_participant = exactly_one(
        raw["participants"]
            .as_array()?
            .iter()
            .filter(|row| row["participantId"].as_u64() == Some(u64::from(id))),
    )?;
    let participant = Participant::deserialize(raw_participant).ok()?;
    let row = game.project_participant(mode, &participant)?;
    Some((row, id, raw_participant))
}

impl HistoryGame {
    fn project(
        self,
        mode: AramMode,
        target: &Puuid,
        shard: &PlayerSearchShard,
    ) -> Option<RecentMatch> {
        let id = self.verified_participant_id(target, shard)?;
        let participant = exactly_one(
            self.participants
                .iter()
                .filter(|row| row.participant_id == id),
        )?;
        self.project_participant(mode, participant)
    }
}

impl<P> HistoryGame<P> {
    fn verified_participant_id(&self, target: &Puuid, shard: &PlayerSearchShard) -> Option<u32> {
        if !same_shard(&self.platform_id, shard)
            || self.game_id == 0
            || !(1..=MAX_DATE_MS).contains(&self.game_creation)
            || self.game_duration == 0
        {
            return None;
        }

        // List responses can have only the requested summoner, with their
        // original participant ID. Never use the position in either array.
        let identity = exactly_one(self.participant_identities.iter().filter(|record| {
            record
                .player
                .puuid
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case(&target.0))
        }))?;
        let id = identity.participant_id;
        if id == 0
            || exactly_one(
                self.participant_identities
                    .iter()
                    .filter(|row| row.participant_id == id),
            )
            .is_none()
        {
            return None;
        }
        Some(id)
    }

    fn project_participant(
        &self,
        mode: AramMode,
        participant: &Participant,
    ) -> Option<RecentMatch> {
        if participant.champion_id == 0 {
            return None;
        }
        let stats = &participant.stats;
        Some(RecentMatch {
            game_id: self.game_id,
            team_id: match participant.team_id.as_u64() {
                Some(100) => Some(100),
                Some(200) => Some(200),
                _ => None,
            },
            game_mode: mode,
            started_at: self.game_creation,
            duration_seconds: self.game_duration,
            champion_id: participant.champion_id,
            outcome: stats.outcome(self.end_of_game_result.as_deref()),
            kills: stats.kills,
            deaths: stats.deaths,
            assists: stats.assists,
        })
    }
}

fn account_matches(recorded: Option<u64>, expected: Option<u64>) -> bool {
    expected
        .zip(recorded.filter(|&id| id > 0))
        .is_none_or(|(expected, observed)| expected == observed)
}

impl ParticipantStats {
    fn outcome(&self, end_of_game_result: Option<&str>) -> MatchOutcome {
        // Same precedence as Akari's match-history/win-result.ts.
        if end_of_game_result.is_some_and(|reason| reason.starts_with("Abort_")) {
            MatchOutcome::Abort
        } else if self.game_ended_in_early_surrender {
            MatchOutcome::Remake
        } else if self.win && !self.team_early_surrendered {
            MatchOutcome::Win
        } else {
            MatchOutcome::Loss
        }
    }
}

fn same_shard(platform_id: &str, expected: &PlayerSearchShard) -> bool {
    shard_from_platform(platform_id)
        .is_ok_and(|shard| shard.sgp_server_id == expected.sgp_server_id)
}

fn exactly_one<T>(mut candidates: impl Iterator<Item = T>) -> Option<T> {
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}

#[cfg(test)]
#[path = "player_history_tests.rs"]
mod tests;
