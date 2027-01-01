//! Enter the bundled player tab while its real same-shard HTTPS request is held open.
use super::{
    bootstrap, check_renderer, mini_client_fixture::MiniClient, set_preference, ClientRuntime,
    DesktopProfile, AUX_WINDOW,
};
use crate::{
    client_discovery::LocalClient, client_runtime::reconcile_companions, lcu::REQUEST_TIMEOUT,
};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetWindowThreadProcessId, SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    WM_NULL,
};

const PLAYER: &str = "11111111-2222-4333-8444-555555555555";
const PEER: &str = "10000000-0000-4000-8000-000000000002";
const PEER_NOTE: &str = "Offline matchup note";
const GAMES: &str =
    "/lol-match-history/v1/products/lol/11111111-2222-4333-8444-555555555555/matches";
const BUDGET: Duration = Duration::from_millis(1500);
const FIRST_GAME: u64 = 8_050_001;
const PAGE_SIZE: u64 = 20;
const NEW_GAME: u64 = FIRST_GAME + PAGE_SIZE;
const KIWI_GAME: u64 = NEW_GAME - 1;
const BITMAP_PROBE_GAME: u64 = KIWI_GAME - 1;
const ASSETS: &str = "/lol-game-data/assets/";
const PROFILE: &str = "v1/profile-icons/29.jpg";
const TEAMMATE_PROFILE: &str = "v1/profile-icons/0.jpg";
const ITEMS: [(u32, &str); 7] = [
    (
        3006,
        "ASSETS/Items/Icons2D/3006_Class_T2_BerserkersGreaves.png",
    ),
    (
        6672,
        "ASSETS/Items/Icons2D/6672_Marksman_T4_BehemothSlayer.png",
    ),
    (3085, "ASSETS/Items/Icons2D/3085_Marksman_T3_Runaans.png"),
    (
        3031,
        "ASSETS/Items/Icons2D/3031_Marksman_T3_InfinityEdge.png",
    ),
    (
        3036,
        "ASSETS/Items/Icons2D/3036_Marksman_T3_DominikRegards.png",
    ),
    (
        3072,
        "ASSETS/Items/Icons2D/3072_Fighter_T3_Bloodthirster.png",
    ),
    (2052, "ASSETS/Items/Icons2D/2052_Poro_Snack.png"),
];
const FLASH: &str = "DATA/Spells/Icons2D/Summoner_flash.png";
const MARK: &str = "DATA/Spells/Icons2D/Summoner_Mark.png";
const PERK: &str = "v1/perk-images/Styles/Precision/PressTheAttack/PressTheAttack.png";
const PERK_STYLE: &str = "v1/perk-images/Styles/7200_Domination.png";
const BITMAP_PROBE: &str = "v1/perk-images/Styles/7202_Sorcery.png";
const AUGMENT: &str = "ASSETS/Maps/Particles/Kiwi/MagicMissile_small.png";
const LATE_CATALOGS: [&str; 3] = ["augments", "items", "spells"];
const INITIAL_CATALOG_ATTEMPTS: usize = 3;
const QUEUE_BLOCKERS: [&str; 4] = [
    "v1/champion-icons/266.png",
    "v1/champion-icons/222.png",
    "v1/champion-icons/67.png",
    "v1/champion-icons/238.png",
];
const QUEUED_IMAGE: &str = "v1/champion-icons/412.png";
const QUEUE_HOLD: Duration = Duration::from_millis(3200);
const CDN_ONLY: &str = "HKSLGT_HISTORY_CDN_ONLY";
const CDN_MISSING_ITEM: u32 = 6672;
const CDN_LOCAL_MISSING: [&str; 6] = [PROFILE, ITEMS[0].1, FLASH, PERK, PERK_STYLE, AUGMENT];
const CDN_IMAGES: [(&str, u16); 8] = [
    (
        "https://game.gtimg.cn/images/lol/act/img/item/3006.png",
        200,
    ),
    (
        "https://game.gtimg.cn/images/lol/act/img/item/6672.png",
        200,
    ),
    (
        "https://game.gtimg.cn/images/lol/act/img/spell/SummonerFlash.png",
        200,
    ),
    (
        "https://game.gtimg.cn/images/lol/act/img/rune/8005.png",
        200,
    ),
    (
        "https://game.gtimg.cn/images/lol/act/img/rune/7200_Domination.png",
        200,
    ),
    (
        "https://game.gtimg.cn/images/lol/act/img/rune/magicmissile_small.png",
        200,
    ),
    (
        "https://game.gtimg.cn/images/lol/act/img/profileicon/29.png",
        404,
    ),
    (
        "https://ddragon.leagueoflegends.com/cdn/16.23.1/img/profileicon/29.png",
        200,
    ),
];

fn expected_art() -> impl Iterator<Item = &'static str> {
    ITEMS.into_iter().map(|(_, path)| path).chain([
        PROFILE,
        TEAMMATE_PROFILE,
        FLASH,
        MARK,
        PERK,
        PERK_STYLE,
        BITMAP_PROBE,
        AUGMENT,
    ])
}

fn asset_path(path: &str) -> String {
    format!("{ASSETS}{path}")
}

// LCU list responses contain the requesting participant. The game endpoint supplies both teams.
fn game(id: u64, full: bool) -> Value {
    let mut participants = Vec::new();
    let mut identities = Vec::new();
    let hour = id - FIRST_GAME;
    let own_kills = if id == NEW_GAME { 13 } else { 12 };
    for slot in 1..=if full { 10 } else { 1 } {
        let champion = [22, 103, 55, 86, 111, 1, 45, 99, 75, 21][slot - 1];
        let player = if slot == 1 {
            PLAYER.to_owned()
        } else {
            format!("10000000-0000-4000-8000-{slot:012}")
        };
        let name = if slot == 1 {
            "History Fixture".to_owned()
        } else {
            format!("Fixture player {slot}")
        };
        identities.push(json!({"participantId":slot,"player":{"puuid":player,"currentPlatformId":"HN1","platformId":"HN1",
            "accountId":41+slot,"summonerId":41+slot,"gameName":name,"summonerName":name,"tagLine":"MOCK",
            "profileIcon":if slot == 2 {0} else {29}}}));
        let mut stats = json!({"participantId":slot,"win":slot<=5,"kills":if slot==1 {own_kills} else {6},
            "deaths":3,"assists":19,"champLevel":18,"goldEarned":18900,"totalDamageDealtToChampions":34567,
            "totalDamageTaken":19500,"totalMinionsKilled":41,"neutralMinionsKilled":0,"magicDamageDealtToChampions":1500,
            "physicalDamageDealtToChampions":32567,"trueDamageDealtToChampions":500,"totalDamageDealt":66000,
            "physicalDamageTaken":1000,"magicalDamageTaken":12000,"trueDamageTaken":500,"totalHeal":0,
            "totalUnitsHealed":0,"visionScore":0,"playerSubteamId":0,"subteamPlacement":0,"perkPrimaryStyle":8000,
            "perkSubStyle":if id == BITMAP_PROBE_GAME && slot == 1 {8200} else {8100}});
        let fields = stats.as_object_mut().unwrap();
        for (index, (item, _)) in ITEMS.into_iter().enumerate() {
            fields.insert(
                format!("item{index}"),
                json!(if id == NEW_GAME && index == 0 {
                    0
                } else {
                    item
                }),
            );
        }
        for (index, perk) in [8005, 8009, 9104, 8014, 8139, 8106].into_iter().enumerate() {
            fields.insert(format!("perk{index}"), json!(perk));
        }
        if id == KIWI_GAME {
            fields.insert("playerAugment1".into(), json!(1133));
        }
        participants.push(
            json!({"participantId":slot,"teamId":if slot<=5 {100} else {200},
            "championId":champion,"spell1Id":4,"spell2Id":32,
            "timeline":{"participantId":slot,"lane":"NONE","role":"NONE"},"stats":stats}),
        );
    }
    json!({"gameId":id,"gameCreation":1_795_138_400_000_u64 + hour*3_600_000,
        "gameCreationDate":format!("2026-11-20T{:02}:33:20.000Z", 1+hour),"gameDuration":1380,
        "gameMode":if id == KIWI_GAME {"KIWI"} else {"ARAM"},"gameType":"MATCHED_GAME",
        "mapId":12,"queueId":if id == KIWI_GAME {2400} else {450},"platformId":"HN1","gameVersion":"16.22.1","seasonId":0,"endOfGameResult":"GameComplete",
        "gameModeMutators":[],"participantIdentities":identities,"participants":participants,
        "teams":[{"teamId":100,"win":"Win","bans":[]},{"teamId":200,"win":"Fail","bans":[]}]})
}

fn timeline() -> Value {
    let frames: Vec<_> = (0..24).map(|minute| {
        let participants: serde_json::Map<_,_> = (1..=10).map(|id| (id.to_string(),json!({
            "participantId":id,"level":1+(minute*2/3),"currentGold":300,"totalGold":500+minute*500,
            "xp":minute*500,"minionsKilled":minute*2,"jungleMinionsKilled":0,"position":{"x":500+id*10,"y":750+id*10}
        }))).collect();
        json!({"timestamp":minute*60000,"participantFrames":participants,
            "events":if minute==10 {json!([{"type":"CHAMPION_KILL","timestamp":600000,"killerId":1,"victimId":6,"assistingParticipantIds":[2]}])} else {json!([])}})
    }).collect();
    json!({"frameInterval":60000,"frames":frames})
}

#[derive(Default)]
struct HistoryRequests {
    hold: bool,
    fail: bool,
    pages: usize,
    failed_pages: usize,
    new_game_reads: usize,
    champion_images: usize,
    history_art: BTreeSet<&'static str>,
    cdn_case: bool,
    local_cdn_failures: BTreeSet<&'static str>,
    bitmap_probe_responses: Vec<u16>,
    artwork_queue: Option<ArtworkQueue>,
    catalog_reads: BTreeMap<&'static str, usize>,
    recover_catalogs: bool,
    ranked: usize,
    own_mastery: usize,
    peer_mastery: usize,
    score_reads: usize,
    peer_pages: usize,
    peer_short_pages: usize,
    fail_peer_history: bool,
    short_peer_history_only: bool,
    profiles: usize,
    details: usize,
    timelines: usize,
    in_flight: usize,
    peak: usize,
    hold_details: bool,
    first_page_held_since: Option<Instant>,
    first_detail_held_since: Option<Instant>,
    timed_out: bool,
}

#[derive(Default)]
struct ArtworkQueue {
    blockers: BTreeSet<&'static str>,
    first_read: Option<Instant>,
    released: bool,
    queued_reads: usize,
    timed_out: bool,
}

#[derive(Default)]
pub(super) struct HistoryFixture {
    active: AtomicBool,
    requests: Mutex<HistoryRequests>,
    release: Condvar,
}

impl HistoryFixture {
    pub(super) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    fn begin(&self) {
        *self.requests.lock().unwrap() = HistoryRequests {
            hold: true,
            hold_details: true,
            ..Default::default()
        };
        self.active.store(true, Ordering::Release);
    }

    fn begin_cdn(&self) {
        *self.requests.lock().unwrap() = HistoryRequests {
            cdn_case: true,
            ..Default::default()
        };
        self.active.store(true, Ordering::Release);
    }

    fn release_page(&self) -> Option<Duration> {
        let held = {
            let mut requests = self.requests.lock().unwrap();
            requests.hold = false;
            requests
                .first_page_held_since
                .take()
                .map(|entered| entered.elapsed())
        };
        self.release.notify_all();
        held
    }

    fn end(&self) {
        self.active.store(false, Ordering::Release);
        let mut state = self.requests.lock().unwrap();
        state.hold_details = false;
        state.recover_catalogs = true;
        drop(state);
        let _ = self.release_page();
    }

    fn release_catalogs(&self) {
        self.requests.lock().unwrap().recover_catalogs = true;
    }

