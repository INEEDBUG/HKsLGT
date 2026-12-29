//! Statistics over the public, explicitly loaded histories in the current lineup.

use crate::lcu::{live_performance, LiveRecentMatch};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    cmp::Reverse,
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
};

const SIDE_SLOTS: usize = 10;
const HISTORY_LIMIT: usize = 50;
const MET_LIMIT: usize = 5;
const TOGETHER_MIN: u16 = 5;
const MASK_COUNT: usize = 1 << SIDE_SLOTS;
const FLASH_ID: u32 = 4;
type Slot = (usize, usize);
type Players<'a> = BTreeMap<Slot, Player<'a>>;
type Support = [u16; MASK_COUNT];

struct Sample<'a> {
    index: usize,
    game: &'a LiveRecentMatch,
    team_id: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WinLoss {
    wins: usize,
    losses: usize,
    count: usize,
    win_rate: f64,
    winning_streak: usize,
    losing_streak: usize,
}

#[derive(Default, Serialize)]
struct Totals {
    kills: u64,
    deaths: u64,
    assists: u64,
}

impl Totals {
    fn add(&mut self, game: &LiveRecentMatch) {
        self.kills += u64::from(game.kills);
        self.deaths += u64::from(game.deaths);
        self.assists += u64::from(game.assists);
    }

