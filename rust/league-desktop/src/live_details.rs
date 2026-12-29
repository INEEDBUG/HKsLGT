//! Redacted participant data shared by on-demand match cards and their details.

use super::{
    live_performance::{self, Performance},
    player_search::{shard_from_platform, PlayerSearchShard},
    LiveRecentMatch,
};
use maxgamestudio_league_core::aram_queue::AramMode;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct LiveParticipantExtras {
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    items: Option<[Option<u32>; 7]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) spells: Option<[Option<u32>; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    augments: Option<[Option<u32>; 6]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    damage: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taken: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gold: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cs: Option<u32>,
}

impl LiveParticipantExtras {
    pub(crate) fn project(participant: &Value) -> Self {
        let stats = &participant["stats"];
        Self {
            level: number(&stats["champLevel"]).filter(|level| *level > 0),
            items: slots(
                stats,
                [
                    "item0", "item1", "item2", "item3", "item4", "item5", "item6",
                ],
            ),
            spells: slots(participant, ["spell1Id", "spell2Id"]),
            augments: slots(
                stats,
                [
                    "playerAugment1",
                    "playerAugment2",
                    "playerAugment3",
                    "playerAugment4",
                    "playerAugment5",
                    "playerAugment6",
                ],
            ),
            damage: number(&stats["totalDamageDealtToChampions"]),
            taken: number(&stats["totalDamageTaken"]),
            gold: number(&stats["goldEarned"]),
            cs: number(&stats["totalMinionsKilled"])
                .zip(number(&stats["neutralMinionsKilled"]))
                .and_then(|(lane, jungle)| lane.checked_add(jungle)),
        }
    }
}

fn number(value: &Value) -> Option<u32> {
    u32::try_from(value.as_u64()?).ok()
}