    pub(super) fn hold_queue_artwork(&self, path: &str) -> bool {
        let Some(relative) = path.strip_prefix(ASSETS) else {
            return false;
        };
        let blocker = QUEUE_BLOCKERS.into_iter().find(|&image| image == relative);
        if blocker.is_none() && relative != QUEUED_IMAGE {
            return false;
        }
        let mut requests = self.requests.lock().unwrap();
        let Some(queue) = requests.artwork_queue.as_mut() else {
            return false;
        };
        let Some(blocker) = blocker else {
            queue.queued_reads += 1;
            return true;
        };
        queue.first_read.get_or_insert_with(Instant::now);
        queue.blockers.insert(blocker);
        let (mut requests, elapsed) = self
            .release
            .wait_timeout_while(requests, Duration::from_secs(4), |state| {
                state
                    .artwork_queue
                    .as_ref()
                    .is_some_and(|queue| !queue.released)
            })
            .unwrap();
        if elapsed.timed_out() {
            requests.artwork_queue.as_mut().unwrap().timed_out = true;
        }
        true
    }

    pub(super) fn art(&self, path: &str) -> Option<(u16, &'static str)> {
        if !self.active() {
            return None;
        }
        let relative = path.strip_prefix(ASSETS)?;
        let mut requests = self.requests.lock().unwrap();
        if requests.cdn_case {
            if let Some(asset) = CDN_LOCAL_MISSING
                .into_iter()
                .find(|&asset| asset == relative)
            {
                requests.local_cdn_failures.insert(asset);
                return Some((404, "application/json"));
            }
            let known_portrait = relative
                .strip_prefix("v1/champion-icons/")
                .and_then(|file| file.strip_suffix(".png"))
                .and_then(|id| id.parse::<u32>().ok())
                .is_some_and(|id| [1, 21, 22, 45, 55, 75, 86, 99, 103, 111].contains(&id));
            if (relative.ends_with(".png") || relative.ends_with(".jpg"))
                && !known_portrait
                && !expected_art().any(|asset| asset == relative && asset != ITEMS[1].1)
            {
                return Some((404, "application/json"));
            }
        }
        let asset = expected_art().find(|asset| asset.eq_ignore_ascii_case(relative))?;
        if asset == BITMAP_PROBE && requests.bitmap_probe_responses.is_empty() {
            requests.bitmap_probe_responses.push(503);
            println!("HKSLGT_HISTORY_BITMAP_503: {asset}");
            return Some((503, "application/json"));
        }
        if asset == BITMAP_PROBE {
            requests.bitmap_probe_responses.push(200);
        }
        requests.history_art.insert(asset);
        let mime = if asset.ends_with(".jpg") {
            "image/jpeg"
        } else {
            "image/png"
        };
        Some((200, mime))
    }

    pub(super) fn get(&self, path: &str) -> Option<(u16, Value)> {
        if !self.active() {
            return None;
        }
        let mut requests = self.requests.lock().unwrap();
        let catalog = match path {
            "/lol-game-data/assets/v1/champion-summary.json" => Some("champions"),
            "/lol-game-data/assets/v1/perks.json" => Some("perks"),
            "/lol-game-data/assets/v1/perkstyles.json" => Some("perkstyles"),
            "/lol-game-data/assets/v1/items.json" => Some("items"),
            "/lol-game-data/assets/v1/summoner-spells.json" => Some("spells"),
            "/lol-game-data/assets/v1/cherry-augments.json" => Some("augments"),
            _ => None,
        };
        if let Some(catalog) = catalog {
            let attempts = requests.catalog_reads.entry(catalog).or_default();
            *attempts += 1;
            let attempt = *attempts;
            if !requests.cdn_case
                && LATE_CATALOGS.contains(&catalog)
                && (attempt <= INITIAL_CATALOG_ATTEMPTS || !requests.recover_catalogs)
            {
                println!("HKSLGT_HISTORY_CATALOG_503: {catalog} attempt={attempt}");
                return Some((503, json!({"message":"Fixture catalog still loading"})));
            }
        }
        let details = path
            .strip_prefix("/lol-match-history/v1/games/")
            .map(|id| (id, false))
            .or_else(|| {
                path.strip_prefix("/lol-match-history/v1/game-timelines/")
                    .map(|id| (id, true))
            });
        if let Some((id, is_timeline)) = details {
            let id: u64 = id.parse().ok()?;
            if !(FIRST_GAME..=NEW_GAME).contains(&id) {
                return None;
            }
            if is_timeline {
                requests.timelines += 1;
            } else {
                requests.details += 1;
                if id == NEW_GAME {
                    requests.new_game_reads += 1;
                    println!(
                        "HKSLGT_HISTORY_NEW_GAME: renderer requested fresh game {id} after retry"
                    );
                }
            }
            requests.in_flight += 1;
            requests.peak = requests.peak.max(requests.in_flight);
            if requests.hold_details {
                requests
                    .first_detail_held_since
                    .get_or_insert_with(Instant::now);
            }
            let (mut state, elapsed) = self
                .release
                .wait_timeout_while(requests, Duration::from_secs(7), |r| r.hold_details)
                .unwrap();
            if elapsed.timed_out() {
                state.timed_out = true;
            }
            drop(state);
            thread::sleep(Duration::from_millis(75));
            let data = if is_timeline {
                timeline()
            } else {
                game(id, true)
            };
            self.requests.lock().unwrap().in_flight -= 1;
            return Some((200, data));
        }
        match path.split('?').next()? {
            "/liveclientdata/playerlist" => {
                requests.score_reads += 1;
                let row = |team: &str, alias: &str, kills: u32| json!({
                    "team":team, "rawChampionName":format!("game_character_displayname_{alias}"),
                    "isBot":false, "riotId":if alias == "Katarina" { "SamplePeer#CN1" } else { "" },
                    "level":15,"scores":{"kills":kills,"deaths":4,"assists":18,"creepScore":45},
                    "items":[{"itemID":3031,"slot":2},{"itemID":3006,"slot":0},{"itemID":6672,"slot":1}]
                });
                Some((200, json!([row("CHAOS","Ahri",11),row("ORDER","Katarina",8),row("CHAOS","Ashe",3)])))
            }
            "/lol-summoner/v1/alias/lookup" if path.ends_with("gameName=SamplePeer&tagLine=CN1") => {
                Some((200,json!({"puuid":"10000000-0000-4000-8000-000000000002"})))
            }
            "/lol-summoner/v2/summoners/puuid/10000000-0000-4000-8000-000000000002" => {
                Some((200,json!({"puuid":"10000000-0000-4000-8000-000000000002",
                    "accountId":43,"gameName":"SamplePeer","tagLine":"CN1","profileIconId":29,
                    "summonerLevel":108,"privacy":"PUBLIC"})))
            }
            "/lol-match-history/v1/products/lol/10000000-0000-4000-8000-000000000002/matches" => {
                let short = path.ends_with("?begIndex=0&endIndex=19");
                if !short && !path.ends_with("?begIndex=0&endIndex=49") { return None; }
                requests.peer_pages += 1;
                if short { requests.peer_short_pages += 1; }
                if requests.fail_peer_history || (!short && requests.short_peer_history_only) {
                    return Some((503, json!({"message":"Temporary match service outage"})));
                }
                Some((200,json!({"platformId":"HN1","accountId":43,"games":{"games":[game(KIWI_GAME,true)]}})))
            }
            "/lol-champion-mastery/v1/10000000-0000-4000-8000-000000000002/champion-mastery" => {
                requests.peer_mastery += 1;
                Some((200, json!([
                    {"puuid":PEER,"championId":55,"championLevel":15,"championPoints":125000,
                     "highestGrade":"S+","championSeasonMilestone":3,"tokensEarned":1},
                    {"puuid":PEER,"championId":103,"championLevel":6,"championPoints":19200}
                ])))
            }
            "/lol-ranked/v1/ranked-stats/10000000-0000-4000-8000-000000000002" => {
                Some((200,json!({"queues":[],"queueMap":{"RANKED_SOLO_5x5":{
                    "tier":"EMERALD","division":"III","leaguePoints":32
                }}})))
            }
            asset if asset.starts_with("/lol-game-data/assets/v1/champion-icons/") => {
                if requests.pages > 0 {
                    requests.champion_images += 1;
                }
                None // MiniClient serves the actual image response.
            }
            "/lol-chat/v1/me" => Some((200, json!({"puuid":PLAYER,"platformId":"HN1"}))),
            "/lol-summoner/v1/current-summoner" => {
                requests.profiles += 1;
                Some((
                    200,
                    json!({"puuid":PLAYER,"accountId":42,"summonerId":42,"gameName":"History Fixture","displayName":"History Fixture",
                    "internalName":"History Fixture","tagLine":"MOCK","profileIconId":29,"summonerLevel":45,
                    "xpSinceLastLevel":30,"xpUntilNextLevel":70,"privacy":"PUBLIC"}),
                ))
            }
            "/lol-game-data/assets/v1/items.json" => Some((200, json!(ITEMS.into_iter().filter(|(id, _)| !requests.cdn_case || *id != CDN_MISSING_ITEM).map(|(id,path)| json!({
                "id":id,"name":format!("Fixture item {id}"),"iconPath":asset_path(path),
                "description":"<mainText>Fixture item</mainText>","from":[],"to":[],"price":500,"priceTotal":2800
            })).collect::<Vec<_>>()))),
            "/lol-game-data/assets/v1/summoner-spells.json" => Some((200, json!([
                {"id":4,"name":"Flash","iconPath":asset_path(FLASH),"description":"Blink briefly.","summonerLevel":7,"cooldown":300,"gameModes":["ARAM","KIWI"]},
                {"id":32,"name":"Mark","iconPath":asset_path(MARK).trim_start_matches('/'),"description":"Mark an opponent.","summonerLevel":1,"cooldown":80,"gameModes":["ARAM","KIWI"]}
            ]))),
            "/lol-game-data/assets/v1/perks.json" => Some((200, json!([
                {"id":8005,"name":"Press the Attack","iconPath":asset_path(PERK),"longDesc":"Repeated attacks apply damage.","endOfGameStatDescs":[]}
            ]))),
            "/lol-game-data/assets/v1/perkstyles.json" => Some((200, json!({"schemaVersion":2,"styles":[
                {"id":8100,"name":"Domination","iconPath":asset_path(PERK_STYLE),"tooltip":"Burst damage","assetMap":{}},
                {"id":8200,"name":"Sorcery","iconPath":asset_path(BITMAP_PROBE),"tooltip":"Spell damage","assetMap":{}}
            ]}))),
            "/lol-game-data/assets/v1/cherry-augments.json" => Some((200, json!([
                {"id":1133,"augmentNameId":"ARAM_MagicMissile","nameTRA":"Magic Missile","simpleNameTRA":"",
                    "augmentSmallIconPath":asset_path(AUGMENT),"rarity":"kGold"}
            ]))),
            "/lol-champion-mastery/v1/11111111-2222-4333-8444-555555555555/champion-mastery" => {
                requests.own_mastery += 1;
                Some((200, json!([
                    {"puuid":PLAYER,"championId":103,"championLevel":8,"championPoints":34000},
                    {"puuid":PLAYER,"championId":22,"championLevel":3,"championPoints":5800}
                ])))
            }
            "/lol-ranked/v1/ranked-stats/11111111-2222-4333-8444-555555555555" => {
                requests.ranked += 1;
                Some((200, json!({"queues":[],"queueMap":{}})))
            }
            GAMES if path.ends_with("endIndex=49") => {
                requests.pages += 1;
                if requests.fail {
                    return Some((429, json!({"message":"Temporary rate limit"})));
                }
                let games = (FIRST_GAME..FIRST_GAME + 50).rev()
                    .map(|id| game(id, false)).collect::<Vec<_>>();
                Some((200, json!({"accountId":42,"platformId":"HN1","games":{"games":games}})))
            }
            GAMES => {
                requests.pages += 1;
                if requests.cdn_case {
                    let games = [NEW_GAME, KIWI_GAME].map(|id| game(id, false));
                    return Some((200, json!({"accountId":42,"platformId":"HN1","games":{
                        "gameIndexBegin":0,"gameIndexEnd":1,"gameCount":2,"games":games
                    }})));
                }
                if requests.hold {
                    requests.first_page_held_since.get_or_insert_with(Instant::now);
                }
                let (mut state, elapsed) = self
                    .release
                    .wait_timeout_while(requests, Duration::from_secs(7), |r| r.hold)
                    .unwrap();
                if elapsed.timed_out() {
                    state.timed_out = true;
                }
                if state.fail {
                    state.failed_pages += 1;
                    println!(
                        "HKSLGT_HISTORY_HTTP: page={} returned HTTP 503",
                        state.pages
                    );
                    return Some((503, json!({"message":"Synthetic history unavailable"})));
                }
                let oldest = FIRST_GAME + u64::from(state.failed_pages > 0);
                let newest = oldest + PAGE_SIZE - 1;
                println!("HKSLGT_HISTORY_HTTP: page={} returned HTTP 200, newestGame={newest} oldestGame={oldest}", state.pages);
                drop(state);
                let games: Vec<_> = (oldest..=newest).rev().map(|id| game(id, false)).collect();
                Some((
                    200,
                    json!({"accountId":42,"platformId":"HN1","games":{
                        "gameIndexBegin":0,"gameIndexEnd":19,"gameCount":PAGE_SIZE,"games":games
                    }}),
                ))
            }
            _ => None,
        }
    }
}

