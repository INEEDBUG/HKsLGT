use super::*;
use serde_json::{json, Value};

const PLAYER: &str = "b0000001-0000-4000-8000-000000000001";
const OTHER: &str = "b0000002-0000-4000-8000-000000000002";

// Synthetic identities and scores using the pinned Akari
// 2026-05-16-tencent-hn10 LCU page and q_450 / q_2400 game shapes.
fn game(id: u64, start: u64, mode: &str) -> Value {
    json!({
        "gameId": id, "gameCreation": start, "gameDuration": 953,
        "gameMode": mode, "platformId": "HN10", "endOfGameResult": "GameComplete",
        "participantIdentities": [
            {"participantId": 1, "player": {"puuid": OTHER}},
            {"participantId": 4, "player": {"puuid": PLAYER, "summonerName": "Not rendered"}}
        ],
        "participants": [
            {"participantId": 1, "championId": 1, "stats": {"win": false, "kills": 2, "deaths": 6, "assists": 3}},
            {"participantId": 4, "championId": 22, "stats": {"win": true, "kills": 7, "deaths": 8, "assists": 21}}
        ]
    })
}

fn project(platform: &str, account_id: u64, rows: Vec<Value>) -> Value {
    let reply: MatchHistoryResponse = serde_json::from_value(json!({
        "accountId": account_id, "platformId": platform, "games": {"games": rows}
    }))
    .unwrap();
    let shard = shard_from_platform("HN10").unwrap();
    let player = Puuid::parse(PLAYER).unwrap();
    serde_json::to_value(reply.project(&player, &shard, Some(42))).unwrap()
}

#[test]
fn projects_only_recent_verified_aram_matches_from_the_list_shape() {
    let mut kiwi = game(21, 1_778_860_291_493, "KIWI");
    kiwi["participantIdentities"] = json!([{"participantId": 9, "player": {"puuid": PLAYER}}]);
    kiwi["participants"][1]["participantId"] = json!(9);
    assert_eq!(
        project(
            "TENCENT_HN10",
            42,
            vec![
                game(20, 1_768_971_183_246, "ARAM"),
                game(19, 1_778_860_292_493, "URF"),
                kiwi,
            ]
        ),
        json!({
            "status": "ready",
            "matches": [
                {"gameId": "21", "gameMode": "KIWI", "startedAt": 1_778_860_291_493u64,
                 "durationSeconds": 953, "championId": 22, "outcome": "win", "kills": 7, "deaths": 8, "assists": 21},
                {"gameId": "20", "gameMode": "ARAM", "startedAt": 1_768_971_183_246u64,
                 "durationSeconds": 953, "championId": 22, "outcome": "win", "kills": 7, "deaths": 8, "assists": 21},
            ]
        })
    );
}

#[test]
fn live_history_keeps_completed_rows_and_keeps_analysis_identity_private() {
    let mut rows = (1..=9)
        .map(|id| {
            let mode = if id == 7 { "KIWI" } else { "ARAM" };
            let mut row = game(id, 1_768_971_183_240 + id, mode);
            row["participants"][0]["teamId"] = json!(100);
            row["participants"][1]["championId"] = json!(200 + id);
            row
        })
        .collect::<Vec<_>>();
    rows[8]["endOfGameResult"] = json!("Abort_AntiCheatExit");
    rows[7]["participants"][1]["stats"]["gameEndedInEarlySurrender"] = json!(true);
    rows[6]["participants"][1]["stats"]["win"] = json!(false);
    rows[6]["participants"][1]["teamId"] = json!(200);
    rows[5]["participants"][1]["teamId"] = json!(-100);
    rows[4]["participants"][1]["teamId"] = json!(100);
    rows[3]["participants"][1]["teamId"] = json!("200");
    let reply: LiveMatchHistoryResponse = serde_json::from_value(json!({
        "platformId":"HN10","games":{"games":rows}
    }))
    .unwrap();
    let player = Puuid::parse(PLAYER).unwrap();
    let shard = shard_from_platform("HN10").unwrap();
    let result = reply.project_live_self(&player, &shard).unwrap();
    assert_eq!(
        result
            .iter()
            .map(|game| (game.game_id, game.team_id))
            .collect::<Vec<_>>(),
        [
            (7, Some(200)),
            (6, None),
            (5, Some(100)),
            (4, None),
            (3, None),
            (2, None),
            (1, None)
        ]
    );
    assert_eq!(
        json!(&result),
        json!((1..=7u64)
            .rev()
            .map(|id| {
                json!({
                    "championId": 200 + id,
                    "startedAt": 1_768_971_183_240 + id,
                    "gameMode": if id == 7 { "KIWI" } else { "ARAM" },
                    "durationSeconds": 953,
                    "win": id != 7,
                    "kills": 7,
                    "deaths": 8,
                    "assists": 21,
                })
            })
            .collect::<Vec<_>>())
    );
}

