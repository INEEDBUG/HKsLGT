use super::LcuTransport;
use reqwest::{
    header::{ACCEPT, ACCEPT_ENCODING},
    RequestBuilder,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

const SCORE_URL: &str = "https://127.0.0.1:2999/liveclientdata/playerlist";
const SCORE_TIMEOUT: Duration = Duration::from_secs(2);
const SCORE_LIMIT: usize = 256 * 1024;
const MAX_TEAM_SIZE: usize = 10;
const MAX_ITEM_SLOTS: u8 = 7;
const UNAVAILABLE: &str = "live_score_unavailable";
const ROSTER_MISMATCH: &str = "live_score_roster_mismatch";
const ALIAS_UNAVAILABLE: &str = "live_alias_unavailable";

type ExpectedRoster = [Vec<Option<String>>; 2];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LivePlayer {
    team: LiveTeam,
    raw_champion_name: Option<String>,
    level: Option<u32>,
    scores: Option<LiveStats>,
    #[serde(default)]
    items: Vec<LiveItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum LiveTeam {
    Order,
    Chaos,
}

impl LiveTeam {
    fn side(&self) -> usize {
        match self {
            Self::Order => 0,
            Self::Chaos => 1,
        }
    }
}

// Read identity fields only for an explicit Rust-side alias request.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiveAliasPlayer {
    team: LiveTeam,
    raw_champion_name: Option<String>,
    riot_id: Option<String>,
    riot_id_game_name: Option<String>,
    riot_id_tag_line: Option<String>,
    is_bot: Option<bool>,
    is_hidden: Option<bool>,
    is_anonymous: Option<bool>,
    is_anonymized: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiveStats {
    kills: u32,
    deaths: u32,
    assists: u32,
    creep_score: u32,
}

#[derive(Deserialize)]
struct LiveItem {
    #[serde(rename = "itemID")]
    item_id: Option<i64>,
    slot: Option<i64>,
}

#[derive(Serialize)]
struct ScoreRow {
    level: u32,
    kills: u32,
    deaths: u32,
    assists: u32,
    cs: u32,
    items: Vec<u32>,
}

impl LivePlayer {
    fn score(&self) -> Option<ScoreRow> {
        let level = self.level.filter(|level| *level > 0)?;
        let stats = self.scores.as_ref()?;
        let mut items = BTreeMap::new();
        for item in &self.items {
            let valid_item = item
                .slot
                .and_then(|slot| u8::try_from(slot).ok())
                .filter(|slot| *slot < MAX_ITEM_SLOTS)
                .zip(item.item_id.and_then(|id| u32::try_from(id).ok()))
                .filter(|(_, id)| *id != 0);
            if let Some((slot, id)) = valid_item {
                // Conflicting entries cannot establish which item is in the slot.
                items
                    .entry(slot)
                    .and_modify(|existing| {
                        if *existing != Some(id) {
                            *existing = None;
                        }
                    })
                    .or_insert(Some(id));
            }
        }
        Some(ScoreRow {
            level,
            kills: stats.kills,
            deaths: stats.deaths,
            assists: stats.assists,
            cs: stats.creep_score,
            items: items.into_values().flatten().collect(),
        })
    }
}

impl LcuTransport {
    fn live_score_request(&self) -> RequestBuilder {
        // This listener is independent of the credential-bearing LCU port.
        let url = SCORE_URL;
        #[cfg(test)]
        let url = self
            .score_fixture_port
            .map(|port| url.replace(":2999/", &format!(":{port}/")))
            .unwrap_or_else(|| url.to_owned());
        self.client
            .get(url)
            .header(ACCEPT, "application/json")
            .header(ACCEPT_ENCODING, "identity")
            .timeout(SCORE_TIMEOUT)
    }

    pub(crate) async fn read_live_scores(
        &self,
        teams: &Value,
        champions: &Value,
    ) -> Result<Value, &'static str> {
        let roster = expected_roster(teams, champions)?;
        let players = Self::read_json(self.live_score_request(), SCORE_LIMIT)
            .await
            .map_err(|_| UNAVAILABLE)?
            .ok_or(UNAVAILABLE)?;
        let scores = project_scores(&roster, players)?;
        serde_json::to_value(scores).map_err(|_| UNAVAILABLE)
    }

    pub(crate) async fn read_live_alias(
        &self,
        teams: &Value,
        champions: &Value,
        side: usize,
        slot: usize,
    ) -> Result<String, &'static str> {
        let roster = expected_roster(teams, champions)?;
        let alias = requested_alias(&roster, side, slot)?;
        let players: Vec<LiveAliasPlayer> = Self::read_json(self.live_score_request(), SCORE_LIMIT)
            .await
            .map_err(|_| ALIAS_UNAVAILABLE)?
            .ok_or(ALIAS_UNAVAILABLE)?;
        select_live_alias(&roster, &players, side, alias)
    }
}