fn check_fixture_hold(request: &str, held: Duration) {
    println!("HKSLGT_HISTORY_FIXTURE_HOLD: request={request} held={held:?} from fixture receipt, clientTimeout={REQUEST_TIMEOUT:?}");
    assert!(
        held < REQUEST_TIMEOUT,
        "HKSLGT_HISTORY_FIXTURE_EXCEEDED_CLIENT_TIMEOUT: test held {request} for {held:?} against the {REQUEST_TIMEOUT:?} LCU timeout"
    );
}

fn child_window_count(parent: *mut std::ffi::c_void) -> usize {
    unsafe extern "system" fn count(_: *mut std::ffi::c_void, data: isize) -> i32 {
        // EnumChildWindows invokes this synchronously on the caller's thread.
        unsafe { *(data as *mut usize) += 1 };
        1
    }
    let mut children = 0_usize;
    unsafe { EnumChildWindows(parent, Some(count), (&mut children as *mut usize) as isize) };
    children
}

struct StopWatchdog(Arc<AtomicBool>);

impl Drop for StopWatchdog {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

fn watchdog(
    hwnd: usize,
    stop: Arc<AtomicBool>,
    stage: Arc<Mutex<&'static str>>,
    entered: Instant,
) -> thread::JoinHandle<(usize, Duration)> {
    thread::spawn(move || {
        let hwnd = hwnd as *mut std::ffi::c_void;
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        assert_eq!(
            owner,
            std::process::id(),
            "main HWND must belong to this fixture"
        );
        let mut checks = 0;
        let mut worst = Duration::ZERO;
        let mut max_children = child_window_count(hwnd);
        let mut last_stage = None;
        let mut stage_checks = 0;
        let mut stage_worst = Duration::ZERO;
        while !stop.load(Ordering::Acquire) {
            let start = Instant::now();
            let section = *stage.lock().unwrap();
            let children = child_window_count(hwnd);
            max_children = max_children.max(children);
            if last_stage != Some(section) {
                if let Some(previous) = last_stage {
                    println!("HKSLGT_HISTORY_NATIVE_ACK: stage={previous}, pings={stage_checks}, worst={stage_worst:?}");
                }
                stage_checks = 0;
                stage_worst = Duration::ZERO;
                println!("HKSLGT_HISTORY_CHILD_HWND: stage={section}, elapsed={:?}, children={children}, maxChildren={max_children}", start.duration_since(entered));
                last_stage = Some(section);
            }
            let mut reply = 0;
            let delivered = unsafe {
                SendMessageTimeoutW(
                    hwnd,
                    WM_NULL,
                    0,
                    0,
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    BUDGET.as_millis() as u32,
                    &mut reply,
                )
            };
            if delivered == 0 {
                let at_timeout = child_window_count(hwnd);
                if stop.load(Ordering::Acquire) {
                    let mut current_owner = 0;
                    unsafe { GetWindowThreadProcessId(hwnd, &mut current_owner) };
                    if current_owner != owner {
                        // The coordinator already unwound and its owned HWND has been destroyed.
                        break;
                    }
                }
                panic!("HKSLGT_HISTORY_NATIVE_HUNG: main HWND failed WM_NULL in {BUDGET:?}; sent at {:?} during {section}, timeout during {}, childrenBefore={children}, childrenAtTimeout={at_timeout}, maxChildren={}",
                    start.duration_since(entered), *stage.lock().unwrap(), max_children.max(at_timeout));
            }
            let elapsed = start.elapsed();
            worst = worst.max(elapsed);
            stage_worst = stage_worst.max(elapsed);
            stage_checks += 1;
            checks += 1;
            thread::sleep(Duration::from_millis(50));
        }
        if let Some(previous) = last_stage {
            println!("HKSLGT_HISTORY_NATIVE_ACK: stage={previous}, pings={stage_checks}, worst={stage_worst:?}");
        }
        println!("HKSLGT_HISTORY_CHILD_HWND: final maxChildren={max_children}");
        (checks, worst)
    })
}

// Register the WebView evaluation off the test's async coordinator. If Windows stops
// dispatching, eval_with_callback itself can block before registering its callback.
async fn page_bool(
    window: &WebviewWindow,
    script: impl Into<Cow<'static, str>>,
    label: &'static str,
) -> bool {
    let budget = BUDGET;
    tokio::time::timeout(budget, page_result(window, script))
        .await
        .unwrap_or_else(|_| panic!("HKSLGT_HISTORY_RENDERER_HUNG: {label} exceeded {budget:?}"))
}

async fn page_result<T: serde::de::DeserializeOwned>(
    window: &WebviewWindow,
    script: impl Into<Cow<'static, str>>,
) -> T {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let window = window.clone();
    let script = script.into();
    thread::spawn(move || {
        let tx = Mutex::new(Some(tx));
        let _ = window.eval_with_callback(script.as_ref(), move |raw| {
            if let Some(tx) = tx.lock().unwrap().take() {
                let _ = tx.send(String::from(raw));
            }
        });
    });
    let raw = rx.await.expect("main WebView2 evaluation callback closed");
    serde_json::from_str(&raw).expect("main WebView2 returned the expected JSON type")
}

const ARM_SIDEBAR: &str = r#"function arm(budget, marker, delay = 100) {
    const route = delay ? 'player-tabs' : location.hash;
    const sidebar = document.querySelector('.app-sidebar');
    const control = sidebar?.querySelector('.app-sidebar__expand-line');
    if (!control || !location.hash.includes(route) || window.__hkslgtRoomClick) return false;
    const before = sidebar.classList.contains('collapsed');
    const armed = performance.now();
    const pulse = window.__hkslgtRoomClick = {
        before, armed, due: armed + delay, armedWall: Date.now(),
        fired: null, firedWall: null, changed: null, changedWall: null, after: null, error: null
    };
    const report = () => {
        clearTimeout(deadline);
        observer.disconnect();
        delete window.__hkslgtRoomClick;
        document.title = marker + JSON.stringify({...pulse, sampled: performance.now()});
    };
    const deadline = setTimeout(report, delay + budget);
    const observer = new MutationObserver(() => {
        const collapsed = sidebar.classList.contains('collapsed');
        if (pulse.fired !== null && collapsed !== before) {
            pulse.changed = performance.now();
            pulse.changedWall = Date.now();
            pulse.after = collapsed;
            report();
            // The second mouse event must not have to wait for a round-trip through
            // the new WebView's native startup before it reaches the existing page.
            if (delay === 100) arm(budget, marker, 50);
        }
    });
    observer.observe(sidebar, {attributes: true, attributeFilter: ['class']});
    setTimeout(() => {
        if (!control.isConnected || !location.hash.includes(route) || sidebar.classList.contains('collapsed') !== before) {
            pulse.error = 'the real history sidebar changed before its scheduled input';
            report();
            return;
        }
        pulse.fired = performance.now();
        pulse.firedWall = Date.now();
        control.dispatchEvent(new MouseEvent('mousedown', {bubbles:true, button:0}));
    }, delay);
    return true;
}"#;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RoomClick {
    before: bool,
    armed: f64,
    due: f64,
    armed_wall: f64,
    fired: Option<f64>,
    fired_wall: Option<f64>,
    changed: Option<f64>,
    changed_wall: Option<f64>,
    sampled: f64,
    after: Option<bool>,
    error: Option<String>,
}

fn wall_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

async fn measured_room_click(
    report: &mut tokio::sync::mpsc::UnboundedReceiver<String>,
    before: bool,
    open_wall: u64,
    cold: bool,
    follow_up: bool,
) -> u64 {
    let read_started = Instant::now();
    let report = tokio::time::timeout(Duration::from_secs(8), report.recv())
        .await
        .expect("HKSLGT_HISTORY_ROOM_INPUT_COLLECTION: fixture main WebView2 did not publish a browser measurement within 8s")
        .expect("fixture main WebView2 closed before publishing the room input measurement");
    let pulse: RoomClick =
        serde_json::from_str(&report).expect("fixture main WebView2 returned the room input JSON");
    if let Some(error) = &pulse.error {
        panic!("HKSLGT_HISTORY_ROOM_INPUT: {error}");
    }
    let changed = pulse.changed.unwrap_or_else(|| {
        panic!("HKSLGT_HISTORY_ROOM_INPUT_HUNG: browser reported the timer or Vue change still pending after {:.2}ms (fired={:?})",
            pulse.sampled - pulse.due, pulse.fired);
    });
    let fired = pulse
        .fired
        .expect("browser timer dispatched the real input");
    // WebView2 serializes the integer returned by Date.now() as a JSON double.
    let fired_wall = pulse.fired_wall.unwrap() as u64;
    assert_eq!(
        pulse.before, before,
        "sidebar changed while arming the timer"
    );
    assert_eq!(
        pulse.after,
        Some(!before),
        "Vue must toggle the original sidebar class"
    );
    let armed = pulse.armed_wall as u64;
    assert!(
        (if follow_up {
            armed >= open_wall
        } else {
            armed <= open_wall
        }) && open_wall <= fired_wall,
        "test timer outside the real open: armed={} open={open_wall} fired={fired_wall}",
        pulse.armed_wall
    );
    assert!(
        pulse.due >= pulse.armed && changed >= fired,
        "invalid browser monotonic clock samples"
    );
    let late = (fired - pulse.due).max(0.0);
    let feedback = changed - fired;
    let elapsed = late + feedback;
    println!("HKSLGT_HISTORY_ROOM_INPUT: newWindow={cold} plannedMs={:.2} firedMs={fired:.2} changedMs={changed:.2} lateMs={late:.2} vueFeedbackMs={feedback:.2} actualMs={elapsed:.2} firedAfterOpenMs={} collectionWait={:?} resultAgeAtCollectionMs={}",
        pulse.due, fired_wall - open_wall, read_started.elapsed(), wall_millis().saturating_sub(pulse.changed_wall.unwrap() as u64));
    assert!(elapsed <= BUDGET.as_secs_f64() * 1000.0,
        "HKSLGT_HISTORY_ROOM_INPUT_HUNG: the scheduled sidebar input and Vue class change took {elapsed:.2}ms");
    fired_wall
}

// PlayerTabHeader drives NButton.loading from all eight profile requests. Naive UI 2.44.1
// ignores clicks whilst loading but sets the DOM disabled property only for its disabled prop.
const CLICK_READY_REFRESH: &str = r#"(() => {
    const buttons = document.querySelectorAll('.mb-6.h-28 > .ml-8 > button.n-button:last-child');
    const refresh = Array.from(buttons).find(button => button.getClientRects().length > 0);
    if (!refresh || refresh.disabled || refresh.classList.contains('n-button--loading')) return false;
    refresh.click();
    return true;
})()"#;
const LOADING: &str =
    "location.hash.includes('player-tabs') && document.querySelector('.n-spin') != null";
const CARDS: &str = r#"document.querySelectorAll('[class*="contain-intrinsic-size:116px"]').length === 20 && [...document.querySelectorAll('[class*="contain-intrinsic-size:116px"]')].some(card => /12\s*\/\s*3\s*\/\s*19/.test(card.innerText))"#;
const RECOVERED: &str = r#"(() => { const cards = document.querySelectorAll('[class*="contain-intrinsic-size:116px"]'); return cards.length === 20 && /13\s*\/\s*3\s*\/\s*19/.test(cards[0].innerText); })()"#;

