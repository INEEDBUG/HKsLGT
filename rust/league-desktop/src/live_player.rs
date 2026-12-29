//! Small, on-demand projections for verified players on the live scoreboard.

use super::{
    live_details::LiveParticipantExtras,
    live_mastery::ChampionMastery,
    live_performance::Performance,
    player_search::{LiveHistory, PlayerSearchShard, Puuid},
    LcuError, LcuTarget, LcuTransport,
};
use futures_util::future::join;
use maxgamestudio_league_core::aram_queue::AramMode;
use serde::Serialize;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::{timeout_at, Instant};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LiveRecentMatch {
    #[serde(skip)]
    pub(crate) game_id: u64,
    #[serde(skip)]
    pub(crate) team_id: Option<u32>,
    #[serde(skip)]
    pub(crate) participant_id: u32,
    #[serde(skip)]
    pub(crate) performance: Performance,
    pub(crate) champion_id: u32,
    pub(crate) started_at: u64,
    pub(crate) game_mode: AramMode,
    pub(crate) duration_seconds: u32,
    pub(crate) win: bool,
    pub(crate) kills: u32,
    pub(crate) deaths: u32,
    pub(crate) assists: u32,
    #[serde(flatten)]
    pub(crate) extras: LiveParticipantExtras,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct LiveRank<'a> {
    tier: &'a str,
    division: &'a str,
    lp: u32,
}

fn solo_rank(data: &Value) -> Option<LiveRank<'_>> {
    const SOLO: &str = "RANKED_SOLO_5x5";
    let entry = data["queueMap"]
        .get(SOLO)
        .filter(|entry| !entry.is_null())
        .or_else(|| {
            let mut entries = data["queues"]
                .as_array()?
                .iter()
                .filter(|entry| entry["queueType"] == SOLO);
            let entry = entries.next()?;
            entries.next().is_none().then_some(entry)
        })?;
    if entry.get("queueType").is_some_and(|queue| queue != SOLO) {
        return None;
    }

    let tier = entry["tier"].as_str()?;
    let division = entry["division"].as_str()?;
    let valid_division = match tier {
        "IRON" | "BRONZE" | "SILVER" | "GOLD" | "PLATINUM" | "EMERALD" | "DIAMOND" => {
            matches!(division, "I" | "II" | "III" | "IV")
        }
        "MASTER" | "GRANDMASTER" | "CHALLENGER" => matches!(division, "" | "I"),
        _ => false,
    };
    if !valid_division {
        return None;
    }
    Some(LiveRank {
        tier,
        division,
        lp: u32::try_from(entry["leaguePoints"].as_u64()?).ok()?,
    })
}

fn with_history(mut card: Value, history: LiveHistory) -> (Value, Option<Vec<LiveRecentMatch>>) {
    let (status, games) = match history {
        LiveHistory::Ready(rows) => ("ready", Some(rows)),
        LiveHistory::Short(rows) => ("short", Some(rows)),
        LiveHistory::Unavailable(LcuError::Timeout) => ("timeout", None),
        LiveHistory::Unavailable(LcuError::UnexpectedStatus(429)) => ("limited", None),
        LiveHistory::Unavailable(LcuError::UnexpectedStatus(500..=599)) => ("busy", None),
        LiveHistory::Unavailable(LcuError::InvalidPayload) => ("unverified", None),
        LiveHistory::Missing | LiveHistory::Unavailable(_) => ("unavailable", None),
    };
    card["historyStatus"] = json!(status);
    card["recentAram"] = json!(&games);
    (card, games)
}

impl LcuTransport {
    async fn read_live_card_extras(
        &self,
        target: &LcuTarget<'_>,
        player: &Puuid,
    ) -> (Option<Value>, Option<Vec<ChampionMastery>>) {
        let deadline = Instant::now() + Duration::from_millis(1200);
        let (rank, mastery) = join(
            timeout_at(deadline, self.read_ranked_stats(target, player)),
            timeout_at(deadline, self.read_champion_mastery(target, player)),
        )
        .await;
        (
            rank.ok().and_then(Result::ok),
            mastery.ok().and_then(Result::ok),
        )
    }

    pub(crate) async fn read_live_self_data(
        &self,
        target: &LcuTarget<'_>,
        own: &str,
        shard: &PlayerSearchShard,
    ) -> Result<(Value, Option<Vec<LiveRecentMatch>>), LcuError> {
        let own = Puuid::parse(own).ok_or(LcuError::InvalidPayload)?;
        let ((rank, mastery), recent) = join(
            self.read_live_card_extras(target, &own),
            self.read_live_self_aram(target, &own, shard),
        )
        .await;
        Ok(with_history(
            json!({
                "ranked": rank.as_ref().and_then(solo_rank),
                "mastery": mastery,
            }),
            recent,
        ))
    }

    pub(crate) async fn read_live_player_data(
        &self,
        target: &LcuTarget<'_>,
        own: &str,
        shard: &PlayerSearchShard,
        public_alias: &str,
    ) -> Result<((Value, Option<Vec<LiveRecentMatch>>), String), &'static str> {
        const UNAVAILABLE: &str = "无法确认该玩家的公开资料。";
        let public = self
            .lookup_public_live_player(target, own, shard, public_alias)
            .await
            .map_err(|_| UNAVAILABLE)?
            .ok_or(UNAVAILABLE)?;
        let (rank, mastery) = self.read_live_card_extras(target, &public.player).await;
        let card = json!({
            "gameName": public.game_name,
            "summonerLevel": public.summoner_level,
            "ranked": rank.as_ref().and_then(solo_rank),
            "mastery": mastery,
        });
        Ok((with_history(card, public.recent_aram), public.player.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_rank_projects_only_current_tier_division_and_lp() {
        let entry = json!({
            "queueType": "RANKED_SOLO_5x5",
            "tier": "EMERALD",
            "division": "III",
            "leaguePoints": 42,
            "highestTier": "MASTER",
            "puuid": "synthetic-private-field",
        });
        for data in [
            json!({"queueMap":{"RANKED_SOLO_5x5":entry},"queues":[entry]}),
            json!({"queueMap":{"RANKED_SOLO_5x5":null},"queues":[entry]}),
        ] {
            assert_eq!(
                json!(solo_rank(&data)),
                json!({"tier":"EMERALD","division":"III","lp":42})
            );
        }
    }

    #[test]
    fn solo_rank_rejects_unknown_or_ambiguous_off_queue_data() {
        let flex =
            json!({"queueType":"RANKED_FLEX_SR","tier":"SILVER","division":"II","leaguePoints":3});
        let solo =
            json!({"queueType":"RANKED_SOLO_5x5","tier":"SILVER","division":"II","leaguePoints":3});
        for data in [
            json!({"queueMap":{"RANKED_SOLO_5x5":flex},"queues":[solo]}),
            json!({"queueMap":{},"queues":[solo,solo]}),
            json!({"queueMap":{},"queues":[flex]}),
            json!({"queueMap":{"RANKED_SOLO_5x5":{"tier":"UNRANKED","division":"","leaguePoints":0}}}),
            json!({"queueMap":{"RANKED_SOLO_5x5":{"tier":"GOLD","division":"I","leaguePoints":-1}}}),
        ] {
            assert!(solo_rank(&data).is_none());
        }
    }
}