fn alias_key(alias: &str) -> Option<String> {
    (!alias.is_empty()
        && alias.len() <= 64
        && alias
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'))
    .then(|| alias.to_ascii_lowercase())
}

fn live_champion_alias(raw: Option<&str>) -> Option<String> {
    alias_key(raw?.strip_prefix("game_character_displayname_")?)
}

fn expected_roster(teams: &Value, champions: &Value) -> Result<ExpectedRoster, &'static str> {
    let [order, chaos] = teams.as_array().map(Vec::as_slice).ok_or(ROSTER_MISMATCH)? else {
        return Err(ROSTER_MISMATCH);
    };
    let champions = champions.as_object().ok_or(ROSTER_MISMATCH)?;
    let mut aliases_by_id = HashMap::new();
    let mut alias_counts = HashMap::new();
    for (id, info) in champions {
        if let Some(alias) = info["alias"].as_str().and_then(alias_key) {
            *alias_counts.entry(alias.clone()).or_insert(0usize) += 1;
            aliases_by_id.insert(id.as_str(), alias);
        }
    }

    let read_side = |team: &Value| -> Result<Vec<Option<String>>, &'static str> {
        let team = team
            .as_array()
            .filter(|side| (1..=MAX_TEAM_SIZE).contains(&side.len()))
            .ok_or(ROSTER_MISMATCH)?;
        let mut roster = Vec::with_capacity(team.len());
        for id in team {
            if id.is_null() {
                roster.push(None);
                continue;
            }
            let id = id
                .as_u64()
                .filter(|id| (1..100_000).contains(id))
                .ok_or(ROSTER_MISMATCH)?;
            let alias = aliases_by_id
                .get(id.to_string().as_str())
                .filter(|alias| alias_counts.get(*alias) == Some(&1))
                .cloned();
            roster.push(alias);
        }
        if roster.iter().all(Option::is_none) {
            return Err(ROSTER_MISMATCH);
        }
        Ok(roster)
    };
    Ok([read_side(order)?, read_side(chaos)?])
}

fn project_scores(
    roster: &ExpectedRoster,
    players: Vec<LivePlayer>,
) -> Result<[Vec<Option<ScoreRow>>; 2], &'static str> {
    let mut teams = [Vec::new(), Vec::new()];
    for player in players {
        let side = player.team.side();
        teams[side].push(player);
    }
    let [order, chaos] = teams;
    // The League client can still be one slot short in a running 5v5. Only
    // attach scores for the nine known slots, never infer the missing hero.
    let one_missing = [roster[0].len(), roster[1].len()];
    let partial = matches!(one_missing, [4, 5] | [5, 4])
        && roster.iter().flatten().all(Option::is_some)
        && order.len() == 5
        && chaos.len() == 5;
    if !partial && (roster[0].len() != order.len() || roster[1].len() != chaos.len()) {
        return Err(ROSTER_MISMATCH);
    }
    Ok([
        project_side(&roster[0], &order)?,
        project_side(&roster[1], &chaos)?,
    ])
}