const DECODED_ART: &str = r#"(() => {
    const images = [...document.querySelectorAll('.mb-6.h-28 img, [class*="contain-intrinsic-size:116px"] img, img[class~="size-4.5"]')];
    return images.flatMap(img => {
        if (!img.complete || img.naturalWidth < 2 || img.naturalHeight < 2 || !img.getClientRects().length) return [];
        const url = new URL(img.currentSrc);
        const prefix = '/lol-game-data/assets/';
        return url.host === 'league-art.localhost' && url.pathname.startsWith(prefix)
            ? [decodeURIComponent(url.pathname.slice(prefix.length)).toLowerCase()] : [];
    });
})()"#;

const CATALOGS_PENDING: &str = r#"(() => {
    const cards = [...document.querySelectorAll('[class*="contain-intrinsic-size:116px"]')];
    const icons = cards.flatMap(card => [...card.querySelectorAll('img')]);
    return cards.length === 20 &&
        icons.some(img => img.naturalWidth > 1 && img.currentSrc.endsWith('/PressTheAttack.png')) &&
        icons.some(img => img.naturalWidth > 1 && img.currentSrc.includes('/v1/champion-icons/')) &&
        !icons.some(img => /\/Icons2D\/|MagicMissile_small\.png/i.test(img.currentSrc));
})()"#;

const ORIGINAL_MATCH_WITH_ART: &str = r#"(() => {
    const card = document.querySelector('[class*="contain-intrinsic-size:116px"]');
    return /12\s*\/\s*3\s*\/\s*19/.test(card?.innerText ?? '') &&
        [...card.querySelectorAll('img')].some(img =>
            img.currentSrc.endsWith('/MagicMissile_small.png') && img.naturalWidth > 1);
})()"#;

const TEAMMATE_AND_EMPTY_SLOT: &str = r#"(() => {
    const teammate = [...document.querySelectorAll('img[class~="size-4.5"]')].find(img =>
        img.currentSrc.endsWith('/v1/profile-icons/0.jpg') && img.naturalWidth > 1 &&
        img.closest('.flex.items-center')?.innerText.includes('Fixture player 2'));
    const newest = document.querySelector('[class*="contain-intrinsic-size:116px"]');
    return !!teammate && /13\s*\/\s*3\s*\/\s*19/.test(newest?.innerText ?? '') &&
        newest.querySelectorAll('img.item, img.trinket').length === 6 &&
        newest.querySelectorAll('.item.empty').length === 1;
})()"#;

const HISTORY_LAYOUT: &str = r#"(() => {
    const header = document.querySelector('.mb-6.h-28');
    return [
        window.innerWidth,
        document.querySelector('.app-frame__right-content')?.clientWidth ?? 0,
        header?.parentElement?.classList.contains('w-266') ?? false
    ];
})()"#;

const WIDE_HISTORY_VIEWPORT: f64 = 1440.0;

async fn show_recent_teammates(main: &WebviewWindow) {
    let (initial_viewport, initial_content, initially_wide): (f64, f64, bool) =
        page_result(main, HISTORY_LAYOUT).await;
    if !initially_wide {
        // The wide layout needs 1064 CSS pixels after the expanded sidebar and
        // glass margins have been subtracted from the WebView viewport.
        let zoom = (initial_viewport / WIDE_HISTORY_VIEWPORT).clamp(0.25, 1.0);
        main.set_zoom(zoom)
            .expect("widen the real history viewport on a small desktop");
    }
    check_renderer(
        main,
        r#"document.querySelector('.app-frame__right-content').clientWidth >= 1064 &&
            !!document.querySelector('.w-266 .w-75')"#,
        &format!("stock wide history layout (before zoom: viewport {initial_viewport}, content {initial_content})"),
        || {},
    )
    .await;
    let (viewport, content, wide): (f64, f64, bool) = page_result(main, HISTORY_LAYOUT).await;
    println!(
        "HKSLGT_HISTORY_RECENT_LAYOUT: viewport {initial_viewport} -> {viewport}, content {initial_content} -> {content}, wide {initially_wide} -> {wide}"
    );
    check_renderer(
        main,
        r#"[...document.querySelectorAll('.w-266 .w-75 .flex.items-center')].some(
            row => row.innerText.includes('Fixture player 2'))"#,
        "the fixture's recent teammate row in the wide history layout",
        || {},
    )
    .await;
}

