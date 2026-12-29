//! Two League drafts on the same verified HTTPS connection and native Mini window.
use super::{
    assert_color_portrait, check_renderer, click,
    mini_client_fixture::PLAYER,
    partial_kiwi_selection_smoke::{DraftFixture, STOCK_IDLE_MINI},
    reconcile_companions, set_preference, wait_for_close, wait_for_popup, AppHandle, ClientRuntime,
    Manager, MiniClient, WebviewWindow, AUX_WINDOW, OPGG_WINDOW, RESG_NAMESPACE,
};
use crate::client_discovery::LocalClient;
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const FIRST_GAME: u64 = 8521;
const SECOND_GAME: u64 = 8522;
const UNRELATED_GAME: u64 = 8523;
const REPLACEMENT_GAME: u64 = 8524;
const LATER_GAMES: [u64; 2] = [8525, 8526];
const KIWI_QUEUE: u32 = 2400;
const BENCH_SWAP: &str = "/lol-champ-select/v1/session/bench/swap/";
const FIRST_CARD_PICK: &str = "/lol-champ-select/v1/session/actions/17";
const SECOND_CARD_PICK: &str = "/lol-champ-select/v1/session/actions/18";
const REPLACEMENT_CARD_PICK: &str = "/lol-champ-select/v1/session/actions/19";

pub(super) fn requested() -> bool {
    std::env::var_os("HKSLGT_CONSECUTIVE_KIWI_ONLY").is_some()
}

pub(super) struct RoomFixture {
    elapsed_seconds: f64,
    search_reads: usize,
}

impl RoomFixture {
    pub(super) fn get(
        &mut self,
        path: &str,
        phase: &str,
        response: &str,
        draft: Option<&DraftFixture>,
    ) -> Option<Value> {
        let opening = draft
            .and_then(|draft| draft.selection.as_ref())
            .filter(|select| select["timer"]["phase"] == "BAN_PICK");
        let first_card = opening
            .is_some_and(|select| select["gameId"] == 0 && select["actions"][0][0]["id"] == 17);
        let second_card = opening.is_some_and(|select| {
            select["gameId"] == SECOND_GAME && select["actions"][1][0]["id"] == 18
        });
        let replacement_card = opening.is_some_and(|select| {
            (select["gameId"] == 0 || select["gameId"] == REPLACEMENT_GAME)
                && select["actions"][0][0]["id"] == 19
        });
        Some(match path {
            "/lol-lobby/v2/lobby" => json!({
                "partyId":"consecutive-fixture-party","gameConfig":{"queueId":KIWI_QUEUE,"gameMode":"KIWI","isCustom":false},
                "localMember":{"puuid":PLAYER,"isLeader":true},
                "members":[{"puuid":PLAYER,"isLeader":true}],"invitations":[]
            }),
            "/lol-matchmaking/v1/search" => {
                self.search_reads += 1;
                json!({
                    "queueId":KIWI_QUEUE,"searchState":if phase == "Lobby" {"Invalid"} else {"Searching"},
                    "timeInQueue":self.elapsed_seconds,"estimatedQueueTime":54.25,
                    "readyCheck":{"state":"InProgress","playerResponse":response}
                })
            }
            "/lol-champ-select/v1/pickable-champion-ids"
            | "/lol-lobby-team-builder/champ-select/v1/subset-champion-list"
                if first_card =>
            {
                json!([22, 103])
            }
            "/lol-champ-select/v1/pickable-champion-ids"
            | "/lol-lobby-team-builder/champ-select/v1/subset-champion-list"
                if second_card =>
            {
                json!([55, 103, 136])
            }
            "/lol-champ-select/v1/pickable-champion-ids"
            | "/lol-lobby-team-builder/champ-select/v1/subset-champion-list"
                if replacement_card =>
            {
                json!([136, 55])
            }
            "/lol-champ-select/v1/pickable-champion-ids" => json!([22, 55, 103, 136]),
            _ => return None,
        })
    }

    pub(super) fn pick_first_card(
        draft: &mut DraftFixture,
        path: &str,
        body: &[u8],
    ) -> Option<u16> {
        let (group, action, in_progress, game, flow_game, flow_phase, champion, remaining) =
            match path {
                FIRST_CARD_PICK => (0usize, 17, true, 0, 0, "ChampSelect", 22, 103),
                SECOND_CARD_PICK => {
                    (1usize, 18, false, SECOND_GAME, SECOND_GAME, "ReadyCheck", 55, 136)
                }
                REPLACEMENT_CARD_PICK => {
                    (0usize, 19, true, REPLACEMENT_GAME, SECOND_GAME, "ChampSelect", 136, 55)
                }
                _ => return None,
            };
        let accepted = (|| {
            let flow = draft.gameflow.as_ref()?;
            let select = draft.selection.as_mut()?;
            let payload: Value = serde_json::from_slice(body).ok()?;
            let local_action = &select["actions"][group][0];
            if payload != json!({"championId":champion,"type":"pick","completed":true})
                || flow["phase"] != flow_phase
                || flow["gameData"]["queue"]["id"] != KIWI_QUEUE
                || flow["gameData"]["gameId"] != flow_game
                || select["gameId"] != game
                || select["queueId"] != KIWI_QUEUE
                || select["timer"]["phase"] != "BAN_PICK"
                || local_action["id"] != action
                || local_action["type"] != "pick"
                || local_action["completed"] != false
                || local_action["isInProgress"] != in_progress
                || local_action["actorCellId"] != select["localPlayerCellId"]
                || select["myTeam"][0]["cellId"] != select["localPlayerCellId"]
                || select["myTeam"][0]["puuid"] != PLAYER
                || draft.current_champion != Some(0)
            {
                return None;
            }
            select["myTeam"][0]["championId"] = json!(champion);
            select["actions"][group][0]["championId"] = json!(champion);
            select["actions"][group][0]["completed"] = json!(true);
            select["timer"]["phase"] = json!("FINALIZATION");
            select["benchChampions"] = json!([{"championId":remaining}]);
            draft.current_champion = Some(champion);
            Some(())
        })();
        Some(if accepted.is_some() { 204 } else { 409 })
    }

    pub(super) fn swap_bench(draft: &mut DraftFixture, path: &str) -> Option<u16> {
        let requested = path.strip_prefix(BENCH_SWAP)?;
        let accepted = (|| {
            let requested = requested.parse::<u32>().ok()?;
            let selection = draft.selection.as_mut()?;
            let game_allowed = selection["gameId"].as_u64().is_some_and(|id| {
                matches!(id, SECOND_GAME | REPLACEMENT_GAME) || LATER_GAMES.contains(&id)
            });
            if !game_allowed || selection["queueId"] != KIWI_QUEUE {
                return None;
            }
            let local = &selection["myTeam"][0];
            let bench = &selection["benchChampions"][0];
            let current = draft.current_champion?;
            if local["puuid"] != PLAYER
                || local["championId"] != current
                || bench["championId"] != requested
            {
                return None;
            }
            selection["myTeam"][0]["championId"] = json!(requested);
            selection["benchChampions"][0]["championId"] = json!(current);
            draft.current_champion = Some(requested);
            Some(())
        })();
        Some(if accepted.is_some() { 204 } else { 409 })
    }
}

fn flow(phase: &str, game_id: u64, queue: u32, mode: &str) -> Value {
    json!({"phase":phase,"gameData":{"gameId":game_id,"isCustomGame":false,
        "queue":{"id":queue,"gameMode":mode}}})
}

fn kiwi_flow(phase: &str, game_id: u64) -> Value {
    flow(phase, game_id, KIWI_QUEUE, "KIWI")
}

fn selection(game_id: u64, champion: u32, bench: u32, remaining_ms: u32) -> Value {
    json!({"gameId":game_id,"queueId":KIWI_QUEUE,"localPlayerCellId":0,
        "isCustomGame":false,"isSpectating":false,
        "myTeam":[{"cellId":0,"puuid":PLAYER,"championId":champion}],
        "benchEnabled":true,"benchChampions":[{"championId":bench}],
        "timer":{"phase":"FINALIZATION","isInfinite":false,"adjustedTimeLeftInPhase":remaining_ms}
    })
}

fn serve_draft(app: &AppHandle, phase: &'static str, draft: DraftFixture) {
    let server = app.state::<MiniClient>();
    let mut scene = server.scene.lock().unwrap();
    scene.phase = phase;
    if phase == "ReadyCheck" {
        scene.response = "None";
    }
    scene.partial_kiwi = Some(draft);
}

async fn sample(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    phase: &'static str,
    draft: DraftFixture,
) {
    serve_draft(app, phase, draft);
    app.state::<ClientRuntime>()
        .sample_fixture(app, client)
        .await;
    reconcile_companions(app);
}