fn project_side(
    expected: &[Option<String>],
    players: &[LivePlayer],
) -> Result<Vec<Option<ScoreRow>>, &'static str> {
    let mut by_alias: HashMap<String, Vec<&LivePlayer>> = HashMap::new();
    for player in players {
        if let Some(alias) = live_champion_alias(player.raw_champion_name.as_deref()) {
            by_alias.entry(alias).or_default().push(player);
        }
    }
    let mut counts = HashMap::new();
    for alias in expected.iter().flatten() {
        *counts.entry(alias).or_insert(0usize) += 1;
    }
    for (alias, count) in counts {
        if by_alias
            .get(alias)
            .is_none_or(|candidates| candidates.len() < count)
        {
            return Err(ROSTER_MISMATCH);
        }
    }
    Ok(expected
        .iter()
        .map(|alias| {
            let [player] = by_alias.get(alias.as_ref()?)?.as_slice() else {
                return None;
            };
            player.score()
        })
        .collect())
}

fn requested_alias(
    roster: &ExpectedRoster,
    side: usize,
    slot: usize,
) -> Result<&str, &'static str> {
    if roster.iter().flatten().any(Option::is_none) {
        return Err(ROSTER_MISMATCH);
    }
    let team = roster.get(side).ok_or(ALIAS_UNAVAILABLE)?;
    let alias = team
        .get(slot)
        .and_then(Option::as_deref)
        .ok_or(ALIAS_UNAVAILABLE)?;
    if team
        .iter()
        .filter(|other| other.as_deref() == Some(alias))
        .count()
        != 1
    {
        return Err(ALIAS_UNAVAILABLE);
    }
    Ok(alias)
}

fn select_live_alias(
    roster: &ExpectedRoster,
    players: &[LiveAliasPlayer],
    target_side: usize,
    target_alias: &str,
) -> Result<String, &'static str> {
    let mut remaining: [HashMap<&str, usize>; 2] = std::array::from_fn(|side| {
        let mut counts = HashMap::new();
        for alias in roster[side].iter().flatten() {
            *counts.entry(alias.as_str()).or_default() += 1;
        }
        counts
    });
    let mut target = None;
    for player in players {
        let side = player.team.side();
        let alias =
            live_champion_alias(player.raw_champion_name.as_deref()).ok_or(ROSTER_MISMATCH)?;
        let count = remaining[side]
            .get_mut(alias.as_str())
            .filter(|count| **count > 0)
            .ok_or(ROSTER_MISMATCH)?;
        *count -= 1;
        if side == target_side && alias == target_alias {
            target = Some(player);
        }
    }
    if remaining
        .iter()
        .any(|team| team.values().any(|count| *count != 0))
    {
        return Err(ROSTER_MISMATCH);
    }
    let riot_id = target.and_then(visible_riot_id).ok_or(ALIAS_UNAVAILABLE)?;
    let folded = riot_id.to_lowercase();
    if players
        .iter()
        .filter(|player| {
            player
                .riot_id
                .as_deref()
                .is_some_and(|id| id.trim().to_lowercase() == folded)
        })
        .count()
        != 1
    {
        return Err(ALIAS_UNAVAILABLE);
    }
    Ok(riot_id.to_owned())
}

fn visible_riot_id(player: &LiveAliasPlayer) -> Option<&str> {
    if player.is_bot != Some(false)
        || [player.is_hidden, player.is_anonymous, player.is_anonymized].contains(&Some(true))
    {
        return None;
    }
    let riot_id = player.riot_id.as_deref()?;
    let (name, tag) = riot_id.split_once('#')?;
    if riot_id.len() > 256
        || name.trim() != name
        || !name.chars().any(char::is_alphanumeric)
        || !name
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | '_' | '-' | '\'' | '’' | '·'))
        || tag.is_empty()
        || !tag.chars().all(char::is_alphanumeric)
        || player
            .riot_id_game_name
            .as_deref()
            .is_some_and(|part| part != name)
        || player
            .riot_id_tag_line
            .as_deref()
            .is_some_and(|part| part != tag)
        || is_placeholder(name)
        || is_placeholder(tag)
    {
        return None;
    }
    Some(riot_id)
}