async fn check_history_art(main: &WebviewWindow, history: &HistoryFixture) {
    let started = Instant::now();
    loop {
        let decoded: BTreeSet<String> =
            tokio::time::timeout(BUDGET, page_result(main, DECODED_ART))
                .await
                .expect("read genuinely decoded history images from WebView2");
        let fetched = history.requests.lock().unwrap().history_art.clone();
        let missing: Vec<_> = expected_art()
            .filter(|asset| {
                !decoded.contains(&asset.to_ascii_lowercase()) || !fetched.contains(asset)
            })
            .collect();
        if missing.is_empty() {
            println!("HKSLGT_HISTORY_ART_PASS: {} profile, item, spell, rune and KIWI augment icons fetched over TLS and decoded in real WebView2", fetched.len());
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "HKSLGT_HISTORY_ART_MISSING: {missing:?}; TLS assets={fetched:?}; decoded={decoded:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn bitmap_retry_before_refresh(
    main: &WebviewWindow,
    history: &HistoryFixture,
) -> (Vec<u16>, bool) {
    let decoded = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let decoded: BTreeSet<String> = page_result(main, DECODED_ART).await;
            if decoded.contains(&BITMAP_PROBE.to_ascii_lowercase()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .is_ok();
    let responses = history
        .requests
        .lock()
        .unwrap()
        .bitmap_probe_responses
        .clone();
    println!("HKSLGT_HISTORY_BITMAP_BEFORE_REFRESH: {BITMAP_PROBE} responses={responses:?}; decoded={decoded}");
    (responses, decoded)
}

async fn check_artwork_queue(main: &WebviewWindow, history: &HistoryFixture) {
    history.requests.lock().unwrap().artwork_queue = Some(ArtworkQueue::default());
    let paths = QUEUE_BLOCKERS.map(|path| format!("http://league-art.localhost{ASSETS}{path}"));
    let original_document: f64 = page_result(main, "performance.timeOrigin").await;
    // Exercise the real WebView URI handler using fresh image URLs. Existing match
    // cards may already have decoded and cached their own artwork.
    main.eval(format!(
        "window.__hkslgtQueue = {{ blockers: {}.map(src => {{ const img = new Image(); img.src = src; return img }}) }}",
        json!(paths)
    ))
    .expect("request the four real image subresources");
    let first_read = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            {
                let state = history.requests.lock().unwrap();
                let queue = state.artwork_queue.as_ref().unwrap();
                if queue.blockers.len() == QUEUE_BLOCKERS.len() {
                    break queue.first_read.unwrap();
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("four distinct HTTPS image requests occupy the four native permits");
    let queued_url = format!("http://league-art.localhost{ASSETS}{QUEUED_IMAGE}");
    main.eval(format!(
        "window.__hkslgtQueue.last = new Image(); window.__hkslgtQueue.last.src = {}",
        json!(queued_url)
    ))
    .expect("queue the fifth image in the same WebView");
    assert!(
        page_bool(
            main,
            "Boolean(window.__hkslgtQueue?.last?.src)",
            "observe the queued image in the same browser document"
        )
        .await
    );
    let queued_at = Instant::now();
    tokio::time::sleep(QUEUE_HOLD).await;
    let (released_at, reads_before_release) = {
        let mut state = history.requests.lock().unwrap();
        let queue = state.artwork_queue.as_mut().unwrap();
        queue.released = true;
        (Instant::now(), queue.queued_reads)
    };
    history.release.notify_all();
    let held_while_waiting = released_at.duration_since(queued_at);
    let oldest_request = released_at.duration_since(first_read);
    assert!(
        held_while_waiting >= QUEUE_HOLD && oldest_request < Duration::from_millis(3900),
        "four valid requests held {held_while_waiting:?} after the fifth was issued, oldest request {oldest_request:?} (LCU deadline 4s)"
    );
    assert_eq!(
        reads_before_release, 0,
        "the fifth request must wait for a permit"
    );
    let (blocker_widths, queued_width, source): (Vec<u32>, u32, String) =
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let result: (bool, Vec<u32>, u32, String) = page_result(
                    main,
                    r#"(() => {
                        const {blockers, last} = window.__hkslgtQueue;
                        return [last.complete && blockers.every(i => i.complete),
                            blockers.map(i => i.naturalWidth), last.naturalWidth, last.currentSrc];
                    })()"#,
                )
                .await;
                if result.0 {
                    break (result.1, result.2, result.3);
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("all five WebView artwork requests settled after releasing the first four");
    let queue = history
        .requests
        .lock()
        .unwrap()
        .artwork_queue
        .take()
        .unwrap();
    println!(
        "HKSLGT_HISTORY_ART_QUEUE: occupied={} held={held_while_waiting:?} oldest={oldest_request:?} fifthTlsReads={} blockerWidths={blocker_widths:?} fifthWidth={queued_width}",
        queue.blockers.len(), queue.queued_reads
    );
    assert!(
        !queue.timed_out
            && blocker_widths.len() == 4
            && blocker_widths.iter().all(|&width| width > 1)
    );
    assert_eq!(
        page_result::<f64>(main, "performance.timeOrigin").await,
        original_document
    );
    assert!(
        queue.queued_reads == 1 && queued_width > 1 && source == queued_url,
        "the same fifth URI needs one authenticated HTTPS request and decoded pixels after waiting"
    );
}

async fn click_ready_refresh(main: &WebviewWindow, label: &'static str) {
    let started = Instant::now();
    loop {
        if page_bool(main, CLICK_READY_REFRESH, label).await {
            println!(
                "HKSLGT_HISTORY_REFRESH_CLICK: {label} available after {:?}",
                started.elapsed()
            );
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "{label}: the stock refresh stayed unavailable"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

struct Sidebar {
    click: String,
    reports: tokio::sync::mpsc::UnboundedReceiver<String>,
}

impl Sidebar {
    async fn click(&mut self, main: &WebviewWindow, label: &str) -> (bool, Duration) {
        // The 1.5 s input budget includes dispatch to the WebView, the event and Vue.
        // Waiting for a second ExecuteScript reply is not part of a user's click.
        let start = wall_millis();
        let report = tokio::time::timeout(Duration::from_secs(8), async {
            main.eval(self.click.as_str())
                .expect("schedule sidebar input");
            self.reports.recv().await.expect("sidebar WebView closed")
        })
        .await
        .unwrap_or_else(|_| panic!("HKSLGT_HISTORY_INPUT_COLLECTION: {label} missing after 8s"));
        let pulse: RoomClick = serde_json::from_str(&report).expect("sidebar measurement");
        assert_eq!(pulse.error, None, "{label}");
        assert_eq!(
            pulse.after,
            Some(!pulse.before),
            "{label}: sidebar must toggle"
        );
        let changed = pulse.changed_wall.expect("Vue did not respond") as u64;
        let elapsed = Duration::from_millis(changed.checked_sub(start).expect("stale click"));
        println!(
            "HKSLGT_HISTORY_SIDEBAR: {label}, response={elapsed:?}, receiptLagMs={}",
            wall_millis().saturating_sub(changed)
        );
        assert!(
            elapsed <= BUDGET,
            "HKSLGT_HISTORY_RENDERER_HUNG: {label} took {elapsed:?}"
        );
        (!pulse.before, elapsed)
    }

    async fn round_trip(&mut self, main: &WebviewWindow, label: &str) -> bool {
        let (first, _) = self.click(main, label).await;
        let (restored, _) = self.click(main, label).await;
        assert_ne!(first, restored, "{label}: both clicks must take effect");
        restored
    }
}

#[derive(Default)]
struct CdnResponses {
    by_url: BTreeMap<&'static str, u16>,
    had_credentials_or_referrer: bool,
    error: Option<String>,
}

async fn intercept_cdn_images(main: &WebviewWindow) -> Arc<Mutex<CdnResponses>> {
    use base64::Engine;
    use webview2_com::{
        CoTaskMemPWSTR,
        Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_22, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        },
        WebResourceRequestedEventHandler,
    };
    use windows::{
        core::{w, Error, Interface, PCWSTR, PWSTR},
        Win32::{Foundation::E_OUTOFMEMORY, UI::Shell::SHCreateMemStream},
    };

    let decoded_png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAIAAAASFvFNAAAAFUlEQVR4nGO4pMEvt8BNK+8EA5wFAEKIBtsqErd8AAAAAElFTkSuQmCC")
        .expect("valid, generated 3x2 artwork fixture");
    let responses = Arc::new(Mutex::new(CdnResponses::default()));
    let capture = Arc::clone(&responses);
    let registration = Arc::new(Mutex::new("dispatch to the WebView2 UI thread"));
    let step = Arc::clone(&registration);
    let (send, receive) = tokio::sync::oneshot::channel();
    main.with_webview(move |webview| {
        // WebView2 requires that the filters and handler be installed on its own UI thread.
        let result = (|| -> windows::core::Result<()> {
            *step.lock().unwrap() = "get CoreWebView2";
            let controller = webview.controller();
            let environment = webview.environment();
            let core = unsafe { controller.CoreWebView2()? };
            let modern_filters = core.cast::<ICoreWebView2_22>().ok();
            for (url, _) in CDN_IMAGES {
                *step.lock().unwrap() = url;
                let wide: Vec<_> = url.encode_utf16().chain([0]).collect();
                unsafe {
                    if let Some(modern) = &modern_filters {
                        modern.AddWebResourceRequestedFilterWithRequestSourceKinds(
                            PCWSTR(wide.as_ptr()),
                            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
                            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                        )?;
                    } else {
                        core.AddWebResourceRequestedFilter(
                            PCWSTR(wide.as_ptr()),
                            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
                        )?;
                    }
                }
            }
            *step.lock().unwrap() = "register WebResourceRequested handler";
            let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                // These generated COM interfaces are used only here on the WebView2 callback thread.
                let result = (|| unsafe {
                    let request = args.Request()?;
                    let mut uri = PWSTR::null();
                    request.Uri(&mut uri)?;
                    let uri = CoTaskMemPWSTR::from(uri).to_string();
                    let Some((url, status)) = CDN_IMAGES.into_iter().find(|&(url, _)| uri == url)
                    else {
                        return Ok(());
                    };
                    let mut method = PWSTR::null();
                    request.Method(&mut method)?;
                    if CoTaskMemPWSTR::from(method).to_string() != "GET" {
                        return Ok(());
                    }
                    let headers = request.Headers()?;
                    let mut authorization = Default::default();
                    let mut referer = Default::default();
                    headers.Contains(w!("Authorization"), &mut authorization)?;
                    headers.Contains(w!("Referer"), &mut referer)?;
                    let png = (status == 200).then_some(decoded_png.as_slice());
                    let body = SHCreateMemStream(png).ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
                    let reason = if status == 200 {
                        w!("OK")
                    } else {
                        w!("Not Found")
                    };
                    let response = environment.CreateWebResourceResponse(
                        &body,
                        i32::from(status),
                        reason,
                        w!("Content-Type: image/png\r\nCache-Control: no-store"),
                    )?;
                    args.SetResponse(&response)?;
                    let mut responses = capture.lock().unwrap();
                    responses.by_url.insert(url, status);
                    responses.had_credentials_or_referrer |=
                        authorization.as_bool() || referer.as_bool();
                    Ok(())
                })();
                if let Err(error) = &result {
                    capture.lock().unwrap().error = Some(format!("{error}"));
                }
                result
            }));
            let mut token = 0;
            unsafe { core.add_WebResourceRequested(&handler, &mut token)? };
            Ok(())
        })();
        let _ = send.send(result.map_err(|error| format!("{}: {error}", *step.lock().unwrap())));
    })
    .expect("schedule the offline response filter on the real WebView2");
    match tokio::time::timeout(Duration::from_secs(8), receive).await {
        Ok(Ok(Ok(()))) => println!("HKSLGT_HISTORY_CDN_FILTER_READY"),
        Ok(Ok(Err(error))) => panic!("WebView2 CDN filter setup rejected: {error}"),
        Ok(Err(error)) => panic!(
            "WebView2 CDN filter callback dropped at {}: {error}",
            *registration.lock().unwrap()
        ),
        Err(_) => panic!(
            "WebView2 CDN filter setup did not finish at {}",
            *registration.lock().unwrap()
        ),
    }
    responses
}

async fn check_persistent_artwork(app: &AppHandle) {
    let profile = app.state::<DesktopProfile>();
    bootstrap::backend_pref("self-update-main", "autoCheckUpdates")
        .unwrap()
        .write(&profile.database.lock().unwrap(), &json!(false))
        .unwrap();
    let runtime = app.state::<ClientRuntime>();
    runtime.select(app, None).unwrap();
    let server = app.state::<MiniClient>();
    server.scene.lock().unwrap().phase = "None";
    server.history.begin_cdn();
    let client = Arc::new(LocalClient::fixture_at(server.port).expect("isolated HN1 HTTPS peer"));
    let main = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("main-window.html".into()))
        .data_directory(profile.directory.join("PersistentArtWebView2"))
        .inner_size(1000.0, 760.0)
        .decorations(false)
        .on_navigation(super::super::bundled_navigation)
        .build()
        .expect("open the genuine bundled main window");
    // Wry queues creation for this worker thread; a builder handle alone does
    // not prove that the UI thread has registered and navigated its WebView2.
    check_renderer(
        &main,
        "!!document.querySelector('.menu-item[data-key=player-tabs]')",
        "bundled main page mounted before installing WebView2 image filters",
        || {},
    )
    .await;
    // Set the normal wide layout before navigation, so the actual cards never
    // need to remount in the change between local artwork and public fallback.
    let viewport: f64 = page_result(&main, "window.innerWidth").await;
    main.set_zoom((viewport / WIDE_HISTORY_VIEWPORT).clamp(0.25, 1.0))
        .expect("widen this isolated history viewport");
    check_renderer(
        &main,
        "document.querySelector('.app-frame__right-content')?.clientWidth >= 1064 && !!document.querySelector('.menu-item[data-key=player-tabs]')",
        "genuine main navigation and wide history viewport",
        || {},
    )
    .await;
    let intercepted = intercept_cdn_images(&main).await;
    let document_origin: f64 = page_result(&main, "performance.timeOrigin").await;
    main.eval(
        r#"(() => {
        const observeCards = new MutationObserver(() => {
            const cards = [...document.querySelectorAll('[class*="contain-intrinsic-size:116px"]')];
            // The compact and wide layouts mount separate MatchHistoryList
            // instances. Capture the intended viewport before testing identity.
            if (cards.length === 2 && cards.every(card => card.closest('.w-266'))) {
                window.__hkslgtCdnCards = cards;
                observeCards.disconnect();
            }
        });
        observeCards.observe(document.querySelector('#app'), {subtree: true, childList: true});
    })()"#,
    )
    .unwrap();
    runtime.sample_fixture(app, &client).await;
    assert!(page_bool(&main, "(() => { document.querySelector('.menu-item[data-key=player-tabs]').click(); return true })()", "open real ARAM and KIWI cards").await);
    check_renderer(
        &main,
        "location.hash.includes('player-tabs') && window.__hkslgtCdnCards?.length === 2",
        "the two original ARAM and KIWI card elements",
        || {},
    )
    .await;

    let started = Instant::now();
    loop {
        if let Some(error) = &intercepted.lock().unwrap().error {
            panic!("WebView2 CDN image response failed: {error}");
        }
        let decoded: BTreeSet<String> = tokio::time::timeout(BUDGET, page_result(
            &main,
            r#"Array.from(document.querySelectorAll('.mb-6.h-28 img, [class*="contain-intrinsic-size:116px"] img'))
                .filter(img => img.naturalWidth === 3 && img.naturalHeight === 2 && img.getClientRects().length)
                .map(img => img.currentSrc)"#,
        )).await.expect("read the actual fallback image dimensions");
        let missing: Vec<_> = CDN_IMAGES
            .into_iter()
            .filter(|&(url, status)| status == 200 && !decoded.contains(url))
            .map(|(url, _)| url)
            .collect();
        if missing.is_empty() {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(8),
            "HKSLGT_HISTORY_CDN_MISSING: {missing:?}; intercepted={:?}; persistent local 404={:?}; decoded={decoded:?}",
            intercepted.lock().unwrap().by_url, server.history.requests.lock().unwrap().local_cdn_failures);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    check_renderer(
        &main,
        TEAMMATE_AND_EMPTY_SLOT,
        "decoded local teammate avatar and correctly empty zero equipment slot",
        || {},
    )
    .await;
    let checks: Value = page_result(&main, r#"(() => {
        const header = document.querySelector('.mb-6.h-28');
        const cards = [...document.querySelectorAll('[class*="contain-intrinsic-size:116px"]')];
        return {
            profile: header?.querySelector('img[src$="/profileicon/29.png"]')?.naturalWidth,
            same: cards.map((card, i) => card === window.__hkslgtCdnCards[i]),
            localChampions: cards.map(card => [...card.querySelectorAll('img')].filter(img =>
                img.currentSrc.includes('league-art.localhost/lol-game-data/assets/v1/champion-icons/') && img.naturalWidth > 1).length),
            goldAugment: cards[1]?.querySelector('img.augment.gold[src$="/rune/magicmissile_small.png"]')?.naturalWidth,
            kda: cards.map(card => /13\s*\/\s*3\s*\/\s*19/.test(card.innerText))
        };
    })()"#).await;
    println!("HKSLGT_HISTORY_CDN_CARDS: {checks}");
    check_renderer(&main, r#"(() => {
        const header = document.querySelector('.mb-6.h-28');
        const cards = [...document.querySelectorAll('[class*="contain-intrinsic-size:116px"]')];
        return header.innerText.includes('History Fixture') &&
            header.querySelector('img[src^="https://ddragon.leagueoflegends.com/"][src$="/profileicon/29.png"]')?.naturalWidth === 3 &&
            cards.length === 2 && cards.every((card, i) => card === window.__hkslgtCdnCards[i]) &&
            cards.some(card => [...card.querySelectorAll('img')].some(img => img.currentSrc.includes('http://league-art.localhost/lol-game-data/assets/v1/champion-icons/') && img.naturalWidth > 1)) &&
            cards[1].querySelector('img.augment.gold[src$="/rune/magicmissile_small.png"]')?.naturalWidth === 3 &&
            /13\s*\/\s*3\s*\/\s*19/.test(cards[0].innerText);
    })()"#, "the same player and two unchanged cards, with local champion and rendered KIWI fallback", || {}).await;
    assert_eq!(
        page_result::<f64>(&main, "performance.timeOrigin").await,
        document_origin
    );
    let (_, game_data) = runtime
        .fields("league-client-main", "gameData")
        .unwrap()
        .unwrap();
    assert!(game_data["items"]
        .get(CDN_MISSING_ITEM.to_string())
        .is_none());
    // Exercise the actual scoreboard with the same local 404s and missing
    // catalog entry. A populated title or a placeholder is not a decoded icon.
    {
        let mut scene = server.scene.lock().unwrap();
        scene.phase = "InProgress";
        scene.live_game_data = Some(live_board_fixture());
    }
    runtime.sample_fixture(app, &client).await;
    main.eval("document.querySelector('.menu-item[data-key=ongoing-game]').click()").unwrap();
    check_renderer(&main, "!!document.querySelector('.live-lineup .read-board')",
        "open the live roster after viewing history", || {}).await;
    main.eval("document.querySelector('.live-lineup .read-board').click()").unwrap();
    check_renderer(&main, r#"(() => {
        const root = document.querySelector('.live-lineup')
        const spells = root.querySelectorAll('.mine .spells img')
        const rows = [...root.querySelectorAll('.equipment')]
        const loaded = (img, prefix, file) => img?.naturalWidth > 1 &&
          img.currentSrc.startsWith(prefix) && img.currentSrc.endsWith(file)
        const remote = 'https://game.gtimg.cn/images/lol/act/img/'
        const local = 'http://league-art.localhost/lol-game-data/assets/'
        return spells.length === 2 && loaded(spells[0], remote, '/spell/SummonerFlash.png') &&
          loaded(spells[1], local, '/Summoner_Mark.png') && rows.length === 3 && rows.every(row => {
            const icons = row.querySelectorAll('img')
            return icons.length === 3 && loaded(icons[0], remote, '/item/3006.png') &&
              loaded(icons[1], remote, '/item/6672.png') && loaded(icons[2], local, '/3031_Marksman_T3_InfinityEdge.png')
          })
    })()"#, "scoreboard decodes spells and ordered items from local paths and ID fallbacks", || {}).await;
    assert_eq!(server.history.requests.lock().unwrap().score_reads, 1);
    println!("HKSLGT_BOARD_ART_OK: two spells and nine ordered items decoded across both teams");
    assert!(Arc::ptr_eq(&runtime.selected_client().unwrap(), &client));
    assert_eq!(
        server.history.requests.lock().unwrap().local_cdn_failures,
        BTreeSet::from(CDN_LOCAL_MISSING)
    );
    let hits = intercepted.lock().unwrap();
    assert_eq!(hits.by_url, BTreeMap::from(CDN_IMAGES));
    assert!(
        !hits.had_credentials_or_referrer,
        "public artwork requests carry no native credentials or referrer"
    );
    println!("HKSLGT_HISTORY_CDN_PASS: six permanent local 404s and one missing item catalog ID recovered from exact offline-intercepted CDN URLs; local controls and the original cards stayed intact");
    drop(hits);
    server.history.end();
    main.destroy()
        .expect("close the isolated CDN regression window");
}