#[test]
fn short_live_pages_enforce_the_same_identity_and_a_smaller_bound() {
    let project_short = |games: Vec<Value>, account: u64| {
        let reply: LiveMatchHistoryResponse = serde_json::from_value(json!({
            "platformId": "HN10", "accountId": account, "games": {"games": games}
        }))
        .unwrap();
        reply.project_live(
            &Puuid::parse(PLAYER).unwrap(),
            &shard_from_platform("HN10").unwrap(),
            Some(42),
            RecentMatchPage::LiveShort,
        )
    };
    let row = game(88, 1_768_971_183_246, "KIWI");
    assert!(project_short(vec![], 42).unwrap().is_empty());
    assert_eq!(project_short(vec![row.clone()], 42).unwrap().len(), 1);
    assert!(project_short(vec![row.clone(); 21], 42).is_none());
    assert!(project_short(vec![row.clone()], 43).is_none());
    let mut wrong = row.clone();
    wrong["platformId"] = json!("HN1");
    assert!(project_short(vec![wrong], 42).is_none());
    let mut other = row;
    other["participantIdentities"][1]["player"]["puuid"] = json!(OTHER);
    assert!(project_short(vec![other], 42).is_none());
}

#[test]
fn live_history_reads_one_page_of_fifty_and_deduplicates_after_sorting() {
    let rows = (1..=50u64)
        .rev()
        .map(|id| game(id, 1_768_971_183_240 + id, "ARAM"))
        .collect::<Vec<_>>();
    let live = |rows: Vec<Value>| {
        let reply: LiveMatchHistoryResponse = serde_json::from_value(json!({
            "platformId": "HN10", "games": {"games": rows}
        }))
        .unwrap();
        reply.project_live_self(
            &Puuid::parse(PLAYER).unwrap(),
            &shard_from_platform("HN10").unwrap(),
        )
    };
    assert_eq!(live(rows.clone()).unwrap().len(), 50);
    assert_eq!(project("HN10", 42, rows.clone())["status"], "unavailable");

    let mut repeated = rows;
    repeated[0]["gameId"] = json!(49);
    repeated.rotate_left(13);
    let result = live(repeated.clone()).unwrap();
    assert_eq!(result.len(), 49);
    assert_eq!(result[0].game_id, 49);
    assert_eq!(result[0].started_at, 1_768_971_183_290);
    assert!(result
        .windows(2)
        .all(|rows| rows[0].started_at > rows[1].started_at));

    repeated.push(game(51, 1_768_971_183_291, "KIWI"));
    assert!(live(repeated).is_none());
}