fn slots<const N: usize>(entry: &Value, keys: [&str; N]) -> Option<[Option<u32>; N]> {
    let slots = keys.map(|key| number(&entry[key]).filter(|id| *id > 0));
    slots.iter().any(Option::is_some).then_some(slots)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DetailRow {
    champion_id: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    kills: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deaths: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assists: Option<u32>,
    #[serde(flatten)]
    extras: LiveParticipantExtras,
}

pub(crate) fn project(
    game: &Value,
    sample: &LiveRecentMatch,
    shard: &PlayerSearchShard,
) -> Option<(Value, Performance, u32)> {
    if sample.game_id == 0
        || sample.participant_id == 0
        || sample.started_at == 0
        || sample.duration_seconds == 0
        || game["gameId"].as_u64() != Some(sample.game_id)
        || game["gameCreation"].as_u64() != Some(sample.started_at)
        || number(&game["gameDuration"]) != Some(sample.duration_seconds)
        || AramMode::from_label(game["gameMode"].as_str()?) != Some(sample.game_mode)
        || shard_from_platform(game["platformId"].as_str()?)
            .ok()?
            .sgp_server_id
            != shard.sgp_server_id
    {
        return None;
    }

    let participants = game["participants"]
        .as_array()
        .filter(|rows| (2..=20).contains(&rows.len()))?;
    let mut seen = HashSet::with_capacity(participants.len());
    let mut teams = [Vec::new(), Vec::new()];
    let mut local = None;

    for participant in participants {
        let id = number(&participant["participantId"]).filter(|id| *id > 0)?;
        if !seen.insert(id) {
            return None;
        }
        let team_id = number(&participant["teamId"])?;
        let side = match team_id {
            100 => 0,
            200 => 1,
            _ => return None,
        };
        let champion_id =
            number(&participant["championId"]).filter(|id| (1..100_000).contains(id))?;
        let stats = &participant["stats"];
        let details = DetailRow {
            champion_id,
            kills: number(&stats["kills"]),
            deaths: number(&stats["deaths"]),
            assists: number(&stats["assists"]),
            extras: LiveParticipantExtras::project(participant),
        };
        if sample.participant_id == id {
            let scores = [
                (details.kills, sample.kills),
                (details.deaths, sample.deaths),
                (details.assists, sample.assists),
            ];
            let same_team = match sample.team_id {
                Some(expected) => team_id == expected,
                // The original one-player history entry may omit teamId. The
                // detail must also match all three verified scores in that case.
                None => scores
                    .iter()
                    .all(|(score, expected)| *score == Some(*expected)),
            };
            if !same_team
                || champion_id != sample.champion_id
                || scores
                    .iter()
                    .any(|(score, expected)| score.is_some_and(|score| score != *expected))
            {
                return None;
            }
            if stats
                .get("win")
                .is_some_and(|win| win.as_bool() != Some(sample.win))
            {
                return None;
            }
            local = Some(([side, teams[side].len()], team_id));
        }
        teams[side].push(details);
    }
    if teams.iter().any(Vec::is_empty) {
        return None;
    }

    let (slot, team_id) = local?;
    Some((
        json!({"teams": teams, "local": slot}),
        live_performance::project(game, sample.participant_id),
        team_id,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> LiveRecentMatch {
        LiveRecentMatch {
            game_id: 41,
            team_id: Some(200),
            participant_id: 7,
            champion_id: 22,
            started_at: 1_795_138_400_000,
            game_mode: AramMode::Kiwi,
            duration_seconds: 1800,
            win: true,
            kills: 2,
            deaths: 3,
            assists: 4,
            extras: Default::default(),
            performance: Default::default(),
        }
    }

    fn match_detail() -> Value {
        json!({
            "gameId": 41, "platformId": "HN10", "gameCreation": 1_795_138_400_000u64,
            "gameMode": "KIWI", "gameDuration": 1800,
            "participantIdentities": [{"participantId": 7, "player": {"puuid":"private"}}],
            "participants": [
                {"participantId": 7, "teamId": 200, "championId": 22, "spell1Id": 4,
                 "stats": {"kills": 2, "deaths": 3, "assists": 4, "item0": 3157,
                           "item1": 0, "item6": 2003, "champLevel": 18, "playerAugment3": 1133,
                           "goldEarned": 0, "totalMinionsKilled": 0, "neutralMinionsKilled": 2,
                           "totalDamageDealtToChampions": 1240}},
                {"participantId": 2, "teamId": 100, "championId": 103,
                 "stats": {"kills": 0, "totalMinionsKilled": 21, "totalDamageTaken": 815}},
            ],
        })
    }

    #[test]
    fn detail_projects_only_the_bound_anonymous_rosters_and_present_metrics() {
        let shard = shard_from_platform("HN10").unwrap();
        let (view, _, team_id) = project(&match_detail(), &sample(), &shard).unwrap();
        assert_eq!(team_id, 200);
        assert_eq!(
            view,
            json!({
                "teams": [
                    [{"championId":103, "kills":0, "taken":815}],
                    [{"championId":22, "kills":2, "deaths":3, "assists":4, "level":18,
                      "items":[3157,null,null,null,null,null,2003], "spells":[4,null],
                      "augments":[null,null,1133,null,null,null], "damage":1240, "gold":0, "cs":2}]
                ],
                "local": [1,0],
            })
        );
    }

    #[test]
    fn detail_rejects_wrong_metadata_identity_or_team() {
        let shard = shard_from_platform("HN10").unwrap();
        for (key, value) in [
            ("gameId", json!(99)),
            ("platformId", json!("HN1")),
            ("gameMode", json!("ARAM")),
            ("gameCreation", json!(1)),
            ("gameDuration", json!(1799)),
        ] {
            let mut detail = match_detail();
            detail[key] = value;
            assert!(project(&detail, &sample(), &shard).is_none());
        }
        for (key, value) in [
            ("championId", json!(23)),
            ("teamId", json!(100)),
            ("participantId", json!(2)),
        ] {
            let mut detail = match_detail();
            detail["participants"][0][key] = value;
            assert!(project(&detail, &sample(), &shard).is_none());
        }
    }

    #[test]
    fn a_missing_list_team_requires_the_details_to_corroborate_all_scores() {
        let shard = shard_from_platform("HN10").unwrap();
        let mut sample = sample();
        sample.team_id = None;
        let mut game = match_detail();
        let (view, _, team_id) = project(&game, &sample, &shard).unwrap();
        assert_eq!(team_id, 200);
        assert_eq!(view["local"], json!([1, 0]));
        game["participants"][0]["stats"]["deaths"] = Value::Null;
        assert!(project(&game, &sample, &shard).is_none());
        game["participants"][0]["stats"]["deaths"] = json!(4);
        assert!(project(&game, &sample, &shard).is_none());
    }
}