fn live_board_fixture() -> Value {
    json!({
        "gameId": 82, "queue":{"id":2400,"gameMode":"KIWI"},
        "teamOne":[{"championId":55}],
        "teamTwo":[{"championId":22,"teamParticipantId":42},{"puuid":PLAYER,"teamParticipantId":42}],
        "playerChampionSelections":[{"puuid":PLAYER,"championId":103,"spell1Id":4,"spell2Id":32}]
    })
}

// A hidden controller can still answer eval calls. Check WebView2 itself on each transition.
async fn check_surface(main: &WebviewWindow, visible: bool, playing: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL,
    };
    use windows::core::{Interface, BOOL};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let mut last = None;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let host = main.clone();
            main.with_webview(move |view| unsafe {
                let controller = view.controller();
                let mut shown = BOOL::default();
                controller.IsVisible(&mut shown).unwrap();
                let foreground = GetForegroundWindow() == host.hwnd().unwrap().0;
                let expected = if !visible || (playing && !foreground) { LOW } else { NORMAL };
                let core = controller.CoreWebView2().unwrap();
                let level_ok = core.cast::<ICoreWebView2_19>().map_or(true, |modern| {
                    let mut level = NORMAL;
                    modern.MemoryUsageTargetLevel(&mut level).unwrap();
                    level == expected
                });
                let _ = tx.send((shown.as_bool(), level_ok, foreground));
            }).unwrap();
            let (shown, level_ok, foreground) = rx.await.unwrap();
            let active = super::super::main_visible(main.app_handle());
            let host_visible = main.is_visible().unwrap() && !main.is_minimized().unwrap();
            last = Some((host_visible, shown, active, level_ok, foreground));
            if shown == visible && level_ok && active == visible && host_visible == visible {
                return;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }).await.unwrap_or_else(|_| panic!(
        "expected visible={visible} playing={playing}, got (host, renderer, active, memory_ok, foreground)={last:?}"
    ));
}

