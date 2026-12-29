//! Akari performance metrics from explicitly read, verified LCU match data.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const TEAM_SIZE: usize = 5;
const HISTORY_LIMIT: usize = 50;
const MAX_SCORE: f64 = 17.0;
const PING_FIELDS: [&str; 13] = [
    "allInPings",
    "assistMePings",
    "basicPings",
    "commandPings",
    "dangerPings",
    "enemyMissingPings",
    "enemyVisionPings",
    "getBackPings",
    "holdPings",
    "needVisionPings",
    "onMyWayPings",
    "retreatPings",
    "visionClearedPings",
];

type Metrics = BTreeMap<&'static str, f64>;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Performance {
    summary: Metrics,
    akari_score: Option<AkariScore>,
    #[serde(skip)]
    basis: Option<ScoreBasis>,
}

#[derive(Clone, Debug)]
struct ScoreBasis {
    kills: f64,
    deaths: f64,
    assists: f64,
    won: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct AkariScore {
    kda_score: f64,
    win_rate_score: f64,
    dmg_score: f64,
    dmg_taken_score: f64,
    healing_score: f64,
    cs_score: f64,
    gold_score: f64,
    participation_score: f64,
    vision_score: f64,
    total: f64,
    max_score: f64,
    outstanding: bool,
    extraordinary: bool,
    count: usize,
}

impl AkariScore {
    fn finish(&mut self) {
        self.total = self.kda_score
            + self.win_rate_score
            + self.dmg_score
            + self.dmg_taken_score
            + self.healing_score
            + self.cs_score
            + self.gold_score
            + self.participation_score
            + self.vision_score;
        self.max_score = MAX_SCORE;
        self.outstanding = self.count >= 5 && self.total >= 6.5;
        self.extraordinary = self.count >= 8 && self.total >= 8.0;
    }
}

pub(crate) fn project(game: &Value, participant_id: u32) -> Performance {
    let mut result = Performance::default();
    let Some(participants) = game["participants"]
        .as_array()
        .filter(|p| p.len() <= 2 * TEAM_SIZE)
    else {
        return result;
    };
    if participant_id == 0 {
        return result;
    }
    let mut matches = participants
        .iter()
        .filter(|p| p["participantId"].as_u64() == Some(u64::from(participant_id)));
    let Some(owner) = matches.next().filter(|_| matches.next().is_none()) else {
        return result;
    };
    let stats = &owner["stats"];
    let damage = stat(stats, "totalDamageDealtToChampions");
    let gold = stat(stats, "goldEarned");
    let mins = stat(game, "gameDuration")
        .filter(|duration| *duration > 0.0)
        .map(|duration| duration / 60.0);
    let summary = &mut result.summary;
    record(
        summary,
        "championDamagePerMinute",
        damage.zip(mins).map(|(value, min)| value / min),
    );
    record(
        summary,
        "damageGoldEfficiency",
        damage.zip(gold).map(|(value, gold)| value / gold.max(1.0)),
    );
    record(summary, "cs", cs(stats));
    record(
        summary,
        "csPerMinute",
        cs(stats).zip(mins).map(|(value, min)| value / min),
    );
    record(summary, "visionScore", stat(stats, "visionScore"));
    record(
        summary,
        "soloKills",
        consistent_stat(stats, &stats["challenges"], "soloKills"),
    );
    let pings = stats.get("pings").unwrap_or(stats);
    record(
        summary,
        "enemyMissingPings",
        consistent_stat(stats, pings, "enemyMissingPings"),
    );
    record(
        summary,
        "pings",
        PING_FIELDS
            .iter()
            .map(|field| consistent_stat(stats, pings, field))
            .sum::<Option<f64>>(),
    );

    if !matches!(game["gameMode"].as_str(), Some("ARAM" | "KIWI")) {
        return result;
    }
    let Some(team) = complete_team(participants, owner) else {
        return result;
    };
    for (field, keys) in [
        (
            "totalDamageDealtToChampions",
            [
                "championDamageRatioToTeamMax",
                "championDamageRatioToMax",
                "championDamagePercentageOfTeam",
            ],
        ),
        (
            "totalDamageTaken",
            [
                "damageTakenRatioToTeamMax",
                "damageTakenRatioToMax",
                "damageTakenPercentageOfTeam",
            ],
        ),
        (
            "goldEarned",
            [
                "goldRatioToTeamMax",
                "goldRatioToMax",
                "goldPercentageOfTeam",
            ],
        ),
        (
            "totalMinionsKilled",
            ["csRatioToTeamMax", "csRatioToMax", "csPercentageOfTeam"],
        ),
        (
            "damageDealtToTurrets",
            [
                "towerDamageRatioToTeamMax",
                "towerDamageRatioToMax",
                "towerDamagePercentageOfTeam",
            ],
        ),
    ] {
        relative_metrics(summary, participants, &team, stats, field, keys);
    }
    let vision_total = sum_stat(&team, "visionScore");
    record(
        summary,
        "visionScorePercentageOfTeam",
        stat(stats, "visionScore")
            .zip(vision_total)
            .map(|(value, total)| value / total.max(1.0)),
    );
    record(
        summary,
        "healingRatioToTeamAverageDamageTaken",
        stat(stats, "totalHeal")
            .zip(sum_stat(&team, "totalDamageTaken"))
            .map(|(value, taken)| value / nonzero(taken / TEAM_SIZE as f64)),
    );
    let kills = stat(stats, "kills");
    let assists = stat(stats, "assists");
    let team_kills = sum_stat(&team, "kills");
    let participation =
        kills
            .zip(assists)
            .zip(team_kills)
            .and_then(|((kills, assists), team_kills)| {
                (kills + assists <= team_kills).then(|| (kills + assists) / team_kills.max(1.0))
            });
    record(summary, "killParticipation", participation);
    if let Some(((kills, team_kills), (damage, team_damage))) = kills
        .zip(team_kills)
        .zip(damage.zip(sum_stat(&team, "totalDamageDealtToChampions")))
    {
        let efficiency = if team_kills == 0.0 || team_damage == 0.0 {
            Some(1.0)
        } else if damage > 0.0 {
            Some((kills / team_kills) / (damage / team_damage))
        } else {
            None
        };
        record(summary, "killDamageEfficiency", efficiency);
    }
    if let Some((basis, score)) = single_score(stats, summary) {
        result.basis = Some(basis);
        result.akari_score = Some(score);
    }
    result
}

fn stat(stats: &Value, field: &str) -> Option<f64> {
    Some(f64::from(u32::try_from(stats.get(field)?.as_u64()?).ok()?))
}

fn consistent_stat(stats: &Value, nested: &Value, field: &str) -> Option<f64> {
    match (stats.get(field), nested.get(field)) {
        (Some(_), Some(_)) => {
            stat(stats, field).filter(|value| stat(nested, field) == Some(*value))
        }
        (Some(_), None) => stat(stats, field),
        (None, Some(_)) => stat(nested, field),
        _ => None,
    }
}

fn cs(stats: &Value) -> Option<f64> {
    Some(stat(stats, "totalMinionsKilled")? + stat(stats, "neutralMinionsKilled")?)
}

fn nonzero(number: f64) -> f64 {
    if number == 0.0 {
        1.0
    } else {
        number
    }
}

fn record(summary: &mut Metrics, key: &'static str, value: Option<f64>) {
    if let Some(value) = value.filter(|value| value.is_finite()) {
        summary.insert(key, value);
    }
}

fn complete_team<'a>(participants: &'a [Value], owner: &Value) -> Option<Vec<&'a Value>> {
    if participants.len() != 2 * TEAM_SIZE {
        return None;
    }
    let owner_side = owner["teamId"]
        .as_u64()
        .filter(|side| matches!(*side, 100 | 200))?;
    let mut unique = BTreeSet::new();
    let mut team = Vec::with_capacity(TEAM_SIZE);
    for row in participants {
        let id = row["participantId"].as_u64().filter(|id| *id > 0)?;
        let side = row["teamId"]
            .as_u64()
            .filter(|side| matches!(*side, 100 | 200))?;
        if !unique.insert(id) {
            return None;
        }
        if side == owner_side {
            team.push(&row["stats"]);
        }
    }
    (team.len() == TEAM_SIZE).then_some(team)
}