    fn kda(&self) -> f64 {
        (self.kills + self.assists) as f64 / self.deaths.max(1) as f64
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Usage {
    id: u32,
    count: usize,
    wins: usize,
    #[serde(flatten)]
    totals: Totals,
    avg_kda: f64,
    win_rate: f64,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Spells {
    flash_on_d: usize,
    flash_on_f: usize,
}

struct Player<'a> {
    samples: Vec<Sample<'a>>,
    win_loss: WinLoss,
    totals: Totals,
    kda_cv: f64,
    usage: Vec<Usage>,
    spells: Spells,
}

#[derive(Serialize)]
struct Encounter {
    mine: usize,
    other: usize,
    ally: bool,
}

#[derive(Default, Serialize)]
struct Encounters {
    ally: usize,
    enemy: usize,
    rows: Vec<Encounter>,
}

pub(super) fn analyze(
    games: &BTreeMap<String, Vec<LiveRecentMatch>>,
    local: &str,
    parties: &[Vec<String>],
) -> Value {
    let players: Players<'_> = (0..2)
        .flat_map(|side| (0..SIDE_SLOTS).map(move |slot| (side, slot)))
        .filter_map(|slot| Some((slot, player_analysis(games.get(&slot_key(slot))?)?)))
        .collect();
    let local_slot = parse_slot(local);
    let local_player = local_slot.and_then(|slot| players.get(&slot));
    let cards: BTreeMap<_, _> = players
        .iter()
        .map(|(&slot, player)| {
            let met = if Some(slot) == local_slot {
                Encounters::default()
            } else {
                encounters(local_player, player)
            };
            (
                slot_key(slot),
                json!({
                    "count": player.win_loss.count,
                    "winLoss": {"all": &player.win_loss},
                    "summary": {
                        "kills": player.totals.kills,
                        "deaths": player.totals.deaths,
                        "assists": player.totals.assists,
                        "avgKda": player.totals.kda(),
                        "kdaCv": player.kda_cv,
                    },
                    "usage": &player.usage,
                    "spells": &player.spells,
                    "highWinRate": player.win_loss.count >= 16
                        && player.win_loss.wins * 20 >= player.win_loss.count * 17,
                    "met": met,
                    "performance": live_performance::aggregate(
                        player.samples.iter().map(|sample| &sample.game.performance),
                    ),
                }),
            )
        })
        .collect();
    json!({
        "players": cards,
        "teams": [team_analysis(&players, 0), team_analysis(&players, 1)],
        "groups": groups(&players, parties),
    })
}

fn parse_slot(key: &str) -> Option<Slot> {
    let [side @ (b'0' | b'1'), b'/', slot @ b'0'..=b'9'] = *key.as_bytes() else {
        return None;
    };
    Some(((side - b'0') as usize, (slot - b'0') as usize))
}

fn slot_key((side, slot): Slot) -> String {
    format!("{side}/{slot}")
}

fn player_analysis(games: &[LiveRecentMatch]) -> Option<Player<'_>> {
    let mut unique = BTreeMap::<u64, Option<Sample<'_>>>::new();
    for (index, game) in games.iter().take(HISTORY_LIMIT).enumerate() {
        if game.game_id == 0 || !(1..100_000).contains(&game.champion_id) {
            continue;
        }
        let team_id = game.team_id.filter(|id| *id > 0);
        match unique.entry(game.game_id) {
            Entry::Vacant(entry) => {
                entry.insert(Some(Sample {
                    index,
                    game,
                    team_id,
                }));
            }
            Entry::Occupied(mut entry) => {
                if let Some(prior) = entry.get_mut() {
                    let old = prior.game;
                    if (
                        old.champion_id,
                        old.started_at,
                        old.game_mode,
                        old.win,
                        old.kills,
                        old.deaths,
                        old.assists,
                    ) != (
                        game.champion_id,
                        game.started_at,
                        game.game_mode,
                        game.win,
                        game.kills,
                        game.deaths,
                        game.assists,
                    ) {
                        *entry.get_mut() = None;
                    } else if prior.team_id != team_id {
                        prior.team_id = None;
                    }
                }
            }
        }
    }
    let mut samples: Vec<_> = unique.into_values().flatten().collect();
    samples.sort_unstable_by_key(|sample| (Reverse(sample.game.started_at), sample.index));
    let first_won = samples.first()?.game.win;
    let count = samples.len();
    let wins = samples.iter().filter(|sample| sample.game.win).count();
    let streak = samples
        .iter()
        .take_while(|sample| sample.game.win == first_won)
        .count();
    let mut totals = Totals::default();
    let mut spells = Spells::default();
    let mut usage = BTreeMap::new();
    let mut kdas = Vec::with_capacity(count);
    for sample in &samples {
        let game = sample.game;
        totals.add(game);
        if let Some([d, f]) = game.extras.spells {
            spells.flash_on_d += usize::from(d == Some(FLASH_ID));
            spells.flash_on_f += usize::from(f == Some(FLASH_ID));
        }
        kdas.push(
            (f64::from(game.kills) + f64::from(game.assists)) / f64::from(game.deaths.max(1)),
        );
        let entry = usage.entry(game.champion_id).or_insert(Usage {
            id: game.champion_id,
            ..Usage::default()
        });
        entry.count += 1;
        entry.wins += usize::from(game.win);
        entry.totals.add(game);
    }
    for entry in usage.values_mut() {
        entry.avg_kda = entry.totals.kda();
        entry.win_rate = entry.wins as f64 / entry.count as f64;
    }
    let mut usage: Vec<_> = usage.into_values().collect();
    usage.sort_unstable_by_key(|champion| (Reverse(champion.count), champion.id));
    let mean = kdas.iter().sum::<f64>() / count as f64;
    let kda_cv = if mean == 0.0 {
        -1.0
    } else {
        let variance = kdas.iter().map(|kda| (kda - mean).powi(2)).sum::<f64>() / count as f64;
        variance.sqrt() / mean
    };
    Some(Player {
        samples,
        win_loss: WinLoss {
            wins,
            losses: count - wins,
            count,
            win_rate: wins as f64 / count as f64,
            winning_streak: if first_won { streak } else { 0 },
            losing_streak: if first_won { 0 } else { streak },
        },
        totals,
        kda_cv,
        usage,
        spells,
    })
}

fn encounters(local: Option<&Player<'_>>, other: &Player<'_>) -> Encounters {
    let mut result = Encounters::default();
    let Some(local) = local else { return result };
    let other_games: BTreeMap<_, _> = other
        .samples
        .iter()
        .map(|row| (row.game.game_id, row))
        .collect();
    for mine in &local.samples {
        let Some(theirs) = other_games.get(&mine.game.game_id) else {
            continue;
        };
        let Some((mine_team, their_team)) = mine.team_id.zip(theirs.team_id) else {
            continue;
        };
        let ally = mine_team == their_team;
        if ally {
            result.ally += 1;
        } else {
            result.enemy += 1;
        }
        if result.rows.len() < MET_LIMIT {
            result.rows.push(Encounter {
                mine: mine.index,
                other: theirs.index,
                ally,
            });
        }
    }
    result
}

fn team_analysis(players: &Players<'_>, side: usize) -> Option<Value> {
    let mut totals = Totals::default();
    let mut wins = 0;
    let mut games = 0;
    let mut count = 0;
    for (_, player) in players.range((side, 0)..(side, SIDE_SLOTS)) {
        wins += player.win_loss.wins;
        games += player.win_loss.count;
        totals.kills += player.totals.kills;
        totals.deaths += player.totals.deaths;
        totals.assists += player.totals.assists;
        count += 1;
    }
    (games > 0).then(|| {
        json!({
            "wins": wins,
            "games": games,
            "kills": totals.kills,
            "deaths": totals.deaths,
            "assists": totals.assists,
            "avgKda": totals.kda(),
            "avgWinRate": wins as f64 / games as f64,
            "players": count,
        })
    })
}

fn together_support(players: &Players<'_>, side: usize) -> Support {
    let mut game_teams = BTreeMap::<(u64, u32), usize>::new();
    for (&(_, slot), player) in players.range((side, 0)..(side, SIDE_SLOTS)) {
        for sample in &player.samples {
            if let Some(team_id) = sample.team_id {
                *game_teams
                    .entry((sample.game.game_id, team_id))
                    .or_default() |= 1 << slot;
            }
        }
    }
    let mut support = [0u16; MASK_COUNT];
    for mask in game_teams.into_values() {
        support[mask] += 1;
    }
    // Sum exact group masks into their subsets in 10 × 1024 steps per current team.
    // Since each player has at most one team per game, a group cannot count a game twice.
    for slot in 0..SIDE_SLOTS {
        let bit = 1 << slot;
        for mask in 0..MASK_COUNT {
            if mask & bit == 0 {
                let additional = support[mask | bit];
                support[mask] += additional;
            }
        }
    }
    support
}

fn client_group(party: &[String]) -> Option<(usize, usize)> {
    if party.len() > SIDE_SLOTS {
        return None;
    }
    let mut slots = party.iter().filter_map(|key| parse_slot(key));
    let (side, first) = slots.next()?;
    let mut mask = 1usize << first;
    for (member_side, member) in slots {
        if member_side != side {
            return None;
        }
        mask |= 1 << member;
    }
    (mask.count_ones() >= 2).then_some((side, mask))
}

fn mask_slots(mask: usize) -> impl Iterator<Item = usize> {
    (0..SIDE_SLOTS).filter(move |slot| mask & (1 << *slot) != 0)
}

fn group_kind(players: &Players<'_>, side: usize, mask: usize) -> Option<&'static str> {
    let members: Vec<_> = mask_slots(mask)
        .map(|slot| Some(&players.get(&(side, slot))?.win_loss))
        .collect::<Option<_>>()?;
    let streaks: usize = members.iter().map(|member| member.winning_streak).sum();
    if members.len() >= 3
        && members.iter().any(|member| {
            member.count >= 13
                && member.wins * 10 >= member.count * 9
                && streaks - member.winning_streak >= 4 * (members.len() - 1)
        })
    {
        Some("win-rate-team")
    } else if members.len() >= 2
        && members
            .iter()
            .all(|member| member.count >= 2 && member.wins * 4 <= member.count)
    {
        Some("loss-rate-team")
    } else {
        None
    }
}

fn group(players: &Players<'_>, side: usize, mask: usize, source: &str, together: u16) -> Value {
    let members: Vec<_> = mask_slots(mask)
        .map(|slot| slot_key((side, slot)))
        .collect();
    json!({"players": members, "source": source, "together": together, "kind": group_kind(players, side, mask)})
}

fn groups(players: &Players<'_>, parties: &[Vec<String>]) -> Vec<Value> {
    let client: BTreeSet<_> = parties
        .iter()
        .take(2 * SIDE_SLOTS)
        .filter_map(|party| client_group(party))
        .collect();
    let support = [together_support(players, 0), together_support(players, 1)];
    let mut result = Vec::new();
    let mut assigned = [0; 2];
    for (side, mask) in client {
        assigned[side] |= mask;
        result.push(group(players, side, mask, "client", support[side][mask]));
    }
    for side in 0..2 {
        let data = &support[side];
        let unassigned = (MASK_COUNT - 1) & !assigned[side];
        let qualifies = |mask: usize| mask & !unassigned == 0 && data[mask] >= TOGETHER_MIN;
        let candidates: Vec<_> = (1..MASK_COUNT)
            .filter(|&mask| mask.count_ones() >= 2 && qualifies(mask))
            // A strict superset qualifies only if a one-member extension does.
            .filter(|&mask| {
                !mask_slots(unassigned & !mask).any(|slot| qualifies(mask | (1 << slot)))
            })
            .collect();
        // A player has only one party colour. Don't merge overlapping sets or
        // break ties by roster order. Require a unique strongest group for
        // every member of a proposed party.
        for &mask in &candidates {
            if candidates
                .iter()
                .any(|&other| other != mask && other & mask != 0 && data[other] >= data[mask])
            {
                continue;
            }
            result.push(group(players, side, mask, "history", data[mask]));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use maxgamestudio_league_core::aram_queue::AramMode;

    fn game(id: u64, team_id: Option<u32>, win: bool) -> LiveRecentMatch {
        LiveRecentMatch {
            game_id: id,
            participant_id: 1,
            team_id,
            champion_id: 22,
            started_at: 10_000 + id,
            game_mode: AramMode::Aram,
            duration_seconds: 1_000,
            win,
            kills: 3,
            deaths: 2,
            assists: 5,
            extras: Default::default(),
            performance: Default::default(),
        }
    }

    fn series(ids: std::ops::RangeInclusive<u64>, team_id: u32, win: bool) -> Vec<LiveRecentMatch> {
        ids.map(|id| game(id, Some(team_id), win)).collect()
    }

    fn party(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    #[test]
    fn aggregates_unique_recent_games_like_akari_and_leaves_unread_cards_out() {
        let mut won = game(3, Some(100), true);
        won.deaths = 0;
        let mut lost = game(1, Some(100), false);
        lost.champion_id = 99;
        lost.kills = 0;
        lost.assists = 1;
        let games = BTreeMap::from([
            (
                "0/0".into(),
                vec![lost, won.clone(), game(2, Some(100), true), won],
            ),
            ("0/1".into(), vec![game(4, Some(100), false)]),
            ("1/0".into(), vec![]),
            ("0/10".into(), vec![game(9, Some(100), true)]),
        ]);
        let result = analyze(&games, "0/0", &[]);
        let own = &result["players"]["0/0"];
        assert_eq!(own["count"], 3);
        assert_eq!(
            own["winLoss"]["all"],
            json!({
                "wins":2,"losses":1,"count":3,"winRate":2.0/3.0,"winningStreak":2,"losingStreak":0
            })
        );
        assert_eq!(own["summary"]["avgKda"], 17.0 / 4.0);
        let mean = (0.5_f64 + 4.0 + 8.0) / 3.0;
        let variance = ((0.5 - mean).powi(2) + (4.0 - mean).powi(2) + (8.0 - mean).powi(2)) / 3.0;
        assert!((own["summary"]["kdaCv"].as_f64().unwrap() - variance.sqrt() / mean).abs() < 1e-12);
        assert_eq!(
            own["usage"],
            json!([
                {"id":22,"count":2,"wins":2,"kills":6,"deaths":2,"assists":10,"avgKda":8.0,"winRate":1.0},
                {"id":99,"count":1,"wins":0,"kills":0,"deaths":2,"assists":1,"avgKda":0.5,"winRate":0.0},
            ])
        );
        assert_eq!(
            result["teams"],
            json!([
                {"wins":2,"games":4,"kills":9,"deaths":6,"assists":16,"avgKda":25.0/6.0,"avgWinRate":0.5,"players":2},
                null
            ])
        );
        assert!(result["players"].get("1/0").is_none());
        assert!(result["players"].get("0/10").is_none());
        assert_eq!(
            own["performance"],
            json!({"count":3,"summary":{},"akariScore":null})
        );
    }

    #[test]
    fn counts_flash_on_its_original_key_from_deduplicated_history() {
        let mut on_d = game(5, Some(100), true);
        on_d.extras.spells = Some([Some(4), Some(11)]);
        let mut on_f = game(4, Some(100), false);
        on_f.extras.spells = Some([None, Some(4)]);
        let mut no_flash = game(3, Some(100), true);
        no_flash.extras.spells = Some([Some(11), Some(21)]);
        let games = BTreeMap::from([(
            "0/0".into(),
            vec![on_d.clone(), on_d, on_f, no_flash, game(2, Some(100), true)],
        )]);
        let result = analyze(&games, "0/0", &[]);
        assert_eq!(
            result["players"]["0/0"]["spells"],
            json!({"flashOnD":1,"flashOnF":1})
        );
    }

    #[test]
    fn groups_use_common_games_without_joining_overlapping_pairs_or_current_sides() {
        let games = BTreeMap::from([
            ("0/0".into(), series(1..=5, 100, true)),
            ("0/1".into(), series(1..=10, 100, false)),
            ("0/2".into(), series(6..=10, 100, false)),
            ("1/0".into(), series(1..=10, 100, false)),
            ("1/1".into(), series(1..=10, 200, false)),
        ]);
        let result = analyze(&games, "0/0", &[]);
        assert_eq!(
            result["groups"],
            json!([]),
            "tied overlapping pairs are inconclusive"
        );
        let mut stronger = games.clone();
        for key in ["0/1", "0/2"] {
            stronger
                .get_mut(key)
                .unwrap()
                .push(game(11, Some(100), false));
        }
        assert_eq!(
            analyze(&stronger, "0/0", &[])["groups"],
            json!([
                {"players":["0/1","0/2"],"source":"history","together":6,"kind":"loss-rate-team"}
            ])
        );
        let result = analyze(
            &games,
            "0/0",
            &[party(&["0/1", "0/7"]), party(&["0/2", "1/1"])],
        );
        assert_eq!(
            result["groups"],
            json!([
                {"players":["0/1","0/7"],"source":"client","together":0,"kind":null}
            ])
        );
    }

    #[test]
    fn five_shared_games_require_all_members_on_the_same_team_and_equal_dates_alone_never_count() {
        let mut games = BTreeMap::from([
            ("0/0".into(), series(1..=5, 100, true)),
            ("0/1".into(), series(1..=5, 100, true)),
            ("0/2".into(), series(1..=5, 100, true)),
            ("0/3".into(), series(1..=5, 200, false)),
        ]);
        assert_eq!(
            analyze(&games, "0/0", &[])["groups"],
            json!([
                {"players":["0/0","0/1","0/2"],"source":"history","together":5,"kind":null}
            ])
        );
        for (i, rows) in games.values_mut().enumerate() {
            rows[0].game_id += 100 * i as u64;
        }
        assert_eq!(analyze(&games, "0/0", &[])["groups"], json!([]));
    }

    #[test]
    fn team_labels_require_all_members_and_apply_exact_thresholds() {
        let games = BTreeMap::from([
            ("0/0".into(), series(1..=16, 100, true)),
            ("0/1".into(), series(1..=4, 100, true)),
            ("0/2".into(), series(1..=4, 100, true)),
            ("1/0".into(), series(1..=2, 200, false)),
            ("1/1".into(), series(1..=2, 200, false)),
        ]);
        let result = analyze(
            &games,
            "0/0",
            &[
                party(&["0/0", "0/1", "0/2"]),
                party(&["0/0", "0/1"]),
                party(&["0/0", "0/1", "0/2", "0/3"]),
                party(&["1/0", "1/1"]),
            ],
        );
        assert_eq!(result["players"]["0/0"]["highWinRate"], true);
        assert_eq!(result["players"]["0/1"]["highWinRate"], false);
        let kinds: Vec<_> = result["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| &entry["kind"])
            .collect();
        assert_eq!(
            kinds,
            [
                &Value::Null,
                &json!("win-rate-team"),
                &Value::Null,
                &json!("loss-rate-team")
            ]
        );
    }

    #[test]
    fn encounters_keep_the_original_indices_and_count_only_clear_relationships() {
        let mut own = series(1..=9, 100, true);
        own.push(game(9, Some(200), true)); // Conflicting team for this game.
        let other: Vec<_> = (1..=9)
            .rev()
            .map(|id| {
                let team = if id == 8 {
                    None
                } else if id % 2 == 0 {
                    Some(200)
                } else {
                    Some(100)
                };
                game(id, team, id % 2 != 0)
            })
            .collect();
        let games = BTreeMap::from([("0/0".into(), own), ("1/0".into(), other)]);
        let result = analyze(&games, "0/0", &[]);
        assert_eq!(
            result["players"]["0/0"]["met"],
            json!({"ally":0,"enemy":0,"rows":[]})
        );
        assert_eq!(
            result["players"]["1/0"]["met"],
            json!({
                "ally":4,"enemy":3,"rows":[
                    {"mine":6,"other":2,"ally":true},
                    {"mine":5,"other":3,"ally":false},
                    {"mine":4,"other":4,"ally":true},
                    {"mine":3,"other":5,"ally":false},
                    {"mine":2,"other":6,"ally":true}
                ]
            })
        );
    }

    #[test]
    fn caps_samples_and_counts_the_shared_superset_only_when_everyone_was_together() {
        let games = BTreeMap::from([
            ("0/0".into(), series(1..=75, 100, true)),
            ("0/1".into(), series(1..=5, 100, true)),
            ("0/2".into(), series(1..=5, 100, true)),
        ]);
        let result = analyze(&games, "0/0", &[]);
        assert_eq!(result["players"]["0/0"]["count"], 50);
        assert_eq!(
            result["groups"],
            json!([
                {"players":["0/0","0/1","0/2"],"source":"history","together":5,"kind":"win-rate-team"}
            ])
        );
        assert!(!result.to_string().contains("gameId"));
    }
}
