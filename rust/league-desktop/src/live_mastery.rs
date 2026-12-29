//! Full champion mastery for an account already authorized by the caller.

use super::{player_search::Puuid, LcuError, LcuTarget, LcuTransport};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::HashSet};

const MAX_MASTERY_BYTES: usize = 512 * 1024;
const MAX_MASTERY_ROWS: usize = 512;
const MAX_JS_DATE_MS: i64 = 8_640_000_000_000_000;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ChampionMastery {
    champion_id: u32,
    champion_level: u32,
    champion_points: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    champion_season_milestone: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    highest_grade: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_play_time: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    champion_points_since_last_level: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    champion_points_until_next_level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens_earned: Option<u32>,
}

#[derive(Deserialize)]
struct MasteryRow {
    puuid: String,
    #[serde(flatten)]
    mastery: ChampionMastery,
}

fn project_mastery(
    rows: Vec<MasteryRow>,
    player: &Puuid,
) -> Result<Vec<ChampionMastery>, LcuError> {
    if rows.len() > MAX_MASTERY_ROWS {
        return Err(LcuError::InvalidPayload);
    }
    let mut champions = HashSet::with_capacity(rows.len());
    let mut mastery = Vec::with_capacity(rows.len());
    for MasteryRow {
        puuid,
        mastery: mut row,
    } in rows
    {
        if !puuid.eq_ignore_ascii_case(&player.0)
            || !(1..100_000).contains(&row.champion_id)
            || !champions.insert(row.champion_id)
        {
            return Err(LcuError::InvalidPayload);
        }
        row.highest_grade = row.highest_grade.filter(|grade| {
            matches!(
                grade.as_str(),
                "S+" | "S"
                    | "S-"
                    | "A+"
                    | "A"
                    | "A-"
                    | "B+"
                    | "B"
                    | "B-"
                    | "C+"
                    | "C"
                    | "C-"
                    | "D+"
                    | "D"
                    | "D-"
            )
        });
        row.last_play_time = row
            .last_play_time
            .filter(|time| (1..=MAX_JS_DATE_MS).contains(time));
        mastery.push(row);
    }
    mastery.sort_unstable_by_key(|row| (Reverse(row.champion_points), row.champion_id));
    Ok(mastery)
}

impl LcuTransport {
    /// The caller must verify the current session and authorize the player.
    pub(super) async fn read_champion_mastery(
        &self,
        target: &LcuTarget<'_>,
        player: &Puuid,
    ) -> Result<Vec<ChampionMastery>, LcuError> {
        let path = format!("/lol-champion-mastery/v1/{}/champion-mastery", player.0);
        let rows = Self::read_json(self.local_json_get(target, &path), MAX_MASTERY_BYTES)
            .await?
            .ok_or(LcuError::UnexpectedStatus(404))?;
        project_mastery(rows, player)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const PLAYER: &str = "dbba314a-cd07-4210-a2a5-49efca00ebbb";
    const OTHER: &str = "eea7882b-ac25-4d08-b816-d89ed02eeba3";

    fn project(data: Value) -> Result<Vec<ChampionMastery>, LcuError> {
        project_mastery(
            serde_json::from_value(data).map_err(|_| LcuError::InvalidPayload)?,
            &Puuid::parse(PLAYER).unwrap(),
        )
    }

    #[test]
    fn mastery_projects_sorted_safe_fields_and_preserves_signed_progress() {
        let result = project(json!([
            {"puuid": PLAYER, "championId": 22, "championLevel": 4, "championPoints": 2800, "lastPlayTime": -1},
            {
                "puuid": PLAYER.to_ascii_uppercase(), "championId": 81, "championLevel": 12,
                "championPoints": 63082, "championSeasonMilestone": 2, "highestGrade": "S+",
                "lastPlayTime": 1785100000000_i64, "tokensEarned": 0,
                "championPointsSinceLastLevel": 3150, "championPointsUntilNextLevel": -75,
                "summonerId": 4751, "nextSeasonMilestone": {"rewardConfig": {}}
            },
            {
                "puuid": PLAYER, "championId": 17, "championLevel": 3, "championPoints": 2800,
                "highestGrade": "unexpected", "lastPlayTime": MAX_JS_DATE_MS + 1
            }
        ]))
        .unwrap();

        assert_eq!(
            json!(result),
            json!([
                {
                    "championId": 81, "championLevel": 12, "championPoints": 63082,
                    "championSeasonMilestone": 2, "highestGrade": "S+",
                    "lastPlayTime": 1785100000000_i64, "tokensEarned": 0,
                    "championPointsSinceLastLevel": 3150, "championPointsUntilNextLevel": -75
                },
                {"championId": 17, "championLevel": 3, "championPoints": 2800},
                {"championId": 22, "championLevel": 4, "championPoints": 2800}
            ])
        );
    }

    #[test]
    fn mastery_rejects_wrong_accounts_duplicate_champions_and_malformed_payloads() {
        let row =
            json!({"puuid": PLAYER, "championId": 22, "championLevel": 4, "championPoints": 2800});
        for data in [
            json!([row, {"puuid": OTHER, "championId": 81, "championLevel": 4, "championPoints": 2800}]),
            json!([row, row]),
            json!([{"championId": 22, "championLevel": 4, "championPoints": 2800}]),
            json!([{"puuid": PLAYER, "championId": 0, "championLevel": 4, "championPoints": 2800}]),
            json!([{"puuid": PLAYER, "championId": 22, "championLevel": 4, "championPoints": -1}]),
            json!({"masteries": []}),
            Value::Null,
        ] {
            assert!(matches!(project(data), Err(LcuError::InvalidPayload)));
        }
    }

    #[test]
    fn mastery_keeps_confirmed_empty_distinct_from_unavailable() {
        assert_eq!(json!(project(json!([])).ok()), json!([]));
        assert_eq!(json!(project(Value::Null).ok()), Value::Null);
    }
}