fn sum_stat(stats: &[&Value], field: &str) -> Option<f64> {
    stats.iter().map(|stats| stat(stats, field)).sum()
}

fn relative_metrics(
    summary: &mut Metrics,
    everyone: &[Value],
    team: &[&Value],
    owner: &Value,
    field: &str,
    [team_key, all_key, share_key]: [&'static str; 3],
) {
    let read = |stats: &Value| {
        if field == "totalMinionsKilled" {
            cs(stats)
        } else {
            stat(stats, field)
        }
    };
    let Some(value) = read(owner) else { return };
    let team_values: Option<Vec<_>> = team.iter().map(|stats| read(stats)).collect();
    let max_everyone = everyone
        .iter()
        .map(|row| read(&row["stats"]))
        .try_fold(0.0_f64, |max, n| Some(max.max(n?)));
    if let Some(team_values) = team_values {
        let total = team_values.iter().sum::<f64>();
        let max = team_values.into_iter().fold(0.0_f64, f64::max);
        record(summary, share_key, Some(value / total.max(1.0)));
        record(summary, team_key, Some(value / max.max(1.0)));
    }
    record(
        summary,
        all_key,
        max_everyone.map(|max| value / max.max(1.0)),
    );
}

fn linear(value: f64, low: f64, high: f64, score: f64) -> f64 {
    (value.clamp(low, high) - low) / (high - low) * score
}

fn kda_score(kills: f64, deaths: f64, assists: f64) -> f64 {
    ((((kills + assists) / deaths.max(1.0) - 2.0).max(0.0)).sqrt() * (3.0 / 7.0)).min(1.0)
}

fn single_score(stats: &Value, summary: &Metrics) -> Option<(ScoreBasis, AkariScore)> {
    let basis = ScoreBasis {
        kills: stat(stats, "kills")?,
        deaths: stat(stats, "deaths")?,
        assists: stat(stats, "assists")?,
        won: stats["win"].as_bool()?,
    };
    let metric = |key| summary.get(key).copied();
    let contribution = |key| metric(key).map(|share| share * TEAM_SIZE as f64);
    let mut score = AkariScore {
        kda_score: kda_score(basis.kills, basis.deaths, basis.assists),
        win_rate_score: f64::from(u8::from(basis.won)),
        dmg_score: linear(
            contribution("championDamagePercentageOfTeam")?,
            1.0,
            2.0,
            3.0,
        ),
        dmg_taken_score: linear(contribution("damageTakenPercentageOfTeam")?, 1.0, 2.0, 2.0),
        healing_score: linear(
            metric("healingRatioToTeamAverageDamageTaken")?,
            0.2,
            1.4,
            2.0,
        ),
        cs_score: linear(metric("csPerMinute")?, 5.0, 10.0, 2.0),
        gold_score: linear(contribution("goldPercentageOfTeam")?, 1.0, 1.5, 2.0),
        participation_score: linear(metric("killParticipation")?, 0.3, 1.0, 2.0),
        vision_score: linear(contribution("visionScorePercentageOfTeam")?, 1.0, 2.0, 2.0),
        count: 1,
        ..AkariScore::default()
    };
    score.finish();
    Some((basis, score))
}

pub(crate) fn aggregate<'a>(samples: impl Iterator<Item = &'a Performance>) -> Value {
    let mut count = 0;
    let mut metrics = BTreeMap::<&str, (f64, usize)>::new();
    let mut score = AkariScore::default();
    let mut kills = 0.0;
    let mut deaths = 0.0;
    let mut assists = 0.0;
    let mut wins = 0usize;
    for sample in samples.take(HISTORY_LIMIT) {
        count += 1;
        for (&key, &value) in &sample.summary {
            let (sum, n) = metrics.entry(key).or_default();
            *sum += value;
            *n += 1;
        }
        if let Some((basis, game)) = sample.basis.as_ref().zip(sample.akari_score.as_ref()) {
            kills += basis.kills;
            deaths += basis.deaths;
            assists += basis.assists;
            wins += usize::from(basis.won);
            score.count += 1;
            score.dmg_score += game.dmg_score;
            score.dmg_taken_score += game.dmg_taken_score;
            score.healing_score += game.healing_score;
            score.cs_score += game.cs_score;
            score.gold_score += game.gold_score;
            score.participation_score += game.participation_score;
            score.vision_score += game.vision_score;
        }
    }
    let summary: BTreeMap<_, _> = metrics
        .into_iter()
        .map(|(key, (sum, n))| {
            let key = format!("avg{}{}", key[..1].to_ascii_uppercase(), &key[1..]);
            (key, json!({"value": sum / n as f64, "count": n}))
        })
        .collect();
    let akari_score = (score.count > 0).then(|| {
        let games = score.count as f64;
        score.kda_score = kda_score(kills, deaths, assists);
        score.win_rate_score = linear(wins as f64 / games, 0.5, 1.0, 1.0);
        score.dmg_score /= games;
        score.dmg_taken_score /= games;
        score.healing_score /= games;
        score.cs_score /= games;
        score.gold_score /= games;
        score.participation_score /= games;
        score.vision_score /= games;
        score.finish();
        score
    });
    json!({"count": count, "summary": summary, "akariScore": akari_score})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        let mut participants: Vec<_> = (1..=10)
            .map(|id| {
                let team = if id <= 5 { 100 } else { 200 };
                json!({
                    "participantId": id, "teamId": team, "championId": 22,
                    "stats":{
                        "kills": 2, "deaths": 3, "assists": 1, "win": team == 100,
                        "totalDamageDealtToChampions": if team == 100 { 5000 } else { 90000 },
                        "totalDamageTaken": 10000, "goldEarned": 5000, "totalHeal": 0,
                        "totalMinionsKilled": 25, "neutralMinionsKilled": 0, "visionScore": 1,
                    },
                })
            })
            .collect();
        participants[1]["stats"] = json!({
            "kills": 10, "deaths": 2, "assists": 5, "win": true,
            "totalDamageDealtToChampions": 30000, "totalDamageTaken": 30000, "goldEarned": 15000,
            "totalHeal": 16000, "totalMinionsKilled": 180, "neutralMinionsKilled": 20, "visionScore": 10,
        });
        participants.reverse();
        json!({"gameMode":"ARAM","gameDuration":1200,"participants":participants})
    }

    fn owner(game: &mut Value) -> &mut Value {
        &mut game["participants"][8]
    }

    fn close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-10, "{actual} != {expected}");
    }

    #[test]
    fn computes_single_game_breakdown_using_only_the_owners_team() {
        let performance = project(&fixture(), 2);
        let m = &performance.summary;
        close(m["championDamagePercentageOfTeam"], 0.6);
        close(m["championDamageRatioToMax"], 1.0 / 3.0);
        close(m["damageTakenPercentageOfTeam"], 3.0 / 7.0);
        close(m["goldPercentageOfTeam"], 3.0 / 7.0);
        close(m["damageGoldEfficiency"], 2.0);
        close(m["killParticipation"], 15.0 / 18.0);
        close(m["killDamageEfficiency"], (10.0 / 18.0) / 0.6);
        close(m["championDamagePerMinute"], 1500.0);
        close(m["csPerMinute"], 10.0);
        close(m["visionScore"], 10.0);
        assert!(!m.contains_key("pings"));
        assert!(!m.contains_key("soloKills"));
        let score = performance.akari_score.unwrap();
        assert_eq!(score.count, 1);
        close(score.kda_score, 1.0);
        close(score.win_rate_score, 1.0);
        close(score.dmg_score, 3.0);
        close(score.dmg_taken_score, 2.0);
        close(score.healing_score, (16.0 / 14.0 - 0.2) / 1.2 * 2.0);
        close(score.cs_score, 2.0);
        close(score.gold_score, 2.0);
        close(score.participation_score, ((15.0 / 18.0) - 0.3) / 0.7 * 2.0);
        close(score.vision_score, 2.0);
        assert_eq!(score.max_score, 17.0);
        assert!(!score.outstanding && !score.extraordinary);
    }

    #[test]
    fn personal_metrics_survive_incomplete_rows_but_no_team_score_is_inferred() {
        let mut game = fixture();
        let target = owner(&mut game).clone();
        game["participants"] = json!([target]);
        let partial = project(&game, 2);
        assert!(partial.akari_score.is_none());
        assert_eq!(partial.summary["damageGoldEfficiency"], 2.0);
        assert_eq!(partial.summary["csPerMinute"], 10.0);
        assert!(!partial
            .summary
            .contains_key("championDamagePercentageOfTeam"));
        assert!(!partial.summary.contains_key("killParticipation"));
        assert!(!partial.summary.contains_key("killDamageEfficiency"));

        let mut game = fixture();
        game["participants"][9]["stats"]
            .as_object_mut()
            .unwrap()
            .remove("totalDamageDealtToChampions");
        let missing_damage = project(&game, 2);
        assert!(missing_damage.akari_score.is_none());
        assert!(!missing_damage
            .summary
            .contains_key("championDamagePercentageOfTeam"));
        assert!(missing_damage
            .summary
            .contains_key("damageTakenPercentageOfTeam"));
        let mut game = fixture();
        game["participants"][9]["teamId"] = json!(200);
        assert!(project(&game, 2).akari_score.is_none());
        game["participants"][9]["participantId"] = json!(2);
        assert!(project(&game, 2).summary.is_empty());
    }

    #[test]
    fn keeps_explicit_zero_and_rejects_missing_conflicting_or_invalid_pings() {
        let mut game = fixture();
        let stats = &mut owner(&mut game)["stats"];
        stats["visionScore"] = json!(0);
        stats["challenges"]["soloKills"] = json!(0);
        stats["pings"] = json!(PING_FIELDS
            .into_iter()
            .map(|field| (field, 1))
            .collect::<BTreeMap<_, _>>());
        let sample = project(&game, 2);
        assert_eq!(sample.summary["visionScore"], 0.0);
        assert_eq!(sample.summary["soloKills"], 0.0);
        assert_eq!(sample.summary["enemyMissingPings"], 1.0);
        assert_eq!(sample.summary["pings"], 13.0);
        let stats = &mut owner(&mut game)["stats"];
        stats["enemyMissingPings"] = json!(9);
        stats["totalMinionsKilled"] = json!(-1);
        let sample = project(&game, 2);
        assert!(!sample.summary.contains_key("pings"));
        assert!(!sample.summary.contains_key("enemyMissingPings"));
        assert!(!sample.summary.contains_key("csPerMinute"));
        assert!(sample.akari_score.is_none());
    }

    #[test]
    fn aggregate_uses_weighted_kda_and_win_rate_and_reports_each_metric_sample_count() {
        let first = project(&fixture(), 2);
        let mut game = fixture();
        let stats = &mut owner(&mut game)["stats"];
        stats["kills"] = json!(0);
        stats["assists"] = json!(0);
        stats["deaths"] = json!(40);
        stats["win"] = json!(false);
        let second = project(&game, 2);
        let missing = Performance::default();
        let result = aggregate([&first, &second, &missing].into_iter());
        assert_eq!(result["count"], 3);
        assert_eq!(result["akariScore"]["count"], 2);
        assert_eq!(result["akariScore"]["kdaScore"], 0.0);
        assert_eq!(result["akariScore"]["winRateScore"], 0.0);
        assert_eq!(
            result["summary"]["avgVisionScore"],
            json!({"value":10.0,"count":2})
        );
        assert!(result["summary"].get("avgSoloKills").is_none());

        let outstanding = aggregate(std::iter::repeat_n(&first, 5).chain([&missing]));
        assert_eq!(outstanding["count"], 6);
        assert_eq!(outstanding["akariScore"]["count"], 5);
        assert_eq!(outstanding["akariScore"]["outstanding"], true);
        assert_eq!(outstanding["akariScore"]["extraordinary"], false);
        let extraordinary = aggregate(std::iter::repeat_n(&first, 8));
        assert_eq!(extraordinary["akariScore"]["extraordinary"], true);
        assert_eq!(aggregate([&missing].into_iter())["akariScore"], Value::Null);
    }
}