#[test]
fn live_details_attach_to_the_verified_player_in_single_or_multiple_participant_rows() {
    let mut full = game(70, 1_768_971_183_246, "KIWI");
    full["participants"][0]["stats"] = Value::Null;
    full["participants"][0]["spell1Id"] = json!(1);
    full["participants"][1]["spell1Id"] = json!(4);
    full["participants"][1]["spell2Id"] = json!(32);
    full["participants"][1]["stats"]
        .as_object_mut()
        .unwrap()
        .extend([
            ("champLevel".into(), json!(18)),
            ("item2".into(), json!(3100)),
            ("playerAugment3".into(), json!(1022)),
            ("totalDamageDealtToChampions".into(), json!(900)),
            ("totalDamageTaken".into(), json!(0)),
            ("totalMinionsKilled".into(), json!(11)),
        ]);
    let mut single = full.clone();
    single["participants"].as_array_mut().unwrap().remove(0);
    single["participantIdentities"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    let live = |game: &Value| {
        let reply: LiveMatchHistoryResponse = serde_json::from_value(json!({
            "platformId": "HN10", "games": {"games": [game]}
        }))
        .unwrap();
        reply.project_live_self(
            &Puuid::parse(PLAYER).unwrap(),
            &shard_from_platform("HN10").unwrap(),
        )
    };
    for game in [&full, &single] {
        let rows = live(game).unwrap();
        assert_eq!(rows.len(), 1);
        let native = &rows[0];
        assert_eq!(native.participant_id, 4);
        assert_eq!(
            json!(&native.performance),
            json!(crate::lcu::live_performance::project(game, 4))
        );
        let view = json!(native);
        assert_eq!(view["level"], 18);
        assert_eq!(
            view["items"],
            json!([null, null, 3100, null, null, null, null])
        );
        assert_eq!(view["spells"], json!([4, 32]));
        assert_eq!(
            view["augments"],
            json!([null, null, 1022, null, null, null])
        );
        assert_eq!(view["damage"], 900);
        assert_eq!(view["taken"], 0);
        for absent in [
            "cs",
            "gold",
            "gameId",
            "teamId",
            "participantId",
            "performance",
        ] {
            assert!(view.get(absent).is_none(), "{absent}");
        }
    }
    let duplicate = full["participants"][1].clone();
    full["participants"].as_array_mut().unwrap().push(duplicate);
    assert!(live(&full).is_none());
}

#[test]
fn distinguishes_an_empty_page_from_an_unavailable_or_mismatched_reply() {
    let empty_live = |platform: &str| {
        let reply: LiveMatchHistoryResponse = serde_json::from_value(json!({
            "platformId": platform, "games": {"games": []}
        }))
        .unwrap();
        json!(reply.project_live_self(
            &Puuid::parse(PLAYER).unwrap(),
            &shard_from_platform("HN10").unwrap()
        ))
    };
    assert_eq!(empty_live("HN10"), json!([]));
    assert_eq!(empty_live("HN9"), Value::Null);
    let eligible = game(20, 1_768_971_183_246, "ARAM");
    let other_mode = game(19, 1_768_971_183_247, "BRAWL");
    assert_eq!(
        project("HN10", 0, vec![eligible.clone()])["status"],
        "ready"
    );
    assert_eq!(
        project("HN10", 42, vec![]),
        json!({"status": "ready", "matches": []})
    );
    assert_eq!(
        project("HN10", 42, vec![other_mode]),
        json!({"status": "ready", "matches": []})
    );
    assert_eq!(
        project("HN1", 42, vec![eligible.clone()]),
        json!({"status": "unavailable"})
    );
    assert_eq!(
        project("HN10", 43, vec![]),
        json!({"status": "unavailable"})
    );
    let mut wrong_match_platform = eligible.clone();
    wrong_match_platform["platformId"] = json!("HN1");
    assert_eq!(
        project("HN10", 42, vec![wrong_match_platform]),
        json!({"status": "unavailable"})
    );
    let mut wrong_player = eligible.clone();
    wrong_player["participantIdentities"][1]["player"]["puuid"] = json!(OTHER);
    assert_eq!(
        project("HN10", 42, vec![wrong_player]),
        json!({"status": "unavailable"})
    );
    let mut ambiguous = eligible;
    ambiguous["participants"][0]["participantId"] = json!(4);
    assert_eq!(
        project("HN10", 42, vec![ambiguous]),
        json!({"status": "unavailable"})
    );
}

#[test]
fn ranks_and_deduplicates_matches_and_keeps_remakes_and_aborts_distinct() {
    let mut rows = (1..=8)
        .map(|id| game(id, 1_768_971_183_240 + id, "ARAM"))
        .collect::<Vec<_>>();
    rows[6]["participants"][1]["stats"]["gameEndedInEarlySurrender"] = json!(true);
    rows[5]["participants"][1]["stats"]["teamEarlySurrendered"] = json!(true);
    rows[4]["endOfGameResult"] = json!("Abort_AntiCheatExit");
    rows.push(rows[7].clone());
    let recent = project("HN10", 42, rows);
    let matches = recent["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 6);
    assert_eq!(
        matches
            .iter()
            .map(|row| row["gameId"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["8", "7", "6", "5", "4", "3"]
    );
    assert_eq!(matches[1]["outcome"], "remake");
    assert_eq!(matches[2]["outcome"], "loss");
    assert_eq!(matches[3]["outcome"], "abort");
    assert_eq!(
        project("HN10", 42, vec![game(1, 1_768_971_183_246, "ARAM"); 21]),
        json!({"status": "unavailable"})
    );
}