pub(super) async fn check(app: &AppHandle) {
    if std::env::var_os(CDN_ONLY).is_some() {
        check_persistent_artwork(app).await;
        return;
    }
    let profile = app.state::<DesktopProfile>();
    let (aux_enabled, auto_update) = {
        let db = profile.database.lock().unwrap();
        let update = bootstrap::backend_pref("self-update-main", "autoCheckUpdates").unwrap();
        let auto_update = update.read(&db).unwrap();
        update.write(&db, &json!(false)).unwrap();
        let enabled = bootstrap::backend_pref(AUX_WINDOW, "enabled")
            .unwrap()
            .read(&db)
            .unwrap()
            .as_bool()
            .unwrap();
        (enabled, auto_update)
    };
    set_preference(app, AUX_WINDOW, "enabled", false);
    let runtime = app.state::<ClientRuntime>();
    // The bundled suite reuses its PID after the Mini scene. Begin this scene with a fresh catalog.
    runtime
        .select(app, None)
        .expect("disconnect the preceding test scene");
    let server = app.state::<MiniClient>();
    let previous_phase = {
        let mut scene = server.scene.lock().unwrap();
        std::mem::replace(&mut scene.phase, "None")
    };
    server.history.begin();
    let client =
        Arc::new(LocalClient::fixture_at(server.port).expect("owned HN1 fixture listener"));
    let marker = format!("HKSLGT_HISTORY_ROOM_CLICK_{}:", wall_millis());
    let arm_room_click = format!("({ARM_SIDEBAR})({}, {marker:?})", BUDGET.as_millis());
    let click = format!("({ARM_SIDEBAR})({}, {marker:?}, 0)", BUDGET.as_millis());
    let (sender, reports) = tokio::sync::mpsc::unbounded_channel();
    let mut sidebar = Sidebar { click, reports };
    // Publish once per click from the fixture renderer. ExecuteScript polling can wait seconds to
    // collect a result that the sidebar and Vue produced promptly during cold room creation.
    let main = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("main-window.html".into()))
        .data_directory(
            profile
                .webview_directory()
                .expect("shared fixture WebView2 directory"),
        )
        .inner_size(1000.0, 760.0)
        .decorations(false)
        .on_navigation(super::super::bundled_navigation)
        .on_document_title_changed(move |window, title| {
            if window.label() != "main" {
                return;
            }
            if let Some(report) = title.strip_prefix(&marker) {
                let _ = sender.send(report.to_owned());
            }
        })
        .build()
        .expect("create bundled main window for history acceptance");
    check_renderer(
        &main,
        "document.querySelector('.menu-item[data-key=toolkit]') != null",
        "bundled main navigation",
        || {},
    )
    .await;
    assert!(page_bool(&main, "(() => { document.querySelector('.menu-item[data-key=toolkit]').click(); return true })()", "open toolkit before history").await);
    check_renderer(
        &main,
        "location.hash.includes('toolkit')",
        "actual toolkit route before history",
        || {},
    )
    .await;
    runtime.sample_fixture(app, &client).await;
    reconcile_companions(app);
    super::assert_hidden(
        app,
        "aux",
        "aux must be hidden before opening player history",
    );
    assert_eq!(
        server.history.requests.lock().unwrap().pages,
        0,
        "history must start on actual navigation"
    );
    sidebar.round_trip(&main, "toolkit before navigation").await;
    let started = Instant::now();
    let stop = StopWatchdog(Arc::new(AtomicBool::new(false)));
    let stage = Arc::new(Mutex::new("history navigation; aux disabled"));
    println!(
        "HKSLGT_HISTORY_CHILD_HWND: before navigation children={}",
        child_window_count(main.hwnd().unwrap().0)
    );
    let ping = watchdog(
        main.hwnd().unwrap().0 as usize,
        Arc::clone(&stop.0),
        Arc::clone(&stage),
        started,
    );
    println!(
        "HKSLGT_HISTORY_ENTER: responsive main in toolkit, clicking the bundled player-tabs menu"
    );
    assert!(page_bool(&main, "(() => { document.querySelector('.menu-item[data-key=player-tabs]').click(); return true })()", "enter player-tabs").await);
    tokio::time::timeout(Duration::from_secs(6), async {
        while server.history.requests.lock().unwrap().pages == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("no HN1 history request arrived after clicking the player tab");
    *stage.lock().unwrap() = "history read outstanding; aux disabled";
    println!(
        "HKSLGT_HISTORY_PENDING: native HN1 page read entered at {:?}; aux disabled",
        started.elapsed()
    );
    assert!(
        page_bool(&main, LOADING, "loading with aux still disabled").await,
        "real history route must still be loading"
    );
    sidebar
        .round_trip(&main, "held first HN1 page with aux disabled")
        .await;
    let first_page_hold = server
        .history
        .release_page()
        .expect("the fixture held the first page");
    check_fixture_hold("first HN1 page", first_page_hold);
    tokio::time::timeout(Duration::from_secs(6), async {
        while server.history.requests.lock().unwrap().details == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the production renderer did not request any HN1 game data");
    *stage.lock().unwrap() = "first full page game details and image requests; aux disabled";
    println!("HKSLGT_HISTORY_DETAILS_PENDING: at {:?}, game details for the 20-row page are pending with aux disabled", started.elapsed());
    let before_open = sidebar
        .round_trip(&main, "full game data pending with aux disabled")
        .await;
    let cold = app.get_webview_window("aux").is_none();
    println!(
        "HKSLGT_HISTORY_AUX_REQUESTED: at {:?} after the standalone page heartbeat; newWindow={cold}, shared WebView2 directory",
        started.elapsed(),
    );
    *stage.lock().unwrap() = "room sampling while history read outstanding";
    set_preference(app, AUX_WINDOW, "enabled", true);
    server.scene.lock().unwrap().phase = "Lobby";
    let (opening, open_started) = tokio::sync::oneshot::channel();
    let popup = tauri::async_runtime::spawn({
        let app = app.clone();
        let main = main.clone();
        let client = Arc::clone(&client);
        let stage = Arc::clone(&stage);
        async move {
            app.state::<ClientRuntime>()
                .sample_fixture(&app, &client)
                .await;
            assert!(
                page_bool(
                    &main,
                    arm_room_click,
                    "arm stock history sidebar before room open"
                )
                .await,
                "could not arm the one-shot input in the real main window"
            );
            *stage.lock().unwrap() = "room window opening while history read outstanding";
            println!(
                "HKSLGT_HISTORY_AUX_OPEN: at {:?}, real Lobby sample ready; requesting HWND",
                started.elapsed()
            );
            let _ = opening.send(wall_millis());
            reconcile_companions(&app);
            let open_returned = wall_millis();
            println!(
                "HKSLGT_HISTORY_AUX_OPEN_RETURN: native room open returned at {:?}",
                started.elapsed()
            );
            open_returned
        }
    });
    let open_wall = tokio::time::timeout(Duration::from_secs(3), open_started)
        .await
        .expect("the concurrent Lobby sample did not arm and request the real mini window")
        .unwrap();
    // Turn the pending HTTPS requests loose during the room open, independently of its
    // first input acknowledgement and within the real League transport's 4-second timeout.
    let history = Arc::clone(&server.history);
    let release = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let held = {
            let mut requests = history.requests.lock().unwrap();
            requests.hold_details = false;
            requests
                .first_detail_held_since
                .take()
                .expect("the fixture held game details")
                .elapsed()
        };
        history.release.notify_all();
        check_fixture_hold("first HN1 game detail or timeline", held);
    });
    let fired_wall =
        measured_room_click(&mut sidebar.reports, before_open, open_wall, cold, false).await;
    // Measure the native automation bridge independently, without making the
    // second input depend on it. Both actual class changes retain the 1.5 s limit.
    let sent = wall_millis();
    let evaluation = async {
        let received: f64 =
            tokio::time::timeout(Duration::from_secs(8), page_result(&main, "Date.now()"))
                .await
                .expect("room-open script probe did not return");
        println!(
            "HKSLGT_HISTORY_EVAL: dispatchMs={} returnMs={}",
            (received as u64).saturating_sub(sent),
            wall_millis().saturating_sub(received as u64)
        );
    };
    let following = measured_room_click(&mut sidebar.reports, !before_open, open_wall, cold, true);
    let (second, _) = futures_util::future::join(following, evaluation).await;
    assert!(second >= fired_wall, "out-of-order sidebar results");
    println!(
        "HKSLGT_HISTORY_AUX_INPUT: newWindow={cold}, secondAfterFirstMs={}",
        second - fired_wall
    );
    release.await.unwrap();
    *stage.lock().unwrap() = "first full page rendering alongside room";
    check_renderer(
        &main,
        CARDS,
        "20 match cards with the fixture player's KDA on first entry",
        || {},
    )
    .await;
    println!(
        "HKSLGT_HISTORY_FIRST_PAGE: 20 match cards rendered at {:?}",
        started.elapsed()
    );
    tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let exhausted = {
                let state = server.history.requests.lock().unwrap();
                LATE_CATALOGS.iter().all(|key| {
                    state.catalog_reads.get(key).copied().unwrap_or(0) >= INITIAL_CATALOG_ATTEMPTS
                })
            };
            if exhausted {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("three real HTTPS attempts reached each unavailable catalog");
    check_renderer(
        &main,
        CATALOGS_PENDING,
        "visible champion and rune art while item, spell and augment catalogs remain unavailable",
        || {},
    )
    .await;
    let original_document: (f64, String) =
        page_result(&main, "[performance.timeOrigin, location.hash]").await;
    println!("HKSLGT_HISTORY_CATALOG_PENDING: all startup attempts exhausted; champion and rune art decoded, item, spell and augment art absent");
    tokio::time::timeout(Duration::from_secs(12), async {
        while server.history.requests.lock().unwrap().timelines < PAGE_SIZE as usize {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("full HN1 timelines not requested by the bundled history page");
    let returned_wall = tokio::time::timeout(Duration::from_secs(12), popup)
        .await
        .expect("aux opening remained pending")
        .unwrap();
    let aux = super::visible_window(app, "aux").expect("real concurrently opened mini window");
    check_renderer(
        &aux,
        "document.querySelector('.aux-activity[data-phase=Lobby]') != null",
        "visible aux lounge while main is on history",
        || {},
    )
    .await;
    if cold {
        // WebView construction returns before the new document finishes loading. Read the
        // WebView's own recorded load time instead of timing a later automation callback.
        let loaded_wall: f64 = tokio::time::timeout(BUDGET, page_result(&aux,
            "performance.timeOrigin + performance.getEntriesByType('navigation')[0].loadEventEnd"))
            .await.expect("could not read the already-mounted cold room's navigation timing");
        println!("HKSLGT_HISTORY_COLD_OVERLAP: nativeReturnAfterOpenMs={} newDocumentLoadedAfterOpenMs={:.1} inputAfterOpenMs={}",
            returned_wall - open_wall, loaded_wall - open_wall as f64, fired_wall - open_wall);
    }
    sidebar
        .round_trip(&main, "full history rendered alongside visible room")
        .await;

    // The second ordinary match has a unique rune style, so another card cannot
    // hide a lost image request. Observe recovery before zoom or any UI refresh.
    let bitmap = bitmap_retry_before_refresh(&main, &server.history).await;
    *stage.lock().unwrap() = "artwork queued behind four native reads";
    check_artwork_queue(&main, &server.history).await;
    *stage.lock().unwrap() = "catalog recovery after stock refresh";
    server.history.release_catalogs();
    click_ready_refresh(&main, "refresh the same page after its catalogs recover").await;
    tokio::time::timeout(Duration::from_secs(6), async {
        while server.history.requests.lock().unwrap().pages < 2 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the stock refresh re-requested the same HN1 page");
    show_recent_teammates(&main).await;
    check_history_art(&main, &server.history).await;
    check_renderer(
        &main,
        ORIGINAL_MATCH_WITH_ART,
        "the original KIWI match now has its decoded augment",
        || {},
    )
    .await;
    assert_eq!(
        page_result::<(f64, String)>(&main, "[performance.timeOrigin, location.hash]").await,
        original_document
    );
    assert!(Arc::ptr_eq(
        &runtime.selected_client().expect("same connected fixture"),
        &client
    ));
    let (_, owner) = runtime
        .fields("league-client-main", "summoner")
        .unwrap()
        .unwrap();
    assert_eq!(owner["me"]["puuid"], PLAYER);
    assert_eq!(
        bitmap,
        (vec![503, 200], true),
        "the first bitmap error must recover on the same URI before refresh, through the native bridge"
    );
    {
        let state = server.history.requests.lock().unwrap();
        assert_eq!(
            state.catalog_reads,
            BTreeMap::from([
                ("augments", 4),
                ("champions", 1),
                ("items", 4),
                ("perks", 1),
                ("perkstyles", 1),
                ("spells", 4)
            ])
        );
    }
    println!("HKSLGT_HISTORY_CATALOG_RECOVERED: the same match and connection recovered three exhausted catalogs after refresh; healthy catalogs stayed at one read");

    *stage.lock().unwrap() = "failed refresh and retry";
    server.history.requests.lock().unwrap().fail = true;
    click_ready_refresh(&main, "refresh from player header").await;
    tokio::time::timeout(Duration::from_secs(6), async {
        while server.history.requests.lock().unwrap().failed_pages == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the stock refresh did not receive the required HTTP 503");
    check_renderer(
        &main,
        "/Failed to Load Match History|加载战绩失败/i.test(document.body.innerText)",
        "explicit history error after the simulated HTTP 503",
        || {},
    )
    .await;
    let failed_page = server.history.requests.lock().unwrap().pages;
    server.history.requests.lock().unwrap().fail = false;
    click_ready_refresh(&main, "retry from player header").await;
    tokio::time::timeout(Duration::from_secs(6), async {
        while server.history.requests.lock().unwrap().pages <= failed_page {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("retry did not reach the HN1 history service");
    tokio::time::timeout(Duration::from_secs(8), async {
        while server.history.requests.lock().unwrap().new_game_reads == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the real renderer did not fetch the new HN1 game ID after recovery");
    check_renderer(
        &main,
        RECOVERED,
        "the new 13/3/19 game visible at the top of the recovered 20-match page",
        || {},
    )
    .await;
    sidebar
        .round_trip(&main, "history after HTTP 503 retry")
        .await;
    check_renderer(
        &main,
        TEAMMATE_AND_EMPTY_SLOT,
        "decoded recently played teammate avatar and one intentionally empty item slot",
        || {},
    )
    .await;
    drop(stop);
    let (pings, worst) = ping
        .join()
        .expect("independent Windows main-thread heartbeat");
    let (pages, failed, ranked, profiles, details, timelines, images, peak, timeout) = {
        let state = server.history.requests.lock().unwrap();
        (
            state.pages,
            state.failed_pages,
            state.ranked,
            state.profiles,
            state.details,
            state.timelines,
            state.champion_images,
            state.peak,
            state.timed_out,
        )
    };
    assert!(pings >= 3 && pages >= 3 && failed > 0 && details >= PAGE_SIZE as usize && ranked > 0 && profiles > 0 && !timeout,
        "missing live request/heartbeat coverage: pings={pings}, pages={pages}, ranked={ranked}, profiles={profiles}, gateTimedOut={timeout}");
    println!("HKSLGT_HISTORY_RESPONSIVE: nativePings={pings} worstNative={worst:?} profileReads={profiles} rankReads={ranked} historyReads={pages} detailReads={details} timelineReads={timelines} championImages={images} peakGameReads={peak}; stock sidebar handled input during loading, room opened, HTTP 503 was visible and retry rendered a new game among 20 matches");
    if std::env::var_os("HKSLGT_NOTICE_TEST_DIR").is_some() {
        // The opt-in fixture has one current notice in each signed file and an isolated profile.
        assert!(page_bool(
            &main,
            "(() => { const bell = document.querySelector('.notice-bell'); if (!bell?.querySelector('.dot')) return false; bell.click(); return true })()",
            "open the unread notice",
        ).await);
        check_renderer(
            &main,
            "document.querySelector('.notice-list article button') != null",
            "signed announcement",
            || {},
        )
        .await;
        assert!(page_bool(
            &main,
            "(() => { document.querySelector('.notice-list article button').click(); return true })()",
            "read the announcement",
        ).await);
        check_renderer(
            &main,
            r#"(() => {
              const body = document.querySelector('.notice-list article p')
              const channel = document.querySelector('.notice-heading .channel')?.textContent.trim() === 'Beta' ? 'beta' : 'stable'
              return body?.textContent.includes(channel) && body.textContent.includes('<b>') &&
                !body.querySelector('b') && !document.querySelector('.notice-bell .dot')
            })()"#,
            "matching channel, plain text and cleared badge",
            || {},
        )
        .await;
        main.eval("document.querySelector('.n-modal-mask').click()").unwrap();
        check_renderer(&main, "!document.querySelector('.notice-list') && !document.querySelector('.n-modal-mask')",
            "dismiss the notice before testing the next page", || {}).await;
        println!("HKSLGT_NOTICE_OK: signed fixture rendered and marked read");
    }
    // The home list gets one participant per row. Only the selected game
    // endpoint supplies both teams. Exercise the actual shared card here.
    main.eval("document.querySelector('.menu-item[data-key=league-overview]').click()").unwrap();
    check_renderer(&main, r#"(() => {
        const rows = document.querySelectorAll('.recent-row')
        return rows.length === 4 && Array.from(rows).every(row =>
          row.querySelector('.recent-avatar img')?.naturalWidth > 0)
    })()"#, "decoded recent champion icons on home", || {}).await;
    let before_home_details = server.history.requests.lock().unwrap().details;
    main.eval("document.querySelector('.recent-row').click()").unwrap();
    check_renderer(&main, r#"(() => {
        const card = document.querySelector('.hk-match-preview .hk-match-card')
        return !!card?.querySelector('.hk-match-details') &&
          card.textContent.includes('Fixture player 10') && card.textContent.includes('Fixture player 2')
    })()"#, "home opens the same complete match card with ten players", || {}).await;
    assert_eq!(server.history.requests.lock().unwrap().details, before_home_details + 1);
    main.eval("document.querySelector('.n-modal-mask').click()").unwrap();
    check_renderer(&main, "!document.querySelector('.hk-match-preview') && !document.querySelector('.n-modal-mask')",
        "dismiss the shared match card", || {}).await;
    println!("HKSLGT_HOME_MATCH_OK: four decoded portraits, one detail read and both teams");
    // Exercise the HTTPS sampler, renderer state bridge and role filter on the same page.
    let live_reads = || {
        let req = server.history.requests.lock().unwrap();
        (req.score_reads, req.ranked, req.pages)
    };
    let mastery_reads = || {
        let req = server.history.requests.lock().unwrap();
        (req.own_mastery, req.peer_mastery)
    };
    let (_, before_rank, before_pages) = live_reads();
    let (before_own_mastery, before_peer_mastery) = mastery_reads();
    let both_mastery_read = (before_own_mastery + 1, before_peer_mastery + 1);
    server.scene.lock().unwrap().phase = "InProgress";
    runtime.sample_fixture(app, &client).await;
    assert!(page_bool(&main, r#"(() => {
        document.querySelector('.menu-item[data-key=ongoing-game]').click()
        return true
    })()"#, "open the live team page").await);
    check_renderer(&main, "!!document.querySelector('.hk-game-status')",
        "waiting for the initial game session", || {}).await;
    server.scene.lock().unwrap().live_game_data = Some(live_board_fixture());
    runtime.sample_fixture(app, &client).await;
    check_renderer(&main, r#"(() => {
        const members = document.querySelectorAll('.live-lineup .member')
        return members.length === 3 && members[1].querySelector('b') &&
          members[1].textContent.includes('Ahri') && members[2].textContent.includes('Katarina')
    })()"#, "late lineup with own team first", || {}).await;
    assert_eq!(live_reads(), (0, before_rank, before_pages), "loading the roster must not fetch player info");
    assert_eq!(mastery_reads(), (before_own_mastery, before_peer_mastery),
        "loading the roster must not request champion mastery");
    assert!(page_bool(&main, r#"(() => {
        const root = document.querySelector('.live-lineup')
        if (root.querySelectorAll('.squad .grid').length !== 2 ||
            root.querySelectorAll('.mine .spells span').length !== 2) return false
        root.querySelector('.read-board').click()
        root.querySelector('.read-board').click()
        return true
    })()"#, "request one scoreboard snapshot from the Akari cards").await);
    check_renderer(&main, r#"(() => {
        const root = document.querySelector('.live-lineup')
        return root.querySelectorAll('.score').length === 3 &&
          root.querySelector('.mine .score dd')?.textContent === '11' &&
          root.querySelector('.mine .equipment span')?.title === 'Fixture item 3006' &&
          root.querySelectorAll('.mine .spells img').length === 2 &&
          root.querySelectorAll('.equipment img').length === 9 &&
          [...root.querySelectorAll('.mine .spells img, .equipment img')].every(img =>
            img.naturalWidth > 1 && img.currentSrc.startsWith('http://league-art.localhost/'))
    })()"#, "join shuffled scores to the right side and render item order", || {}).await;
    assert_eq!(live_reads(), (1, before_rank, before_pages));
    assert_eq!(mastery_reads(), (before_own_mastery, before_peer_mastery),
        "opening the scoreboard must not request champion mastery");
    main.eval("document.querySelector('.live-lineup .recent-tab').click()").unwrap();
    check_renderer(&main, "!document.querySelector('.live-lineup .score')",
        "switch from the scoreboard back to player history", || {}).await;
    main.eval("document.querySelector('.live-lineup .mine .card-read').click()").unwrap();
    check_renderer(&main, r#"(() => {
        const card = document.querySelector('.live-lineup .mine')
        const list = card.querySelector('[data-history-size="50"]')
        const tags = card.querySelector('.native-tags')
        return list && tags?.textContent.includes('50') && card.querySelector('.mastery-open') &&
          document.querySelector('.live-lineup .team-tags [data-party="A"]') &&
          list.querySelector('[data-recent="0"]') && list.querySelectorAll('[data-recent]').length < 50
    })()"#, "one request for 50 games, original party and streak tags, windowed list", || {}).await;
    main.eval(r#"(() => {
        const row = document.querySelector('.live-lineup .mine [data-recent]')
        for (let p = row.parentElement; p && !p.classList.contains('member'); p = p.parentElement) {
          if (p.scrollHeight > p.clientHeight && ['auto','scroll'].includes(getComputedStyle(p).overflowY)) {
            p.scrollTop = p.scrollHeight
            break
          }
        }
    })()"#).unwrap();
    check_renderer(&main, r#"!!document.querySelector('.live-lineup .mine [data-recent="49"]')"#,
        "scroll within one card to the oldest match", || {}).await;
    assert_eq!(live_reads(), (1, before_rank + 1, before_pages + 1));
    assert_eq!(mastery_reads(), (before_own_mastery + 1, before_peer_mastery),
        "one self card load must fetch only the current player's mastery once");
    main.eval("document.querySelector('.live-lineup .enemy .card-read').click()").unwrap();
    check_renderer(&main, r#"(() => {
        const peer = document.querySelector('.live-lineup .enemy .member')
        return peer.textContent.includes('SamplePeer') && !peer.textContent.includes('CN1') &&
          peer.querySelectorAll('[data-recent]').length === 1 &&
          peer.querySelector('.native-subtitle').textContent.includes('32') &&
          !!peer.querySelector('.native-stats') && !!peer.querySelector('.met-tag') &&
          !!peer.querySelector('.mastery-open') && !!peer.querySelector('.note-button')
    })()"#, "verified public opponent with one game, rank, mastery and note controls", || {}).await;
    assert_eq!(server.history.requests.lock().unwrap().peer_pages, 1);
    assert_eq!(mastery_reads(), both_mastery_read,
        "one verified peer card load must fetch the peer's mastery once");

    let details_before = server.history.requests.lock().unwrap().details;
    // Identifying the opponent uses the second live player-list read.
    let reads_before_note = live_reads();
    assert_eq!(reads_before_note, (2, before_rank + 1, before_pages + 1));
    main.eval("document.querySelector('.live-lineup .enemy .note-button').click()").unwrap();
    let note_input = ".note-input:is(input, textarea), .note-input :is(input, textarea)";
    check_renderer(
        &main,
        &format!("!!document.querySelector({note_input:?})"),
        "the verified peer note editor",
        || {},
    ).await;
    assert!(page_bool(&main, format!(r#"(() => {{
        const input = document.querySelector({note_input:?})
        if (!input) return false
        input.value = {PEER_NOTE:?}
        input.dispatchEvent(new Event('input', {{ bubbles: true }}))
        return true
    }})()"#), "edit the verified peer note").await);
    check_renderer(&main, r#"(() => {
        const save = document.querySelector('.note-save')
        return !!save && !save.disabled
    })()"#, "the peer note is ready to save", || {}).await;
    main.eval("document.querySelector('.note-save').click()").unwrap();
    check_renderer(&main, "!!document.querySelector('.live-lineup .enemy .tagged')",
        "the opponent's note is marked as saved", || {}).await;
    let saved_note = profile.database.lock().unwrap()
        .player_note(PLAYER, PEER, "TENCENT", "HN1").unwrap();
    assert_eq!(saved_note.as_deref(), Some(PEER_NOTE),
        "read the exact note from the isolated profile database for this account and shard");
    assert_eq!(live_reads(), reads_before_note, "saving must not refetch live data");
    assert_eq!(mastery_reads(), both_mastery_read);
    {
        let reads = server.history.requests.lock().unwrap();
        assert_eq!(reads.peer_pages, 1, "saving a note must not refetch peer history");
        assert_eq!(reads.details, details_before, "saving a note must not fetch a match detail");
    }
    println!("HKSLGT_LIVE_MASTERY_NOTE_OK: one mastery read per card and a persisted peer note without extra history");

    main.eval("document.querySelector('.live-lineup .enemy [data-recent]').click()").unwrap();
    check_renderer(&main, "document.querySelector('.recap')?.textContent.includes('6 / 3 / 19')",
        "history preview uses the selected participant", || {}).await;
    assert_eq!(server.history.requests.lock().unwrap().details, details_before);
    main.eval("document.querySelector('.show-detail').click()").unwrap();
    check_renderer(&main, r#"(() => {
        const teams = document.querySelector('.detail-teams')
        return teams?.querySelectorAll('tbody tr').length === 10 &&
          teams.querySelectorAll('.focus').length === 1 &&
          teams.querySelector('.focus').textContent.includes('6 / 3 / 19') &&
          !teams.textContent.includes('Fixture player') &&
          document.querySelector('.recap')?.textContent.includes('Akari')
    })()"#, "on-demand anonymous teams and Rust score for one verified game", || {}).await;
    main.eval("document.querySelector('.report-tools button').click()").unwrap();
    check_renderer(&main, r#"(() => {
        const peer = document.querySelector('.live-lineup .enemy .member')
        return peer?.querySelector('.card-report') && peer.querySelector('.met-tag') &&
          !peer.textContent.includes('Akari') &&
          document.querySelector('.player-report .native-tags')?.textContent.includes('Akari') &&
          document.querySelectorAll('.report-list button').length === 1
    })()"#, "keep encounter tags on the card and the score in the personal report", || {}).await;
    println!("HKSLGT_SCORE_DETAIL_OK: scored opponent has stats and encounter controls without inline score");
    main.eval("document.querySelector('.report-list button').click()").unwrap();
    check_renderer(&main, "!!document.querySelector('.detail-teams')", "reuse a cached match", || {}).await;
    assert_eq!(server.history.requests.lock().unwrap().details, details_before + 1);
    main.eval("document.querySelector('.n-modal-mask').click()").unwrap();
    check_renderer(&main, "!document.querySelector('.recap')", "dismiss history preview", || {}).await;
    main.eval("document.querySelector('.live-lineup .read-board').click()").unwrap();
    check_renderer(&main, "!!document.querySelector('.live-lineup .score')", "reuse local board", || {}).await;
    main.eval("document.querySelector('.live-lineup .recent-tab').click()").unwrap();
    check_renderer(&main, r#"!!document.querySelector('.live-lineup .mine [data-history-size="50"]') &&
        !!document.querySelector('.live-lineup .enemy .met-tag')"#,
        "switch tabs without repeating profile or history reads", || {}).await;
    main.eval("document.querySelector('.live-lineup .roles-toggle').click()").unwrap();
    check_renderer(&main, "!!document.querySelector('.live-lineup [data-role=assassin]')",
        "open role comparison", || {}).await;
    assert!(page_bool(&main, r#"(() => {
        document.querySelector('.live-lineup [data-role=assassin]').click()
        return true
    })()"#, "filter champions by class").await);
    check_renderer(&main, "document.querySelectorAll('.live-lineup .member.matched').length === 2",
        "match both primary and secondary roles", || {}).await;
    check_surface(&main, true, true).await;
    main.minimize().unwrap();
    check_surface(&main, false, true).await;
    main.unminimize().unwrap();
    check_surface(&main, true, true).await;
    super::super::close_main(&main, "minimize-to-tray").unwrap();
    check_surface(&main, false, true).await;
    runtime.sample_fixture(app, &client).await;
    super::super::show_main(app).unwrap();
    check_surface(&main, true, true).await;
    check_renderer(&main, r#"(() => {
        const button = document.querySelector('.live-lineup [data-role=assassin]')
        if (document.hidden || button?.getAttribute('aria-pressed') !== 'true') return false
        button.scrollIntoView({ block: 'nearest' })
        const r = button.getBoundingClientRect()
        return button.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))
    })()"#, "visible, hit-testable role filter after tray restore", || {}).await;
    assert!(page_bool(&main, r#"(() => {
        document.querySelector('.live-lineup [data-role=assassin]').click()
        return true
    })()"#, "clear the role filter after restore").await);
    check_renderer(&main, "!!document.querySelector('.live-lineup') && !document.querySelector('.live-lineup .matched')",
        "role click works after restore", || {}).await;
    assert_eq!(live_reads(), (2, before_rank + 1, before_pages + 1));
    assert_eq!(mastery_reads(), both_mastery_read,
        "switching tabs and restoring from the tray must not repeat mastery reads");
    assert_eq!(server.history.requests.lock().unwrap().peer_pages, 1);
    println!("HKSLGT_LIVE_CARDS_OK: own and verified peer history, score, details, cache and tray");
    server.history.requests.lock().unwrap().fail = true;
    main.eval("document.querySelector('.live-lineup .mine .card-read').click()").unwrap();
    check_renderer(&main, r#"!!document.querySelector('.live-lineup .mine [data-history-size="50"]') &&
        document.querySelector('.live-lineup .mine').textContent.includes('Refresh failed')"#,
        "a rate-limited refresh retains the acknowledged history", || {}).await;
    {
        let mut r = server.history.requests.lock().unwrap();
        assert_eq!(r.pages, before_pages + 2, "do not retry a rate limit");
        r.fail = false;
        r.fail_peer_history = true;
    }
    server.scene.lock().unwrap().live_game_data.as_mut().unwrap()["gameId"] = json!(83);
    runtime.sample_fixture(app, &client).await;
    check_renderer(&main, r#"!document.querySelector('.live-lineup .enemy .mastery-open') &&
        !!document.querySelector('.live-lineup .enemy .team-read')"#,
        "the next match starts with fresh cards", || {}).await;
    main.eval("document.querySelector('.live-lineup .enemy .team-read').click()").unwrap();
    check_renderer(&main, r#"(() => {
        const team = document.querySelector('.live-lineup .enemy')
        return team.querySelector('.mastery-open') && team.querySelector('.tagged') &&
          team.textContent.includes('History service busy') && !team.querySelector('[data-recent]') &&
          !team.querySelector('.ready') && !!team.querySelector('.team-read:not(:disabled)')
    })()"#, "keep mastery and a team retry when the history service is unavailable", || {}).await;
    {
        let mut r = server.history.requests.lock().unwrap();
        assert_eq!((r.peer_pages, r.peer_short_pages), (3, 1));
        r.fail_peer_history = false;
        r.short_peer_history_only = true;
    }
    main.eval("document.querySelector('.live-lineup .enemy .team-read').click()").unwrap();
    check_renderer(&main, r#"(() => {
        const team = document.querySelector('.live-lineup .enemy')
        return team.querySelector('[data-recent]') && team.querySelector('.tagged') &&
          team.querySelector('.history-short') && !team.querySelector('.team-read')
    })()"#, "recover the verified peer from a short page after retry", || {}).await;
    {
        let r = server.history.requests.lock().unwrap();
        assert_eq!((r.peer_pages, r.peer_short_pages), (5, 2));
        assert_eq!(r.peer_mastery, before_peer_mastery + 3);
        assert_eq!(r.pages, before_pages + 2, "peer retry must not read self history");
    }
    println!("HKSLGT_LIVE_HISTORY_RECOVERY_OK: failed history with mastery, team retry and shorter page");
    server.scene.lock().unwrap().phase = "None";
    runtime.sample_fixture(app, &client).await;
    check_surface(&main, true, false).await;
    check_renderer(&main, "!!document.querySelector('.hk-game-status') && !document.querySelector('.live-lineup')",
        "clear previous teams even if the client retains the roster", || {}).await;
    server.scene.lock().unwrap().live_game_data = None;
    println!("HKSLGT_LINEUP_OK: late session, local side, role comparison and exit");
    reconcile_companions(app);
    set_preference(app, AUX_WINDOW, "enabled", aux_enabled);
    server.scene.lock().unwrap().phase = previous_phase;
    server.history.end();
    main.destroy()
        .expect("destroy only the owned history main window");
    bootstrap::backend_pref("self-update-main", "autoCheckUpdates")
        .unwrap()
        .write(&profile.database.lock().unwrap(), &auto_update)
        .unwrap();
}