async fn room(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
    phase: &'static str,
) {
    sample(
        app,
        client,
        phase,
        DraftFixture {
            gameflow: Some(kiwi_flow(phase, 0)),
            ..Default::default()
        },
    )
    .await;
    check_renderer(
        aux,
        &format!(
            "document.querySelector('.aux-activity')?.dataset.phase === {}",
            json!(phase)
        ),
        phase,
        || {},
    )
    .await;
    if phase == "ReadyCheck" {
        click(aux, "[data-action=accept-ready-check]").await;
        let server = app.state::<MiniClient>();
        tokio::time::timeout(Duration::from_secs(4), async {
            while server.scene.lock().unwrap().response != "Accepted" {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("the normal ReadyCheck button reached the synthetic League client");
        app.state::<ClientRuntime>()
            .sample_fixture(app, client)
            .await;
        check_renderer(
            aux,
            "!!document.querySelector('.ready-response')",
            "the accepted server response",
            || {},
        )
        .await;
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClockReading {
    seconds: f64,
    at_ms: f64,
    eta: bool,
}

async fn queue_clock(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
) -> (Vec<ClockReading>, [usize; 3]) {
    let server = app.state::<MiniClient>();
    aux.eval(r#"(() => {
        const caption = document.querySelector('.queue-time');
        const values = window.__hkslgtQueueClock = [];
        window.__hkslgtQueueBeforePolls = [];
        const read = () => {
            const label = caption.textContent;
            const seconds = Number.parseFloat(label);
            const eta = label.includes('/ 54.3 s');
            const last = values.at(-1);
            if (Number.isFinite(seconds) && (last?.seconds !== seconds || last?.eta !== eta)) {
                values.push({ seconds, atMs: performance.now(), eta });
            }
        };
        window.__hkslgtQueueObserver = new MutationObserver(read);
        window.__hkslgtQueueObserver.observe(caption, {subtree:true, childList:true, characterData:true});
        read();
    })()"#).unwrap();
    check_renderer(
        aux,
        "window.__hkslgtQueueClock?.length >= 1",
        "capture the real elapsed display",
        || {},
    )
    .await;
    let initial_reads = server
        .scene
        .lock()
        .unwrap()
        .consecutive_room
        .as_ref()
        .unwrap()
        .search_reads;
    let started = tokio::time::Instant::now();
    for (index, elapsed) in [12.1, 14.2, 16.3].into_iter().enumerate() {
        let poll = index + 1;
        tokio::time::sleep_until(started + Duration::from_millis(2100 * poll as u64)).await;
        aux.eval("window.__hkslgtQueueBeforePolls.push(window.__hkslgtQueueClock.length)")
            .unwrap();
        check_renderer(
            aux,
            &format!("window.__hkslgtQueueBeforePolls.length === {poll}"),
            "mark the samples before the next HTTPS poll",
            || {},
        )
        .await;
        server
            .scene
            .lock()
            .unwrap()
            .consecutive_room
            .as_mut()
            .unwrap()
            .elapsed_seconds = elapsed;
        app.state::<ClientRuntime>()
            .sample_fixture(app, client)
            .await;
        check_renderer(
            aux,
            &format!(
                "Number.parseFloat(document.querySelector('.queue-time')?.textContent) >= {}",
                elapsed.floor()
            ),
            "forward elapsed after the live poll",
            || {},
        )
        .await;
    }
    let (send, receive) = tokio::sync::oneshot::channel();
    let send = Mutex::new(Some(send));
    aux.eval_with_callback("(() => { window.__hkslgtQueueObserver.disconnect(); return [window.__hkslgtQueueClock, window.__hkslgtQueueBeforePolls] })()", move |raw| {
        if let Some(send) = send.lock().unwrap().take() {
            let _ = send.send(raw);
        }
    }).unwrap();
    let (values, before_polls): (Vec<ClockReading>, [usize; 3]) = serde_json::from_str(
        &tokio::time::timeout(Duration::from_secs(3), receive)
            .await
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    let reads = server
        .scene
        .lock()
        .unwrap()
        .consecutive_room
        .as_ref()
        .unwrap()
        .search_reads
        - initial_reads;
    assert_eq!(
        reads, 3,
        "the displayed clock must not create more HTTPS reads than the three paced polls"
    );
    let seconds: Vec<_> = values.iter().map(|value| value.seconds).collect();
    println!("HKSLGT_CONSECUTIVE_KIWI_CLOCK: seconds={seconds:?} beforePolls={before_polls:?} httpsReads={reads}");
    (values, before_polls)
}

fn second_draft(gameflow: Value, champion: u32, bench: u32) -> DraftFixture {
    DraftFixture {
        gameflow: Some(gameflow),
        selection: Some(selection(SECOND_GAME, champion, bench, 5_000)),
        current_champion: Some(champion),
        ..Default::default()
    }
}

fn late_second_draft(gameflow: Value, champion: u32, bench: u32) -> DraftFixture {
    let mut draft = second_draft(gameflow, champion, bench);
    let select = draft.selection.as_mut().unwrap();
    select["timer"]["adjustedTimeLeftInPhase"] = json!(3_000);
    select["myTeam"] = json!([
        {"cellId":0,"puuid":PLAYER,"championId":champion,"spell1Id":7,"spell2Id":6},
        {"cellId":1,"championId":17,"spell1Id":4,"spell2Id":32}
    ]);
    draft
}

async fn assert_forged_swap_blocked(
    aux: &WebviewWindow,
    server: &MiniClient,
    champion: u32,
    label: &str,
) {
    assert_selection_write_blocked(aux, server, "swapBenchChampion", json!([champion]), label)
        .await;
}

async fn assert_selection_write_blocked(
    aux: &WebviewWindow,
    server: &MiniClient,
    method: &str,
    args: Value,
    label: &str,
) {
    let before = server.scene.lock().unwrap().writes.len();
    aux.eval(format!(
        r#"
        delete document.documentElement.dataset.rejectedBenchSwap;
        window.__TAURI__.core.invoke('league_call', {{
            namespace: 'aux-activity-main', method: {method}, args: {args}
        }}).then(result => document.documentElement.dataset.rejectedBenchSwap =
            result.success === false ? 'blocked' : 'unexpected')
        "#,
        method = json!(method)
    ))
    .unwrap();
    check_renderer(
        aux,
        "document.documentElement.dataset.rejectedBenchSwap === 'blocked'",
        label,
        || {},
    )
    .await;
    assert_eq!(
        server.scene.lock().unwrap().writes.len(),
        before,
        "{label}: the rejected IPC call reached the League client's write endpoint"
    );
}

async fn first_card_art(aux: &WebviewWindow, cards: [u32; 2], ally: u32, actionable: bool) {
    check_renderer(
        aux,
        &format!(
            r#"(() => {{
                const slots = [...document.querySelectorAll('.aux-activity[data-phase=ChampSelect] .bench [data-champion-id]')];
                const own = document.querySelector('.mini-team-member[data-local=true][data-cell-id="0"]');
                const ally = document.querySelector('.mini-team-member[data-local=false][data-cell-id="1"]');
                const decoded = (row, selector) => row?.querySelector(selector)?.naturalWidth > 1;
                return slots.length === 2 && {cards}.every(id => slots.some(slot =>
                    Number(slot.dataset.championId) === id && decoded(slot, 'img') &&
                    slot.getAttribute('aria-disabled') === '{disabled}')) &&
                    !!own?.querySelector('.mini-team-champion-empty') &&
                    decoded(own, '.mini-team-spell[data-spell-id="7"] img') &&
                    decoded(own, '.mini-team-spell[data-spell-id="6"] img') &&
                    decoded(ally, '.mini-team-champion[data-champion-id="{ally}"] img') &&
                    decoded(ally, '.mini-team-spell[data-spell-id="4"] img') &&
                    decoded(ally, '.mini-team-spell[data-spell-id="32"] img');
            }})()"#,
            cards = json!(cards),
            disabled = !actionable
        ),
        &format!("both decoded first cards and spells (cards clickable: {actionable})"),
        || {},
    )
    .await;
}

async fn check_first_card(app: &AppHandle, client: &Arc<LocalClient>, aux: &WebviewWindow) {
    let runtime = app.state::<ClientRuntime>();
    let server = app.state::<MiniClient>();
    let hwnd = aux.hwnd().unwrap();
    let ready_flow = kiwi_flow("ReadyCheck", 0);
    let mut select = json!({
        "gameId":0,"queueId":0,"isCustomGame":false,"isSpectating":false,
        "localPlayerCellId":0,"benchEnabled":true,"allowSubsetChampionPicks":true,"benchChampions":[],
        "timer":{"phase":"BAN_PICK","isInfinite":false,"adjustedTimeLeftInPhase":9000},
        "actions":[[{"id":17,"type":"pick","actorCellId":0,"championId":0,"completed":false,"isInProgress":true}]],
        "myTeam":[
            {"cellId":0,"puuid":PLAYER,"championId":0,"spell1Id":7,"spell2Id":6},
            {"cellId":1,"championId":55,"spell1Id":4,"spell2Id":32}
        ]
    });
    let opening = |flow, selection| DraftFixture {
        gameflow: Some(flow),
        selection,
        current_champion: Some(0),
        ..Default::default()
    };
    // The card list can arrive before the current local action does.
    let mut without_live_action = select.clone();
    without_live_action["actions"][0][0]["completed"] = json!(true);
    without_live_action["actions"][0][0]["isInProgress"] = json!(false);
    sample(
        app,
        client,
        "ChampSelect",
        opening(ready_flow.clone(), Some(without_live_action)),
    )
    .await;
    let (_, state) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    if state["view"].is_null() {
        check_renderer(
            aux,
            STOCK_IDLE_MINI,
            "old Mini remained on the idle placeholder despite a live nine-second first draft",
            || {},
        )
        .await;
        panic!(
            "HKSLGT_FIRST_CARD_IDLE_RED: zero draft IDs and own hero 0 hide the two first cards"
        );
    }
    assert_eq!(state["view"]["timerPhase"], "BAN_PICK");
    assert_eq!(state["view"]["selectionActionable"], false);
    assert!(state["view"]["firstPickActionId"].is_null());
    assert_eq!(state["view"]["subsetChampionIds"], json!([22, 103]));
    first_card_art(aux, [22, 103], 55, false).await;
    assert_selection_write_blocked(
        aux,
        &server,
        "chooseChampion",
        json!([22, true]),
        "first cards without a live local action are read-only",
    )
    .await;

    sample(app, client, "ChampSelect", opening(ready_flow, None)).await;
    check_renderer(
        aux,
        r#"
        !!document.querySelector('.aux-activity[data-phase=ChampSelect]') &&
        !document.querySelector('.bench [data-champion-id], .mini-team-member, .current-champion img')
        "#,
        "a verified move into ChampSelect waits for the fresh roster in the original layout",
        || {},
    )
    .await;
    let (_, state) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    assert_eq!(state["view"]["selectionActionable"], false);

    select["queueId"] = json!(KIWI_QUEUE);
    sample(
        app,
        client,
        "ChampSelect",
        opening(kiwi_flow("ChampSelect", 0), Some(select)),
    )
    .await;
    first_card_art(aux, [22, 103], 55, true).await;
    let before = server.scene.lock().unwrap().writes.len();
    click(aux, r#".bench [data-champion-id="22"]"#).await;
    tokio::time::timeout(Duration::from_secs(4), async {
        while server.scene.lock().unwrap().writes.len() == before {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("left-clicking a first card must reach the verified TLS client");
    {
        let scene = server.scene.lock().unwrap();
        assert_eq!(
            &scene.writes[before..],
            &[("PATCH".to_owned(), FIRST_CARD_PICK.to_owned())]
        );
        let draft = scene.partial_kiwi.as_ref().unwrap();
        let got = draft.selection.as_ref().unwrap();
        assert_eq!(draft.current_champion, Some(22));
        assert_eq!(got["actions"][0][0]["completed"], true);
        assert_eq!(got["gameId"], 0);
        assert_eq!(draft.gameflow.as_ref().unwrap()["gameData"]["gameId"], 0);
    }
    runtime.sample_fixture(app, client).await;
    check_renderer(aux, r#"
        document.querySelector('.current-champion[data-champion-id="22"] img')?.naturalWidth > 1 &&
        document.querySelector('.mini-team-member[data-local=true] .mini-team-champion[data-champion-id="22"] img')?.naturalWidth > 1 &&
        document.querySelector('.mini-team-member[data-local=true] .mini-team-spell[data-spell-id="7"] img')?.naturalWidth > 1 &&
        document.querySelector('.mini-team-member[data-local=false] .mini-team-champion[data-champion-id="55"] img')?.naturalWidth > 1
    "#, "first pick is decoded from client readback without a positive game ID", || {}).await;
    assert_eq!(aux.hwnd().unwrap(), hwnd);
    println!("HKSLGT_FIRST_CARD_PASS: two decoded cards remain read-only without a live local action; one real PATCH and own/ally readback with gameId 0");
}

async fn second_draft_portraits(
    aux: &WebviewWindow,
    champion: u32,
    bench: u32,
    actionable: bool,
    label: &str,
) {
    check_renderer(
        aux,
        &format!(
            r#"
        document.querySelector('.aux-activity[data-phase=ChampSelect] .current-champion[data-champion-id="{champion}"] img')?.naturalWidth > 1 &&
        document.querySelector('.bench [data-champion-id="{bench}"][aria-disabled={disabled}] img')?.naturalWidth > 1 &&
        !document.querySelector('.aux-draft-confirming, .aux-draft-waiting, .aux-draft-timer, .current-champion[data-champion-id="22"], .bench [data-champion-id="103"]')
        "#,
            disabled = !actionable,
        ),
        label,
        || {},
    )
    .await;
}

async fn check_second_opening_pick(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
) {
    let runtime = app.state::<ClientRuntime>();
    let server = app.state::<MiniClient>();
    let hwnd = aux.hwnd().unwrap();
    let lagging_flow = kiwi_flow("ReadyCheck", SECOND_GAME);
    let mut draft = second_draft(lagging_flow.clone(), 0, 136);
    let select = draft.selection.as_mut().unwrap();
    select["allowSubsetChampionPicks"] = json!(true);
    select["benchChampions"] = json!([]);
    select["timer"] =
        json!({"phase":"BAN_PICK","isInfinite":false,"adjustedTimeLeftInPhase":10_000});
    let ally_action = json!({
        "id":61,"type":"pick","actorCellId":2,"championId":0,
        "completed":false,"isInProgress":true
    });
    select["actions"] = json!([
        [ally_action.clone()],
        [{"id":18,"type":"pick","actorCellId":0,"championId":0,
          "completed":false,"isInProgress":false}]
    ]);
    select["myTeam"] = json!([
        {"cellId":0,"puuid":PLAYER,"championId":0,"spell1Id":7,"spell2Id":6},
        {"cellId":1,"championId":17,"spell1Id":4,"spell2Id":32},
        {"cellId":2,"championId":0,"spell1Id":4,"spell2Id":7}
    ]);
    sample(app, client, "ChampSelect", draft).await;
    let (_, state) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    let view = &state["view"];
    assert_eq!(view["timerPhase"], "BAN_PICK");
    assert!(view["championId"].is_null());
    assert_eq!(view["selectionActionable"], false);
    let actionable = view["firstPickActionId"] == 18;
    check_renderer(
        aux,
        &format!(
            r#"(() => {{
                const cards = [...document.querySelectorAll('.aux-activity[data-phase=ChampSelect] .bench [data-champion-id]')];
                return cards.length === 3 && [55,103,136].every(id => cards.some(card =>
                    Number(card.dataset.championId) === id && card.getAttribute('aria-disabled') === '{disabled}' &&
                    card.querySelector('img')?.naturalWidth > 1)) &&
                    !!document.querySelector('.mini-team-member[data-local=true] .mini-team-champion-empty') &&
                    document.querySelector('.mini-team-member[data-local=false] .mini-team-champion[data-champion-id="17"] img')?.naturalWidth > 1;
            }})()"#,
            disabled = !actionable,
        ),
        "three decoded second-round cards with a pending local pick after the ally's active group",
        || {},
    )
    .await;
    assert!(
        actionable,
        "HKSLGT_SECOND_OPENING_PICK_RED: the live local pending pick is visible but disabled behind the ally's active group"
    );
    assert_selection_write_blocked(
        aux,
        &server,
        "chooseChampion",
        json!([22, true]),
        "a champion outside the new opening subset cannot be picked",
    )
    .await;
    assert_selection_write_blocked(
        aux,
        &server,
        "leaveGame",
        json!([]),
        "the first-card proof does not unlock leaving the draft",
    )
    .await;

    let before = server.scene.lock().unwrap().writes.len();
    click(aux, r#".bench [data-champion-id="55"]"#).await;
    tokio::time::timeout(Duration::from_secs(4), async {
        while server.scene.lock().unwrap().writes.len() == before {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the second opening card click reached the same TLS client");
    {
        let scene = server.scene.lock().unwrap();
        assert_eq!(
            &scene.writes[before..],
            &[("PATCH".to_owned(), SECOND_CARD_PICK.to_owned())]
        );
        let draft = scene.partial_kiwi.as_ref().unwrap();
        assert_eq!(draft.gameflow.as_ref(), Some(&lagging_flow));
        assert_eq!(draft.current_champion, Some(55));
        let actions = &draft.selection.as_ref().unwrap()["actions"];
        assert_eq!(actions[0][0], ally_action);
        assert_eq!(actions[1][0]["championId"], 55);
        assert_eq!(actions[1][0]["completed"], true);
    }
    runtime.sample_fixture(app, client).await;
    let (_, state) = runtime.fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap().unwrap();
    assert_eq!(state["view"]["selectionActionable"], false);
    second_draft_portraits(aux, 55, 136, true,
        "the second draft's verified bench unlocks while ReadyCheck still lags").await;
    check_renderer(aux, r#"(() => {
        const card = document.querySelector('.bench [data-champion-id="136"]')
        return card?.tabIndex === 0 && getComputedStyle(card).cursor !== 'not-allowed'
    })()"#, "the verified second-round bench is keyboard and pointer accessible", || {}).await;
    assert_selection_write_blocked(aux, &server, "leaveGame", json!([]),
        "the bench handoff does not unlock other controls").await;
    assert_forged_swap_blocked(aux, &server, 22,
        "the new bench cannot accept the previous game's hero").await;
    click_and_read_swap(app, client, aux, &lagging_flow, 136, "second draft ReadyCheck handoff").await;
    second_draft_portraits(aux, 136, 55, true, "the previous champion returned to the bench").await;
    click_and_read_swap(app, client, aux, &lagging_flow, 55, "second draft swap back").await;
    second_draft_portraits(aux, 55, 136, true, "the same Mini follows a second swap").await;
    println!("HKSLGT_SECOND_BENCH_PASS: two clicks, two verified swaps with ReadyCheck still lagging");
    assert_eq!(aux.hwnd().unwrap(), hwnd);
    println!("HKSLGT_SECOND_OPENING_PICK_PASS: three active cards, one verified PATCH and decoded readback in the same Mini");
}

async fn late_second_draft_team(aux: &WebviewWindow, champion: u32, label: &str) {
    check_renderer(
        aux,
        &format!(
            r#"(() => {{
                const rows = [...document.querySelectorAll('.mini-team .mini-team-member')];
                if (rows.length !== 2 || rows[0].dataset.local !== 'true' ||
                    rows[1].dataset.local !== 'false') return false;
                const decoded = (row, selector) => row.querySelector(selector)?.naturalWidth > 1;
                return decoded(rows[0], '.mini-team-champion[data-champion-id="{champion}"] img') &&
                    decoded(rows[0], '.mini-team-spell[data-spell-id="7"] img') &&
                    decoded(rows[0], '.mini-team-spell[data-spell-id="6"] img') &&
                    decoded(rows[1], '.mini-team-champion[data-champion-id="17"] img') &&
                    decoded(rows[1], '.mini-team-spell[data-spell-id="4"] img') &&
                    decoded(rows[1], '.mini-team-spell[data-spell-id="32"] img');
            }})()"#
        ),
        label,
        || {},
    )
    .await;
}

async fn swap_in_second_draft(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
    gameflow: Value,
    current: &mut (u32, u32),
    label: &str,
) -> bool {
    let (champion, bench) = *current;
    let runtime = app.state::<ClientRuntime>();
    sample(
        app,
        client,
        "ChampSelect",
        late_second_draft(gameflow.clone(), champion, bench),
    )
    .await;
    let (_, state) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    let actionable = state["view"]["selectionActionable"] == true;
    println!(
        "HKSLGT_CONSECUTIVE_KIWI_BENCH: {label}, flowGame={} mode={} champion={} actionable={actionable}",
        gameflow["gameData"]["gameId"], state["view"]["gameMode"], state["view"]["championId"]
    );
    if state["view"].is_null() {
        check_renderer(aux, STOCK_IDLE_MINI, label, || {}).await;
        panic!("{label}: the three-second second draft reproduced the old idle placeholder");
    }
    assert_eq!(state["view"]["gameMode"], "KIWI", "{label}");
    assert_eq!(state["view"]["timerPhase"], "FINALIZATION", "{label}");
    second_draft_portraits(aux, champion, bench, actionable, label).await;
    late_second_draft_team(aux, champion, label).await;
    for selector in [
        format!(r#".current-champion[data-champion-id="{champion}"] img"#),
        format!(r#".bench [data-champion-id="{bench}"] img"#),
        r#".mini-team-champion[data-champion-id="17"] img"#.to_owned(),
    ] {
        aux.eval("delete document.documentElement.dataset.smokeColored")
            .unwrap();
        assert_color_portrait(aux, &selector).await;
    }
    if !actionable {
        // Observe both rejected shapes on the old build before reporting failure.
        return false;
    }

    assert_forged_swap_blocked(
        aux,
        &app.state::<MiniClient>(),
        22,
        "even a pickable champion outside the live bench cannot be requested through IPC",
    )
    .await;
    click_and_read_swap(app, client, aux, &gameflow, bench, label).await;
    second_draft_portraits(
        aux,
        bench,
        champion,
        true,
        "second draft after client readback",
    )
    .await;
    aux.eval("delete document.documentElement.dataset.smokeColored")
        .unwrap();
    assert_color_portrait(
        aux,
        &format!(r#".current-champion[data-champion-id="{bench}"] img"#),
    )
    .await;
    *current = (bench, champion);
    true
}

async fn click_and_read_swap(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
    gameflow: &Value,
    bench: u32,
    label: &str,
) {
    let server = app.state::<MiniClient>();
    let before = server.scene.lock().unwrap().writes.len();
    click(aux, &format!(r#".bench [data-champion-id="{bench}"]"#)).await;
    tokio::time::timeout(Duration::from_secs(4), async {
        while server.scene.lock().unwrap().writes.len() == before {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{label}: clicking the bench never reached the TLS client"));
    {
        let scene = server.scene.lock().unwrap();
        assert_eq!(
            &scene.writes[before..],
            &[("POST".to_owned(), format!("{BENCH_SWAP}{bench}"))],
            "{label}: the bench click must reach the exact endpoint once"
        );
        let draft = scene.partial_kiwi.as_ref().unwrap();
        assert_eq!(draft.gameflow.as_ref(), Some(gameflow), "{label}");
        assert_eq!(draft.current_champion, Some(bench), "{label}");
    }
    app.state::<ClientRuntime>()
        .sample_fixture(app, client)
        .await;
}

async fn six_bench_portraits(
    aux: &WebviewWindow,
    champion: u32,
    bench: [u32; 6],
    actionable: bool,
    label: &str,
) {
    let started = Instant::now();
    check_renderer(
        aux,
        &format!(
            r#"(() => {{
                const decoded = (portrait, id) => {{
                    const img = portrait?.querySelector('img');
                    return Number(portrait?.dataset.championId) === id && img?.complete &&
                        img.naturalWidth > 1 && img.currentSrc.includes('/champion-icons/' + id + '.png');
                }};
                const own = document.querySelector('.aux-activity[data-phase=ChampSelect] .current-champion');
                const slots = [...document.querySelectorAll('.bench [data-champion-id]')];
                return decoded(own, {champion}) && slots.length === 6 &&
                    {bench}.every(id => slots.some(slot => decoded(slot, id))) &&
                    !document.querySelector('.aux-draft-confirming, .aux-draft-waiting, .aux-draft-timer') &&
                    ({actionable}
                        ? slots.find(slot => Number(slot.dataset.championId) === {first})?.getAttribute('aria-disabled') === 'false'
                        : slots.every(slot => slot.getAttribute('aria-disabled') === 'true'));
            }})()"#,
            bench = json!(bench),
            first = bench[0],
        ),
        label,
        || {},
    )
    .await;
    let elapsed = started.elapsed();
    assert!(
        elapsed <= Duration::from_secs(1),
        "{label}: WebView2 took {elapsed:?}"
    );
    println!("HKSLGT_KIWI_SEVEN_PORTRAITS: {label}, rendered in {elapsed:?}");
}

async fn mislabeled_queue_draft(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
    champion: u32,
    target: u32,
) {
    let gameflow = flow("ChampSelect", SECOND_GAME, KIWI_QUEUE, "CLASSIC");
    let mut bench = [target, 1, 2, 4, 12, 17];
    let mut view = selection(SECOND_GAME, champion, target, 18_000);
    view["benchChampions"] = json!(bench.map(|id| json!({"championId": id})));
    sample(
        app,
        client,
        "ChampSelect",
        DraftFixture {
            gameflow: Some(gameflow.clone()),
            selection: Some(view.clone()),
            current_champion: Some(champion),
            ..Default::default()
        },
    )
    .await;
    let (_, state) = app
        .state::<ClientRuntime>()
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    println!(
        "HKSLGT_KIWI_MISLABELED_QUEUE: phase={} mode={} champion={} bench={} actionable={}",
        state["view"]["phase"],
        state["view"]["gameMode"],
        state["view"]["championId"],
        state["view"]["bench"],
        state["view"]["selectionActionable"]
    );
    assert_eq!(state["view"]["gameMode"], "KIWI");
    assert_eq!(state["view"]["timerPhase"], "FINALIZATION");
    assert_eq!(state["view"]["selectionActionable"], true);
    six_bench_portraits(
        aux,
        champion,
        bench,
        true,
        "own champion and six decoded KIWI bench portraits",
    )
    .await;
    sample(
        app,
        client,
        "ChampSelect",
        DraftFixture {
            gameflow: Some(flow("ReadyCheck", SECOND_GAME, KIWI_QUEUE, "CLASSIC")),
            selection: Some(view.clone()),
            current_champion: Some(champion),
            ..Default::default()
        },
    )
    .await;
    six_bench_portraits(
        aux,
        champion,
        bench,
        false,
        "a lagging ReadyCheck with the right queue number cannot hide the live KIWI portraits",
    )
    .await;
    let mut unnumbered = view.clone();
    unnumbered["gameId"] = json!(0);
    unnumbered["queueId"] = json!(0);
    sample(
        app,
        client,
        "ChampSelect",
        DraftFixture {
            selection: Some(unnumbered),
            current_champion: Some(champion),
            ..Default::default()
        },
    )
    .await;
    six_bench_portraits(
        aux,
        champion,
        bench,
        false,
        "authoritative bench and current hero render before gameflow or queue metadata arrive",
    )
    .await;
    let server = app.state::<MiniClient>();
    assert_forged_swap_blocked(aux, &server, target, "missing draft metadata").await;
    sample(
        app,
        client,
        "ChampSelect",
        DraftFixture {
            gameflow: Some(gameflow.clone()),
            selection: Some(view),
            current_champion: Some(champion),
            ..Default::default()
        },
    )
    .await;
    click_and_read_swap(
        app,
        client,
        aux,
        &gameflow,
        target,
        "mislabeled KIWI bench swap",
    )
    .await;
    bench[0] = champion;
    six_bench_portraits(
        aux,
        target,
        bench,
        true,
        "all seven portraits after the verified KIWI swap",
    )
    .await;
}

async fn reject_second_draft_write(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
    draft: DraftFixture,
    bench: u32,
    label: &str,
) {
    sample(app, client, "ChampSelect", draft).await;
    let runtime = app.state::<ClientRuntime>();
    let (_, state) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    assert_ne!(state["view"]["selectionActionable"], true, "{label}");
    check_renderer(
        aux,
        "!document.querySelector('.bench [aria-disabled=false]')",
        label,
        || {},
    )
    .await;
    assert_forged_swap_blocked(aux, &app.state::<MiniClient>(), bench, label).await;
}

async fn check_automatic_bench_owner(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
    champion: u32,
    target: u32,
) {
    let runtime = app.state::<ClientRuntime>();
    let server = app.state::<MiniClient>();
    let mut gameflow = kiwi_flow("ChampSelect", SECOND_GAME);
    gameflow["gameData"]["queue"]["type"] = json!("ARAM");
    let mut draft = selection(SECOND_GAME, champion, target, 18_000);
    draft["timer"]["totalTimeInPhase"] = json!(30_000);
    let response = |selection| DraftFixture {
        gameflow: Some(gameflow.clone()),
        selection: Some(selection),
        current_champion: Some(champion),
        ..Default::default()
    };
    let pick = json!({
        "aram": {
            "enabled": true,
            "champions": {"default": [target]},
            "benchSwapAccumulatedDelaySeconds": 0
        }
    });

    sample(app, client, "ChampSelect", response(draft.clone())).await;
    second_draft_portraits(
        aux,
        champion,
        target,
        true,
        "confirmed draft before the auto-swap",
    )
    .await;
    let before = server.scene.lock().unwrap().writes.len();

    // Keep the planner's applied snapshot stable and change only the owner in the fresh TLS read.
    let mut conflicting = draft.clone();
    conflicting["myTeam"][0]["puuid"] = json!("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee");
    serve_draft(app, "ChampSelect", response(conflicting));
    runtime
        .automate_aram_fixture(client, &gameflow, &draft, &pick)
        .await;
    assert_eq!(
        server.scene.lock().unwrap().writes.len(),
        before,
        "the same game, cell and bench do not authorize an auto-swap for another account"
    );

    // Run the positive control after the rejection to avoid deduping away the unsafe attempt.
    serve_draft(app, "ChampSelect", response(draft.clone()));
    runtime
        .automate_aram_fixture(client, &gameflow, &draft, &pick)
        .await;
    assert_eq!(
        &server.scene.lock().unwrap().writes[before..],
        &[("POST".to_owned(), format!("{BENCH_SWAP}{target}"))],
        "the identical automatic selection for the signed-in player must write exactly once"
    );
    runtime.sample_fixture(app, client).await;
    second_draft_portraits(
        aux,
        target,
        champion,
        true,
        "client readback after the verified auto-swap",
    )
    .await;
    println!("HKSLGT_KIWI_AUTOMATIC_BENCH_OWNER: different owner sent zero writes; signed-in owner swapped once and read back");
}

async fn check_replacement_opening_pick(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
    stale_flow: &Value,
) {
    let server = app.state::<MiniClient>();
    let runtime = app.state::<ClientRuntime>();
    let hwnd = aux.hwnd().unwrap();
    let before = server.scene.lock().unwrap().writes.len();
    let opening = |flow: &Value, game_id: u64, player: &str| {
        let mut select = selection(game_id, 0, 55, 9_000);
        select["allowSubsetChampionPicks"] = json!(true);
        select["benchChampions"] = json!([]);
        select["timer"]["phase"] = json!("BAN_PICK");
        select["myTeam"] = json!([
            {"cellId":0,"puuid":player,"championId":0,"spell1Id":7,"spell2Id":6},
            {"cellId":1,"championId":17,"spell1Id":4,"spell2Id":32}
        ]);
        select["actions"] = json!([[{
            "id":19,"actorCellId":0,"type":"pick","championId":0,
            "completed":false,"isInProgress":true
        }]]);
        DraftFixture {
            gameflow: Some(flow.clone()),
            selection: Some(select),
            current_champion: Some(0),
            ..Default::default()
        }
    };

    sample(app, client, "ChampSelect", opening(stale_flow, 0, PLAYER)).await;
    let (_, partial) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    assert_eq!(runtime.fixture_draft_game_id(), None);
    assert!(partial["view"]["firstPickActionId"].is_null());
    assert_eq!(partial["view"]["selectionActionable"], false);
    first_card_art(aux, [136, 55], 17, false).await;
    assert_selection_write_blocked(
        aux,
        &server,
        "chooseChampion",
        json!([136, true]),
        "unnumbered replacement opening cards cannot inherit the canceled game's scope",
    )
    .await;

    let unrelated_flow = kiwi_flow("ChampSelect", UNRELATED_GAME);
    sample(
        app,
        client,
        "ChampSelect",
        opening(&unrelated_flow, REPLACEMENT_GAME, PLAYER),
    )
    .await;
    check_renderer(
        aux,
        STOCK_IDLE_MINI,
        "unretired conflicting flow cannot authorize a replacement pick",
        || {},
    )
    .await;
    assert_selection_write_blocked(
        aux,
        &server,
        "chooseChampion",
        json!([136, true]),
        "a numbered opening with an unrelated unretired flow cannot authorize a pick",
    )
    .await;

    sample(
        app,
        client,
        "ChampSelect",
        opening(stale_flow, REPLACEMENT_GAME, PLAYER),
    )
    .await;
    let (_, confirmed) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    assert_eq!(runtime.fixture_draft_game_id(), Some(REPLACEMENT_GAME));
    assert!(confirmed["view"].get("gameId").is_none());
    assert_eq!(confirmed["view"]["firstPickActionId"], 19);
    assert_eq!(confirmed["view"]["selectionActionable"], false);
    assert_eq!(confirmed["view"]["subsetChampionIds"], json!([136, 55]));
    first_card_art(aux, [136, 55], 17, true).await;

    // Retiring a game does not excuse a conflicting fresh ownership read.
    serve_draft(
        app,
        "ChampSelect",
        opening(stale_flow, REPLACEMENT_GAME, "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"),
    );
    assert_selection_write_blocked(
        aux,
        &server,
        "chooseChampion",
        json!([136, true]),
        "a fresh foreign local slot cannot use the previously enabled first card",
    )
    .await;
    serve_draft(
        app,
        "ChampSelect",
        opening(&unrelated_flow, REPLACEMENT_GAME, PLAYER),
    );
    assert_selection_write_blocked(
        aux,
        &server,
        "chooseChampion",
        json!([136, true]),
        "a fresh unrelated unretired game cannot use the previously enabled first card",
    )
    .await;
    serve_draft(
        app,
        "ChampSelect",
        opening(stale_flow, REPLACEMENT_GAME, PLAYER),
    );
    assert_eq!(server.scene.lock().unwrap().writes.len(), before);
    click(aux, r#".bench [data-champion-id="136"]"#).await;
    tokio::time::timeout(Duration::from_secs(4), async {
        while server.scene.lock().unwrap().writes.len() == before {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the replacement opening card click reached the same TLS client");
    {
        let scene = server.scene.lock().unwrap();
        assert_eq!(
            &scene.writes[before..],
            &[("PATCH".to_owned(), REPLACEMENT_CARD_PICK.to_owned())]
        );
        let draft = scene.partial_kiwi.as_ref().unwrap();
        assert_eq!(draft.gameflow.as_ref(), Some(stale_flow));
        assert_eq!(draft.current_champion, Some(136));
        let select = draft.selection.as_ref().unwrap();
        assert_eq!(select["gameId"], REPLACEMENT_GAME);
        assert_eq!(select["myTeam"][0]["puuid"], PLAYER);
        assert_eq!(select["myTeam"][0]["championId"], 136);
        assert_eq!(select["actions"][0][0]["id"], 19);
        assert_eq!(select["actions"][0][0]["championId"], 136);
        assert_eq!(select["actions"][0][0]["completed"], true);
        assert_eq!(select["benchChampions"], json!([{"championId":55}]));
    }
    runtime.sample_fixture(app, client).await;
    late_second_draft_team(
        aux,
        136,
        "replacement first pick reads back the signed-in hero and spells",
    )
    .await;
    assert_eq!(aux.hwnd().unwrap(), hwnd);
    println!("HKSLGT_REPLACEMENT_OPENING_PICK_PASS: zero conflicting writes, one verified first-card PATCH over retired gameflow and decoded local roster readback in the same Mini");
}

async fn check_replacement_after_dodge(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
) {
    let server = app.state::<MiniClient>();
    let runtime = app.state::<ClientRuntime>();
    let hwnd = aux.hwnd().unwrap();
    let stale_flow = kiwi_flow("ChampSelect", SECOND_GAME);
    sample(
        app,
        client,
        "Matchmaking",
        DraftFixture {
            gameflow: Some(stale_flow.clone()),
            ..Default::default()
        },
    )
    .await;
    check_renderer(
        aux,
        "!document.querySelector('.current-champion, .bench')",
        "the confirmed requeue and missing draft clear the canceled second draft despite lagging gameflow",
        || {},
    )
    .await;

    let replacement = |id| DraftFixture {
        gameflow: Some(stale_flow.clone()),
        selection: Some(selection(id, 136, 55, 26_000)),
        current_champion: Some(136),
        ..Default::default()
    };
    sample(app, client, "ChampSelect", replacement(0)).await;
    let (_, state) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    if state["view"].is_null() {
        check_renderer(
            aux,
            STOCK_IDLE_MINI,
            "the 26-second replacement draft reproduces the actual stock idle panel",
            || {},
        )
        .await;
        panic!("HKSLGT_REPLACEMENT_DRAFT_IDLE_RED: after the second draft dodged, the live unnumbered replacement roster was hidden by retired gameflow");
    }
    second_draft_portraits(
        aux,
        136,
        55,
        false,
        "live replacement portraits are read-only until the client gives the draft a number",
    )
    .await;
    assert_forged_swap_blocked(
        aux,
        &server,
        55,
        "a roster alone cannot authorize a swap in an unnumbered replacement",
    )
    .await;

    // An unnumbered offered board can disappear before the next set of opening cards.
    // Retain the previous game's verified retirement while observing this requeue.
    sample(
        app,
        client,
        "Matchmaking",
        DraftFixture {
            gameflow: Some(stale_flow.clone()),
            ..Default::default()
        },
    )
    .await;
    check_renderer(
        aux,
        "!document.querySelector('.current-champion, .bench')",
        "the unnumbered offered board clears before the replacement opening",
        || {},
    )
    .await;
    check_replacement_opening_pick(app, client, aux, &stale_flow).await;
    second_draft_portraits(
        aux,
        136,
        55,
        true,
        "the numbered replacement can use its own bench",
    )
    .await;
    click_and_read_swap(
        app,
        client,
        aux,
        &stale_flow,
        55,
        "replacement draft bench swap",
    )
    .await;
    second_draft_portraits(
        aux,
        55,
        136,
        true,
        "replacement swap is decoded from client readback",
    )
    .await;
    assert_eq!(aux.hwnd().unwrap(), hwnd);
    println!("HKSLGT_REPLACEMENT_DRAFT_PASS: same Mini, readonly before ID, one verified bench POST after ID and decoded readback");
}

async fn check_later_drafts_after_dodge(
    app: &AppHandle,
    client: &Arc<LocalClient>,
    aux: &WebviewWindow,
) {
    let server = app.state::<MiniClient>();
    let hwnd = aux.hwnd().unwrap();
    let runtime = app.state::<ClientRuntime>();
    let mut previous = SECOND_GAME;
    let mut finished = REPLACEMENT_GAME;
    for new_game in LATER_GAMES {
        let older_flow = kiwi_flow("ChampSelect", previous);
        let exit = || DraftFixture {
            gameflow: Some(older_flow.clone()),
            ..Default::default()
        };
        sample(app, client, "InProgress", exit()).await;
        if finished == REPLACEMENT_GAME {
            // Searching is verified before the selection endpoint clears. On
            // the next observation the selection is absent but search is down.
            sample(
                app,
                client,
                "Matchmaking",
                DraftFixture {
                    selection: Some(selection(finished, 55, 136, 2_000)),
                    current_champion: Some(55),
                    ..exit()
                },
            )
            .await;
            server.scene.lock().unwrap().matchmaking_unavailable = true;
        }
        // For the final transition only Lobby and an absent selection are
        // observed. Gameflow still reports the older canceled draft.
        let exit_phase = if finished == REPLACEMENT_GAME { "Matchmaking" } else { "Lobby" };
        sample(app, client, exit_phase, exit()).await;
        server.scene.lock().unwrap().matchmaking_unavailable = false;

        let finished_flow = kiwi_flow("ChampSelect", finished);
        let later = |flow: &Value, id| DraftFixture {
            gameflow: Some(flow.clone()),
            selection: Some(selection(id, 136, 55, 26_000)),
            current_champion: Some(136),
            ..Default::default()
        };
        for flow in [&older_flow, &finished_flow] {
            sample(app, client, "ChampSelect", later(flow, 0)).await;
            let (_, state) = runtime
                .fields(crate::lcu::aux_activity::NAMESPACE, "state")
                .unwrap()
                .unwrap();
            assert!(
                runtime.fixture_draft_game_id().is_none()
                    && state["view"]["selectionActionable"] == false,
                "HKSLGT_SPLIT_REQUEUE: a later board cannot borrow the ended draft's scope"
            );
            second_draft_portraits(
                aux,
                136,
                55,
                false,
                "later draft shows fresh portraits, regardless of which ended draft gameflow still reports",
            )
            .await;
            assert_forged_swap_blocked(aux, &server, 55, "later draft is still unnumbered").await;
        }
        if finished == REPLACEMENT_GAME {
            println!("HKSLGT_SPLIT_REQUEUE_PASS: searching before draft absence still clears the finished scope");
        }

        sample(app, client, "ChampSelect", later(&finished_flow, new_game)).await;
        second_draft_portraits(aux, 136, 55, true, "the later numbered draft has its own bench").await;
        click_and_read_swap(app, client, aux, &finished_flow, 55, "later draft bench swap").await;
        second_draft_portraits(aux, 55, 136, true, "later draft reads back the swap").await;
        if exit_phase == "Lobby" {
            println!("HKSLGT_LOBBY_EXIT_PASS: owned room and absent session retired the draft without a Matchmaking or ReadyCheck sample");
        }
        assert_eq!(aux.hwnd().unwrap(), hwnd);
        previous = finished;
        finished = new_game;
    }
    println!("HKSLGT_LATER_DRAFTS_PASS: two later drafts show their own boards and swap once each after confirmation");
}

pub(super) async fn check(app: &AppHandle) {
    set_preference(app, AUX_WINDOW, "enabled", true);
    set_preference(app, OPGG_WINDOW, "enabled", false);
    set_preference(app, RESG_NAMESPACE, "enabled", false);
    let server = app.state::<MiniClient>();
    server.scene.lock().unwrap().consecutive_room = Some(RoomFixture {
        elapsed_seconds: 10.0,
        search_reads: 0,
    });
    let client =
        Arc::new(LocalClient::fixture_at(server.port).expect("real synthetic LCU connection"));
    sample(
        app,
        &client,
        "Lobby",
        DraftFixture {
            gameflow: Some(kiwi_flow("Lobby", 0)),
            ..Default::default()
        },
    )
    .await;
    let aux = wait_for_popup(app, "aux", || {}).await;
    let hwnd = aux.hwnd().unwrap();
    check_renderer(
        &aux,
        "!!document.querySelector('[data-phase=Lobby]')",
        "initial KIWI room",
        || {},
    )
    .await;
    room(app, &client, &aux, "Matchmaking").await;
    room(app, &client, &aux, "ReadyCheck").await;
    check_first_card(app, &client, &aux).await;
    sample(
        app,
        &client,
        "ChampSelect",
        DraftFixture {
            gameflow: Some(kiwi_flow("ChampSelect", FIRST_GAME)),
            selection: Some(selection(FIRST_GAME, 22, 103, 20_000)),
            current_champion: Some(22),
            ..Default::default()
        },
    )
    .await;
    check_renderer(
        &aux,
        r#"
        document.querySelector('.current-champion[data-champion-id="22"] img')?.naturalWidth > 1 &&
        document.querySelector('.bench [data-champion-id="103"] img')?.naturalWidth > 1
    "#,
        "first KIWI draft with Ashe and Ahri",
        || {},
    )
    .await;
    assert_color_portrait(&aux, ".current-champion[data-champion-id='22'] img").await;

    let current_first = || DraftFixture {
        gameflow: Some(kiwi_flow("ChampSelect", FIRST_GAME)),
        selection: Some(selection(FIRST_GAME, 22, 103, 18_000)),
        current_champion: Some(22),
        ..Default::default()
    };
    sample(app, &client, "ReadyCheck", current_first()).await;
    check_renderer(
        &aux,
        "!!document.querySelector('.aux-activity[data-phase=ChampSelect] .current-champion[data-champion-id=\"22\"]')",
        "late ReadyCheck does not retire a corroborated first draft",
        || {},
    )
    .await;
    sample(
        app,
        &client,
        "ChampSelect",
        DraftFixture {
            gameflow: Some(kiwi_flow("ChampSelect", FIRST_GAME)),
            selection: Some(selection(SECOND_GAME, 55, 136, 5_000)),
            current_champion: Some(55),
            ..Default::default()
        },
    )
    .await;
    let runtime = app.state::<ClientRuntime>();
    let (_, disputed) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    assert_ne!(
        disputed["view"]["championId"], 55,
        "the second draft cannot replace an unretired first draft"
    );
    check_renderer(
        &aux,
        STOCK_IDLE_MINI,
        "an unknown game conflict uses the original idle placeholder before the first exits",
        || {},
    )
    .await;
    sample(app, &client, "ChampSelect", current_first()).await;
    check_renderer(
        &aux,
        "!!document.querySelector('.current-champion[data-champion-id=\"22\"]')",
        "the first draft returns after its own session agrees again",
        || {},
    )
    .await;

    sample(
        app,
        &client,
        "InProgress",
        DraftFixture {
            gameflow: Some(kiwi_flow("ChampSelect", FIRST_GAME)),
            ..Default::default()
        },
    )
    .await;
    let (_, intervening) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    assert!(
        intervening["view"].is_null(),
        "a direct in-game sample without selection no longer publishes the first draft"
    );
    wait_for_close(app, "aux", || {}).await;

    // The second roster can arrive before the last terminal sample of game one.
    // That provisional view must not take ownership of game one's retirement.
    sample(
        app,
        &client,
        "ChampSelect",
        late_second_draft(kiwi_flow("InProgress", FIRST_GAME), 55, 136),
    )
    .await;
    let provisional = wait_for_popup(app, "aux", || {}).await;
    assert_eq!(provisional.hwnd().unwrap(), hwnd);
    second_draft_portraits(
        &aux,
        55,
        136,
        false,
        "the second roster can be visible before the first game's exit is confirmed",
    )
    .await;
    assert_forged_swap_blocked(
        &aux,
        &server,
        136,
        "the provisional second roster is read-only",
    )
    .await;

    sample(
        app,
        &client,
        "EndOfGame",
        DraftFixture {
            gameflow: Some(kiwi_flow("EndOfGame", FIRST_GAME)),
            ..Default::default()
        },
    )
    .await;
    wait_for_close(app, "aux", || {}).await;
    sample(
        app,
        &client,
        "Lobby",
        DraftFixture {
            gameflow: Some(kiwi_flow("Lobby", 0)),
            ..Default::default()
        },
    )
    .await;
    let (_, second_room) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    assert_eq!(
        second_room["view"]["phase"], "Lobby",
        "the next room is eligible to show after the first draft retires"
    );
    let again = wait_for_popup(app, "aux", || {}).await;
    assert_eq!(
        again.hwnd().unwrap(),
        hwnd,
        "return to the same native Mini"
    );
    check_renderer(&aux, "!!document.querySelector('[data-phase=Lobby]') && !document.querySelector('.current-champion')", "return to room without retaining the first draft", || {}).await;
    room(app, &client, &aux, "Matchmaking").await;
    let (clock, before_polls) = queue_clock(app, &client, &aux).await;
    room(app, &client, &aux, "ReadyCheck").await;

    let mut choosing = second_draft(
        json!({"phase":"ReadyCheck", "gameData":{"gameId":0}}),
        0,
        22,
    );
    let draft = choosing.selection.as_mut().unwrap();
    draft["gameId"] = json!(0);
    draft["queueId"] = json!(0);
    draft["allowSubsetChampionPicks"] = json!(true);
    draft["timer"] = json!({"phase":"BAN_PICK","isInfinite":false,"adjustedTimeLeftInPhase":9000});
    draft["myTeam"] = json!([
        {"cellId":0,"championId":0,"spell1Id":7,"spell2Id":6},
        {"cellId":1,"championId":55,"spell1Id":4,"spell2Id":32},
        {"cellId":2,"championId":103,"spell1Id":4,"spell2Id":7},
        {"cellId":3,"championId":136,"spell1Id":6,"spell2Id":32},
        {"cellId":4,"championId":17,"spell1Id":6,"spell2Id":7}
    ]);
    sample(app, &client, "ChampSelect", choosing).await;
    let (_, opening) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .unwrap()
        .unwrap();
    assert_eq!(
        opening["view"]["timerPhase"], "BAN_PICK",
        "a provisional second draft must not be retired by the first game's exit"
    );
    assert_eq!(opening["view"]["selectionActionable"], false);
    check_renderer(&aux, r#"(() => {
        const team = document.querySelector('.aux-activity[data-phase=ChampSelect] .mini-team');
        const rows = [...(team?.querySelectorAll('.mini-team-member') ?? [])];
        if (rows.length !== 5 || rows[0].dataset.local !== 'true') return false;
        const own = rows[0].querySelector('.mini-team-champion-empty');
        const heal = rows[0].querySelector('.mini-team-spell[data-spell-id="7"] img');
        const ghost = rows[0].querySelector('.mini-team-spell[data-spell-id="6"] img');
        return !!own && heal?.getAttribute('src')?.includes('/Icons2D/fixture-heal.png') &&
            ghost?.naturalWidth === 3 && heal.naturalWidth === 3 &&
            heal.getBoundingClientRect().top >= own.getBoundingClientRect().bottom &&
            rows.every(row => row.getBoundingClientRect().right <= document.documentElement.clientWidth &&
                [...row.querySelectorAll('.mini-team-spell img')].filter(img => img.naturalWidth === 3).length === 2) &&
            rows.slice(1).every(row => row.querySelector('.mini-team-champion img')?.naturalWidth > 1) &&
            !document.querySelector('.aux-draft-confirming, .aux-draft-waiting, .aux-draft-timer') &&
            document.querySelector('.bench [data-champion-id="22"]')?.getAttribute('aria-disabled') === 'true';
    })()"#, "second-draft card stage shows five roster slots, decoded champions and spells in the original Mini", || {}).await;
    assert_color_portrait(&aux, ".mini-team-champion[data-champion-id='55'] img").await;
    assert_forged_swap_blocked(
        &aux,
        &server,
        22,
        "the early team strip cannot authorize a bench swap",
    )
    .await;
    println!("HKSLGT_CONSECUTIVE_KIWI_OPENING_TEAM: five slots fit the Mini; four ally portraits and ten spells decoded before self picked");
    check_second_opening_pick(app, &client, &aux).await;

    let mut portraits = (55, 136);
    let stale = swap_in_second_draft(
        app,
        &client,
        &aux,
        kiwi_flow("ChampSelect", FIRST_GAME),
        &mut portraits,
        "retired first game still returned after an intervening incomplete in-game sample",
    )
    .await;
    let alias = swap_in_second_draft(
        app,
        &client,
        &aux,
        flow("ChampSelect", SECOND_GAME, KIWI_QUEUE, "ARAM"),
        &mut portraits,
        "KIWI queue with the shared ARAM game mode label",
    )
    .await;
    assert!(
        stale && alias,
        "the verified second KIWI draft must allow a real bench swap: retired game allowed={stale}, shared ARAM label allowed={alias}"
    );
    let (champion, bench) = portraits;
    assert_eq!((champion, bench), (55, 136));
    assert_eq!(aux.hwnd().unwrap(), hwnd);
    assert!(
        aux.is_visible().unwrap(),
        "the current second draft stays visible"
    );

    let mut changed_player = second_draft(kiwi_flow("ChampSelect", SECOND_GAME), champion, bench);
    changed_player.selection.as_mut().unwrap()["myTeam"][0]["puuid"] =
        json!("different-fixture-player");
    check_renderer(
        &aux,
        "!!document.querySelector('.bench [aria-disabled=false]')",
        "the known second draft is still enabled before the server-side player changes",
        || {},
    )
    .await;
    // Do not publish a new view here. The action must re-read the player identity.
    serve_draft(app, "ChampSelect", changed_player);
    assert_forged_swap_blocked(
        &aux,
        &server,
        bench,
        "a different player occupying the same cell cannot use the previously enabled bench",
    )
    .await;

    let mut unidentified =
        second_draft(flow("ChampSelect", 0, KIWI_QUEUE, "ARAM"), champion, bench);
    unidentified
        .selection
        .as_mut()
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("gameId");
    sample(app, &client, "ChampSelect", unidentified).await;
    second_draft_portraits(
        &aux,
        champion,
        bench,
        false,
        "the shared ARAM label without a positive game ID displays a read-only bench",
    )
    .await;

    let mut changed_game = second_draft(
        flow("ChampSelect", UNRELATED_GAME, KIWI_QUEUE, "ARAM"),
        champion,
        bench,
    );
    changed_game.selection.as_mut().unwrap()["gameId"] = json!(UNRELATED_GAME);
    serve_draft(app, "ChampSelect", changed_game);
    assert_forged_swap_blocked(
        &aux,
        &server,
        bench,
        "a newly identified game cannot authorize an IPC call from an unidentified snapshot",
    )
    .await;

    let mut missing_id = second_draft(kiwi_flow("ChampSelect", FIRST_GAME), champion, bench);
    missing_id.selection.as_mut().unwrap()["gameId"] = Value::Null;
    let mut retired_id = second_draft(kiwi_flow("ChampSelect", SECOND_GAME), champion, bench);
    retired_id.selection.as_mut().unwrap()["gameId"] = json!(FIRST_GAME);
    for (label, draft) in [
        ("no game ID on the draft endpoint", missing_id),
        ("the draft endpoint returns the retired game ID", retired_id),
        (
            "an unrelated active game on gameflow",
            second_draft(kiwi_flow("ChampSelect", UNRELATED_GAME), champion, bench),
        ),
    ] {
        reject_second_draft_write(app, &client, &aux, draft, bench, label).await;
    }

    sample(
        app,
        &client,
        "ChampSelect",
        second_draft(kiwi_flow("EndOfGame", 0), champion, bench),
    )
    .await;
    second_draft_portraits(
        &aux,
        champion,
        bench,
        false,
        "stale terminal response without a game ID stays read-only",
    )
    .await;
    assert_forged_swap_blocked(
        &aux,
        &server,
        bench,
        "a terminal response without a game ID cannot authorize a bench swap",
    )
    .await;

    let mut next = selection(SECOND_GAME, champion, bench, 4_000);
    sample(
        app,
        &client,
        "ChampSelect",
        DraftFixture {
            gameflow: Some(kiwi_flow("ChampSelect", SECOND_GAME)),
            selection: Some(next.clone()),
            current_champion: Some(champion),
            ..Default::default()
        },
    )
    .await;
    second_draft_portraits(
        &aux,
        champion,
        bench,
        true,
        "the agreeing second game enables eligible actions",
    )
    .await;

    let stale_flow = kiwi_flow("ChampSelect", FIRST_GAME);
    sample(
        app,
        &client,
        "ChampSelect",
        late_second_draft(stale_flow.clone(), champion, bench),
    )
    .await;
    second_draft_portraits(
        &aux,
        champion,
        bench,
        true,
        "confirmed second draft before its queue metadata drops",
    )
    .await;
    let mut queue_gap = late_second_draft(stale_flow, champion, bench);
    queue_gap.selection.as_mut().unwrap()["queueId"] = Value::Null;
    sample(app, &client, "ChampSelect", queue_gap).await;
    second_draft_portraits(
        &aux,
        champion,
        bench,
        false,
        "known second draft without its queue stays visible and read-only despite stale gameflow",
    )
    .await;
    late_second_draft_team(
        &aux,
        champion,
        "team portraits during the second draft's queue gap",
    )
    .await;
    assert_forged_swap_blocked(&aux, &server, bench, "the second draft's queue is missing").await;
    assert_eq!(aux.hwnd().unwrap(), hwnd);

    next["queueId"] = Value::Null;
    sample(
        app,
        &client,
        "ChampSelect",
        DraftFixture {
            selection: Some(next.clone()),
            ..Default::default()
        },
    )
    .await;
    second_draft_portraits(
        &aux,
        champion,
        bench,
        false,
        "metadata gap preserves the correct second draft's portraits without writes",
    )
    .await;

    mislabeled_queue_draft(app, &client, &aux, champion, bench).await;
    assert_eq!(aux.hwnd().unwrap(), hwnd);
    assert!(aux.is_visible().unwrap());
    check_automatic_bench_owner(app, &client, &aux, bench, champion).await;
    check_replacement_after_dodge(app, &client, &aux).await;
    check_later_drafts_after_dodge(app, &client, &aux).await;

    next["queueId"] = json!(420);
    next["gameId"] = json!(LATER_GAMES[1]);
    sample(
        app,
        &client,
        "ChampSelect",
        DraftFixture {
            gameflow: Some(flow("ChampSelect", LATER_GAMES[1], 420, "CLASSIC")),
            selection: Some(next),
            current_champion: Some(champion),
            ..Default::default()
        },
    )
    .await;
    check_renderer(
        &aux,
        STOCK_IDLE_MINI,
        "explicit non-ARAM cannot retain the prior draft",
        || {},
    )
    .await;
    assert_forged_swap_blocked(&aux, &server, bench, "explicit non-ARAM").await;
    let observed = server.scene.lock().unwrap().writes.clone();
    let accept = (
        "POST".to_owned(),
        "/lol-matchmaking/v1/ready-check/accept".to_owned(),
    );
    assert_eq!(
        observed,
        [
            accept.clone(),
            ("PATCH".to_owned(), FIRST_CARD_PICK.to_owned()),
            accept,
            ("PATCH".to_owned(), SECOND_CARD_PICK.to_owned()),
            ("POST".to_owned(), format!("{BENCH_SWAP}136")),
            ("POST".to_owned(), format!("{BENCH_SWAP}55")),
            ("POST".to_owned(), format!("{BENCH_SWAP}136")),
            ("POST".to_owned(), format!("{BENCH_SWAP}55")),
            ("POST".to_owned(), format!("{BENCH_SWAP}136")),
            ("POST".to_owned(), format!("{BENCH_SWAP}55")),
            ("PATCH".to_owned(), REPLACEMENT_CARD_PICK.to_owned()),
            ("POST".to_owned(), format!("{BENCH_SWAP}55")),
            ("POST".to_owned(), format!("{BENCH_SWAP}55")),
            ("POST".to_owned(), format!("{BENCH_SWAP}55")),
        ]
    );

    let first = clock.first().expect("actual first displayed queue reading");
    let mut previous = first.seconds;
    for reading in &clock {
        let expected = first.seconds + (reading.at_ms - first.at_ms) / 1000.0;
        assert!(
            reading.eta,
            "the displayed estimated queue time changed: {reading:?}"
        );
        assert!(
            reading.seconds >= previous,
            "displayed queue time moved backward: {previous} -> {reading:?}"
        );
        assert!((reading.seconds - expected).abs() <= 0.55,
            "displayed queue time drifted beyond half a second from the paced fixture: {reading:?}, expected {expected:.2}");
        previous = reading.seconds;
    }
    let span = clock.last().unwrap().at_ms - first.at_ms;
    assert!(
        span >= 5900.0,
        "the browser clock only observed {span:.0}ms"
    );
    let mut whole_seconds: Vec<_> = clock
        .iter()
        .map(|reading| reading.seconds.floor() as u32)
        .collect();
    whole_seconds.dedup();
    let mut previous_poll = 0;
    for (i, before_poll) in before_polls.into_iter().enumerate() {
        let expected = 11 + 2 * i as u32;
        assert!(
            clock[previous_poll..before_poll]
                .iter()
                .any(|reading| reading.seconds.floor() as u32 == expected),
            "the real caption must show {expected} seconds before the next native poll"
        );
        previous_poll = before_poll;
    }
    assert!(
        whole_seconds.starts_with(&[10, 11, 12, 13, 14, 15, 16])
            && whole_seconds
                .windows(2)
                .all(|steps| steps[1] == steps[0] + 1),
        "the actual queue caption did not skip a displayed second: {whole_seconds:?}"
    );
    assert_eq!(aux.hwnd().unwrap(), hwnd);
    println!("HKSLGT_CONSECUTIVE_KIWI_PASS: same Mini, eight manual and one automatic verified bench swaps with decoded client readback, no stale or forged writes; displayed seconds {whole_seconds:?} over {span:.0}ms");
}