fn is_placeholder(part: &str) -> bool {
    if part.chars().all(|ch| ch == '0') {
        return true;
    }
    let folded = part.to_lowercase();
    let stem =
        folded.trim_end_matches(|ch: char| ch.is_ascii_digit() || matches!(ch, ' ' | '_' | '-'));
    matches!(
        stem,
        "anonymous"
            | "hidden"
            | "unknown"
            | "redacted"
            | "placeholder"
            | "none"
            | "null"
            | "player"
            | "summoner"
            | "bot"
            | "computer"
            | "匿名"
            | "隐藏"
            | "未知"
            | "玩家"
            | "召唤师"
            | "机器人"
            | "电脑"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::{header, Method};
    use serde_json::json;

    fn champion_catalog() -> Value {
        json!({
            "1": {"alias": "Annie"},
            "2": {"alias": "Olaf"},
            "3": {"alias": "Galio"},
            "4": {"alias": "TwistedFate"}
        })
    }

    fn player(team: &str, alias: &str, kills: u32) -> Value {
        json!({
            "team": team,
            "rawChampionName": format!("game_character_displayname_{alias}"),
            "level": 12,
            "scores": {"kills": kills, "deaths": 2, "assists": 3, "creepScore": 42, "wardScore": 5},
            "items": [{"itemID": 3006, "slot": 4}, {"itemID": 0, "slot": 0},
                      {"itemID": 3153, "slot": 1}, {"itemID": 2003, "slot": 6},
                      {"itemID": -1, "slot": 2}, {"itemID": 777, "slot": 9}],
            "riotId": "Synthetic#TEST",
            "summonerName": "Synthetic name",
            "puuid": "synthetic-id",
        })
    }

    fn project(teams: Value, champions: Value, players: Value) -> Result<Value, &'static str> {
        let roster = expected_roster(&teams, &champions)?;
        let players = serde_json::from_value(players).map_err(|_| UNAVAILABLE)?;
        serde_json::to_value(project_scores(&roster, players)?).map_err(|_| UNAVAILABLE)
    }

    #[test]
    fn request_is_fixed_loopback_get_without_credentials_or_body() {
        let request = LcuTransport::new()
            .unwrap()
            .live_score_request()
            .build()
            .unwrap();
        assert_eq!(request.method(), Method::GET);
        assert_eq!(request.url().as_str(), SCORE_URL);
        assert_eq!(request.timeout(), Some(&SCORE_TIMEOUT));
        assert_eq!(request.headers()[header::ACCEPT], "application/json");
        assert_eq!(request.headers()[header::ACCEPT_ENCODING], "identity");
        assert!(request.headers().get(header::AUTHORIZATION).is_none());
        assert!(request.headers().get(header::COOKIE).is_none());
        assert!(request.body().is_none());
    }

    #[test]
    fn matches_by_side_and_alias_after_shuffling_and_exports_only_scores() {
        let scores = project(
            json!([[1, 2], [3, 4]]),
            champion_catalog(),
            json!([
                player("CHAOS", "TwistedFate", 4),
                player("ORDER", "OLAF", 2),
                player("CHAOS", "Galio", 3),
                player("ORDER", "Annie", 1)
            ]),
        )
        .unwrap();
        let row = |kills| {
            json!({"level": 12, "kills": kills, "deaths": 2, "assists": 3, "cs": 42,
                   "items": [3153, 3006, 2003]})
        };
        assert_eq!(scores, json!([[row(1), row(2)], [row(3), row(4)]]));
    }

    #[test]
    fn leaves_repeat_unknown_and_missing_score_slots_empty() {
        let mut missing = player("CHAOS", "Olaf", 5);
        missing.as_object_mut().unwrap().remove("scores");
        let scores = project(
            json!([[1, 1, null], [1, 2, 99]]),
            champion_catalog(),
            json!([
                player("ORDER", "Annie", 1),
                player("ORDER", "Annie", 2),
                player("ORDER", "Galio", 3),
                player("CHAOS", "Annie", 4),
                missing,
                player("CHAOS", "TwistedFate", 6)
            ]),
        )
        .unwrap();
        assert_eq!(scores[0], json!([null, null, null]));
        assert_eq!(scores[1][0]["kills"], 4);
        assert_eq!(scores[1][1], Value::Null);
        assert_eq!(scores[1][2], Value::Null);
    }

    #[test]
    fn handles_one_late_slot_only_when_all_nine_visible_heroes_agree() {
        let mut catalog = champion_catalog();
        catalog["5"] = json!({"alias":"Ashe"});
        let mut players = Vec::new();
        for team in ["ORDER", "CHAOS"] {
            for (i, alias) in ["Ashe", "TwistedFate", "Annie", "Olaf", "Galio"]
                .iter()
                .enumerate()
            {
                players.push(player(team, alias, i as u32));
            }
        }
        let partial = json!([[1, 2, 3, 4], [1, 2, 3, 4, 5]]);
        let scores = project(partial.clone(), catalog.clone(), json!(players)).unwrap();
        assert_eq!(scores[0].as_array().unwrap().len(), 4);
        assert_eq!(scores[0][0]["kills"], 2);
        assert_eq!(scores[1][4]["kills"], 0);
        players[2] = player("ORDER", "Other", 9);
        assert_eq!(
            project(partial, catalog, json!(players)),
            Err(ROSTER_MISMATCH)
        );
    }

    #[test]
    fn rejects_cross_team_mismatch_and_unverifiable_rosters() {
        assert_eq!(
            project(
                json!([[1], [2]]),
                champion_catalog(),
                json!([player("ORDER", "Olaf", 1), player("CHAOS", "Annie", 2)])
            ),
            Err(ROSTER_MISMATCH)
        );
        assert_eq!(
            project(
                json!([[1], [2]]),
                champion_catalog(),
                json!([
                    player("ORDER", "Annie", 1),
                    player("CHAOS", "Olaf", 2),
                    player("CHAOS", "Galio", 3)
                ])
            ),
            Err(ROSTER_MISMATCH)
        );
        for input in [
            json!([[1], [null]]),
            json!([[1], [2], [3]]),
            json!([[1], ["2"]]),
        ] {
            assert_eq!(
                expected_roster(&input, &champion_catalog()),
                Err(ROSTER_MISMATCH)
            );
        }
        let mut duplicate_alias = champion_catalog();
        duplicate_alias["9"] = json!({"alias": "ANNIE"});
        assert_eq!(
            expected_roster(&json!([[1], [2]]), &duplicate_alias),
            Err(ROSTER_MISMATCH)
        );
    }

    #[test]
    fn conflicting_slots_are_omitted_and_equipment_is_bounded() {
        let mut source = player("ORDER", "Annie", 1);
        source["items"] = Value::Array(
            (0..8)
                .rev()
                .map(|slot| json!({"slot": slot, "itemID": 100 + slot}))
                .chain([json!({"slot": 3, "itemID": 400})])
                .collect(),
        );
        let player: LivePlayer = serde_json::from_value(source).unwrap();
        assert_eq!(
            player.score().unwrap().items,
            [100, 101, 102, 104, 105, 106]
        );
    }

    fn alias_player(team: &str, alias: &str, riot_id: &str) -> Value {
        json!({
            "team": team,
            "rawChampionName": format!("game_character_displayname_{alias}"),
            "riotId": riot_id,
            "isBot": false,
        })
    }

    fn select_alias(
        teams: Value,
        rows: Vec<Value>,
        side: usize,
        slot: usize,
    ) -> Result<String, &'static str> {
        let roster = expected_roster(&teams, &champion_catalog())?;
        let alias = requested_alias(&roster, side, slot)?;
        let rows = serde_json::from_value::<Vec<LiveAliasPlayer>>(Value::Array(rows))
            .map_err(|_| ALIAS_UNAVAILABLE)?;
        select_live_alias(&roster, &rows, side, alias)
    }

    #[test]
    fn alias_is_exactly_one_explicit_riot_id_in_a_complete_matching_roster() {
        let mut target = alias_player("CHAOS", "ANNIE", "示例·玩家#CN1");
        target["riotIdGameName"] = json!("示例·玩家");
        target["riotIdTagLine"] = json!("CN1");
        let rows = vec![
            alias_player("ORDER", "Annie", "ExampleA#TEST"),
            alias_player("CHAOS", "Olaf", "ExampleB#TEST"),
            target,
        ];
        assert_eq!(
            select_alias(json!([[1], [1, 2]]), rows, 1, 0),
            Ok("示例·玩家#CN1".to_owned())
        );
    }

    #[test]
    fn alias_rejects_incomplete_rosters_extra_players_and_ambiguous_slots() {
        let order = alias_player("ORDER", "Annie", "ExampleA#TEST");
        let chaos = alias_player("CHAOS", "Olaf", "ExampleB#TEST");
        let rows = vec![order.clone(), chaos.clone()];
        assert_eq!(
            select_alias(json!([[1, null], [2]]), rows.clone(), 0, 0),
            Err(ROSTER_MISMATCH)
        );
        assert_eq!(
            select_alias(json!([[1, 1], [2]]), rows.clone(), 0, 0),
            Err(ALIAS_UNAVAILABLE)
        );
        assert_eq!(
            select_alias(json!([[1], [2]]), rows.clone(), 2, 0),
            Err(ALIAS_UNAVAILABLE)
        );
        assert_eq!(
            select_alias(json!([[1], [2]]), rows.clone(), 0, 1),
            Err(ALIAS_UNAVAILABLE)
        );
        let mut extra = rows.clone();
        extra.push(alias_player("CHAOS", "Galio", "ExampleC#TEST"));
        assert_eq!(
            select_alias(json!([[1], [2]]), extra, 0, 0),
            Err(ROSTER_MISMATCH)
        );
        assert_eq!(
            select_alias(json!([[1], [2, 3]]), rows, 0, 0),
            Err(ROSTER_MISMATCH)
        );
        assert_eq!(
            select_alias(json!([[2], [1]]), vec![order, chaos], 0, 0),
            Err(ROSTER_MISMATCH)
        );
    }

    #[test]
    fn alias_never_falls_back_to_split_names_bots_hidden_or_placeholder_ids() {
        let mut missing = alias_player("ORDER", "Annie", "ExampleA#TEST");
        let object = missing.as_object_mut().unwrap();
        object.remove("riotId");
        object.insert("summonerName".into(), json!("ExampleA#TEST"));
        object.insert("riotIdGameName".into(), json!("ExampleA"));
        object.insert("riotIdTagLine".into(), json!("TEST"));
        let mut rejected = vec![missing];
        for id in [
            "ExampleA",
            "ExampleA#",
            "ExampleA#TEST#extra",
            "Player 1#TEST",
            "Anonymous#NA1",
            "ExampleA#00000",
            "Exa***#TEST",
            " ExampleA#TEST",
            "ExampleA#TEST\n",
        ] {
            rejected.push(alias_player("ORDER", "Annie", id));
        }
        for (field, value) in [
            ("isBot", json!(true)),
            ("isBot", Value::Null),
            ("isHidden", json!(true)),
            ("isAnonymous", json!(true)),
            ("isAnonymized", json!(true)),
            ("riotIdTagLine", json!("OTHER")),
        ] {
            let mut entry = alias_player("ORDER", "Annie", "ExampleA#TEST");
            entry[field] = value;
            rejected.push(entry);
        }
        for entry in rejected {
            assert_eq!(
                select_alias(
                    json!([[1], [2]]),
                    vec![entry, alias_player("CHAOS", "Olaf", "ExampleB#TEST")],
                    0,
                    0
                ),
                Err(ALIAS_UNAVAILABLE)
            );
        }
    }

    #[test]
    fn alias_rejects_riot_ids_shared_across_distinct_players() {
        assert_eq!(
            select_alias(
                json!([[1], [2]]),
                vec![
                    alias_player("ORDER", "Annie", "ExampleA#TEST"),
                    alias_player("CHAOS", "Olaf", "examplea#test"),
                ],
                0,
                0,
            ),
            Err(ALIAS_UNAVAILABLE)
        );
    }
}
