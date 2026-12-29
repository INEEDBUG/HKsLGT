//! Verify missing and out-of-order ChampSelect data through the real sampler and WebView2.

use super::{
    check_renderer, mini_client_fixture::PLAYER, reconcile_companions, set_preference,
    wait_for_close, wait_for_popup, AppHandle, ClientRuntime, Manager, MiniClient, AUX_WINDOW,
    OPGG_WINDOW, RESG_NAMESPACE,
};
use crate::client_discovery::LocalClient;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct DraftFixture {
    pub gameflow: Option<Value>,
    pub selection: Option<Value>,
    pub current_champion: Option<u32>,
    pub phase_missing: bool,
    pub profile_loading: bool,
}

fn flow(phase: &str, queue: u64, mode: &str) -> Value {
    json!({
        "phase":phase,
        "gameData":{"gameId":7812,"isCustomGame":false,"queue":{"id":queue,"gameMode":mode}}
    })
}

const VISIBLE_CHAMPION: &str = r#"
    document.querySelector('.aux-activity[data-phase="ChampSelect"]') !== null &&
    document.querySelector('.current-champion[data-champion-id="103"] img')?.naturalWidth > 1
"#;
pub(super) const STOCK_IDLE_MINI: &str = r#"
    /^(No active activities|当前没有进行中的活动)$/.test(
        document.querySelector('.aux-activity:not([data-phase]) > .items-center.justify-center > span')?.textContent.trim()
    ) &&
    !document.querySelector('.current-champion, .bench, [data-action=leave-game], .aux-draft-confirming')
"#;

pub(super) async fn check(app: &AppHandle) {
    set_preference(app, AUX_WINDOW, "enabled", true);
    set_preference(app, OPGG_WINDOW, "enabled", false);
    set_preference(app, RESG_NAMESPACE, "enabled", false);
    let server = app.state::<MiniClient>();
    let runtime = app.state::<ClientRuntime>();
    let client = Arc::new(LocalClient::fixture_at(server.port).expect("own the live TLS listener"));
    let previous_phase = {
        let mut scene = server.scene.lock().unwrap();
        std::mem::replace(&mut scene.phase, "Lobby")
    };
    runtime.sample_fixture(app, &client).await;
    let aux = wait_for_popup(app, "aux", || {}).await;
    let window = aux.hwnd().unwrap();
    check_renderer(
        &aux,
        r#"document.querySelector('.aux-activity[data-phase="Lobby"]') !== null"#,
        "already-visible Mini during Lobby",
        || {},
    )
    .await;

    let writes = server.scene.lock().unwrap().writes.len();
    let yasuo = json!({
        "queueId":2400,"gameId":7812,"localPlayerCellId":0,
        "isCustomGame":false,"isSpectating":false,
        "myTeam":[{"cellId":1,"puuid":"fixture-ally","championId":55},
                  {"cellId":0,"puuid":PLAYER,"championId":157}],
        "benchEnabled":true,"benchChampions":[{"championId":22}],
        "timer":{"phase":"FINALIZATION","isInfinite":false,"adjustedTimeLeftInPhase":15710}
    });
    for (phase, flow_phase, phase_missing, profile_loading, current_champion) in [
        ("ReadyCheck", "ChampSelect", false, false, 157),
        ("ChampSelect", "ChampSelect", true, false, 157),
        ("ReadyCheck", "ReadyCheck", true, false, 157),
        ("ChampSelect", "ChampSelect", false, true, 0),
    ] {
        {
            let mut scene = server.scene.lock().unwrap();
            scene.phase = phase;
            scene.partial_kiwi = Some(DraftFixture {
                gameflow:Some(flow(flow_phase,2400,"KIWI")), selection:Some(yasuo.clone()),
                current_champion:Some(current_champion), phase_missing, profile_loading,
            });
        }
        runtime.sample_fixture(app, &client).await;
        let (_, state) = runtime.fields(crate::lcu::aux_activity::NAMESPACE, "state")
            .expect("read the current synthetic draft").expect("Mini state present");
        assert_eq!(state["view"]["phase"],"ChampSelect", "phase={phase}, missing={phase_missing}, loading={profile_loading}");
        assert_eq!(state["view"]["selectionActionable"],false);
        assert_eq!(state["view"]["timerPhase"], "FINALIZATION");
        check_renderer(&aux, r#"
            document.querySelector('.aux-activity[data-phase="ChampSelect"] .current-champion[data-champion-id="157"] img')?.naturalWidth > 1 &&
            document.querySelector('.bench [data-champion-id="22"][aria-disabled="true"] img')?.naturalWidth > 1 &&
            !document.querySelector('.aux-draft-timer, .aux-draft-waiting') &&
            document.querySelector('[data-action="leave-game"]')?.disabled === true"#,
            "live Yasuo and read-only bench in the original Mini layout", || {}).await;
        assert_eq!(aux.hwnd().unwrap(), window);
    }
    {
        let mut unknown = yasuo;
        unknown.as_object_mut().unwrap().remove("queueId");
        server.scene.lock().unwrap().partial_kiwi = Some(DraftFixture {
            selection:Some(unknown), current_champion:Some(157), profile_loading:true, ..Default::default()
        });
    }
    runtime.sample_fixture(app, &client).await;
    check_renderer(
        &aux,
        STOCK_IDLE_MINI,
        "an unclassified draft shows the original idle placeholder and clears prior KIWI data",
        || {},
    )
    .await;

    // The login response recovers while both queue sources are still missing.
    // Retain only the confirmed mode and show the new picks from this session.
    let recovered = json!({
        "gameId":7812, "localPlayerCellId":0, "isSpectating":false, "isCustomGame":false,
        "myTeam":[{"cellId":0,"puuid":PLAYER,"championId":77}],
        "benchEnabled":true,"benchChampions":[{"championId":268}],
        "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":1980}
    });
    {
        let mut scene = server.scene.lock().unwrap();
        scene.phase = "ChampSelect";
        scene.partial_kiwi = Some(DraftFixture {
            selection: Some(recovered), current_champion: Some(77), ..Default::default()
        });
    }
    runtime.sample_fixture(app, &client).await;
    check_renderer(&aux, r#"
        document.querySelector('.aux-activity[data-phase="ChampSelect"] .current-champion[data-champion-id="77"] img')?.naturalWidth > 1 &&
        document.querySelector('.bench [data-champion-id="268"][aria-disabled="true"] img')?.naturalWidth > 1 &&
        !document.querySelector('.aux-draft-timer, .aux-draft-waiting') &&
        document.querySelector('[data-action="leave-game"]')?.disabled === true &&
        !document.querySelector('.aux-draft-confirming')
    "#, "same draft recovers after a gap with the latest picks", || {}).await;
    assert_eq!(aux.hwnd().unwrap(), window);
    assert_eq!(server.scene.lock().unwrap().writes.len(), writes);

    let mut selection = json!({
        "queueId":2400, "gameId":7812, "isSpectating":false, "isCustomGame":false,
        "benchChampions":[{"championId":22}],
        "myTeam":[{"cellId":1,"championId":55}],
        "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":20110}
    });
    {
        let mut scene = server.scene.lock().unwrap();
        scene.phase = "ChampSelect";
        scene.partial_kiwi = Some(DraftFixture {
            gameflow: Some(flow("ReadyCheck", 450, "ARAM")),
            selection: Some(selection.clone()),
            current_champion: Some(103),
            ..Default::default()
        });
    }
    runtime.sample_fixture(app, &client).await;
    let (revision, state) = runtime
        .fields(crate::lcu::aux_activity::NAMESPACE, "state")
        .expect("read the real Mini state provider")
        .expect("Mini state namespace must exist");
    let view = &state["view"];
    println!(
        "HKSLGT_PARTIAL_KIWI_STATE: revision={revision} phase={} mode={} champion={} bench_size={} actionable={}",
        view["phase"], view["gameMode"], view["championId"],
        view["bench"].as_array().map_or(0, Vec::len), view["selectionActionable"],
    );
    assert_eq!(view["phase"], "ChampSelect");
    assert_eq!(view["gameMode"], "KIWI");
    assert_eq!(view["championId"], 103);
    assert_eq!(view["bench"], json!([22]));
    assert_eq!(view["selectionActionable"], false);
    reconcile_companions(app);
    check_renderer(
        &aux,
        VISIBLE_CHAMPION,
        "selected Ahri before synchronized gameflow/local cell",
        || {},
    )
    .await;
    check_renderer(
        &aux,
        r#"document.querySelector('.bench [data-champion-id="22"][aria-disabled="true"] img')?.naturalWidth > 1 &&
           !document.querySelector('.bench [data-champion-id="55"]') &&
           !document.querySelector('.aux-draft-waiting') &&
           document.querySelector('[data-action="leave-game"]')?.disabled === true"#,
        "real bench shown without exposing an ally or enabling any write", || {},
    ).await;
    aux.eval("document.querySelector('.mini-bench-header .reference-entry')?.click()")
        .unwrap();
    // This test window may stay in the background. Check the keyboard target
    // inside its document without forcing the user's foreground window to change.
    check_renderer(
        &aux,
        r#"document.activeElement?.matches('.reference-dialog:modal .reference-search') === true &&
           (!document.hasFocus() || document.activeElement.matches(':focus')) &&
           document.querySelector('.reference-dialog [data-reference-favorite="103"]') !== null &&
           document.querySelector('.reference-dialog [data-reference-favorite="22"]') !== null &&
           !document.querySelector('.reference-dialog [data-reference-favorite="55"]')"#,
        "champion info includes only the player and valid bench, with search as keyboard target",
        || {},
    )
    .await;
    assert_eq!(server.scene.lock().unwrap().writes.len(), writes);
    aux.eval(r#"
        window.__TAURI__.core.invoke('league_call', {
            namespace: 'aux-activity-main', method: 'swapBenchChampion', args: [22]
        }).then(result => {
            document.documentElement.dataset.kiwiPartialWrite = result.success === false ? 'blocked' : 'unexpected'
        })
    "#).unwrap();
    check_renderer(
        &aux,
        "document.documentElement.dataset.kiwiPartialWrite === 'blocked'",
        "native IPC rejects an attempted write from the read-only draft",
        || {},
    )
    .await;
    assert_eq!(server.scene.lock().unwrap().writes.len(), writes);

    server.scene.lock().unwrap().partial_kiwi = Some(DraftFixture {
        gameflow: Some(flow("ChampSelect", 2400, "KIWI")),
        selection: None,
        current_champion: Some(103),
        ..Default::default()
    });
    runtime.sample_fixture(app, &client).await;
    check_renderer(
        &aux,
        &format!(
            r#"({VISIBLE_CHAMPION}) && !document.querySelector('.bench') &&
               !document.querySelector('.reference-dialog [data-reference-favorite="22"]')"#
        ),
        "known KIWI and real champion survive a missing selection endpoint without fake bench data",
        || {},
    )
    .await;

    aux.eval(
        "document.querySelector('.reference-dialog[open] .reference-heading button')?.click()",
    )
    .unwrap();
    check_renderer(
        &aux,
        "!document.querySelector('.reference-dialog[open]')",
        "champion info dismisses without a selection action",
        || {},
    )
    .await;
    assert_eq!(server.scene.lock().unwrap().writes.len(), writes);

    selection["localPlayerCellId"] = json!(2);
    selection["myTeam"] = json!([{"cellId":2,"puuid":PLAYER,"championId":103}]);
    selection["benchEnabled"] = json!(true);
    server
        .scene
        .lock()
        .unwrap()
        .partial_kiwi
        .as_mut()
        .unwrap()
        .selection = Some(selection.clone());
    runtime.sample_fixture(app, &client).await;
    check_renderer(
        &aux,
        &format!(r#"({VISIBLE_CHAMPION}) &&
                 document.querySelector('.bench [data-champion-id="22"][aria-disabled="false"]') !== null &&
                 document.querySelector('.aux-draft-waiting') === null"#),
        "recovered verified KIWI data updates the existing draft and re-enables eligible input", || {},
    ).await;
    assert_eq!(aux.hwnd().unwrap(), window);

    let mut gap = selection.clone();
    gap["queueId"] = Value::Null;
    gap["myTeam"][0]["championId"] = json!(157);
    gap["benchChampions"] = json!([{"championId":44}]);
    server.scene.lock().unwrap().partial_kiwi = Some(DraftFixture {
        gameflow:None, selection:Some(gap), current_champion:Some(157), ..Default::default()
    });
    runtime.sample_fixture(app, &client).await;
    check_renderer(&aux, r#"
        document.querySelector('.current-champion[data-champion-id="157"] img')?.naturalWidth > 1 &&
        document.querySelector('.bench [data-champion-id="44"][aria-disabled="true"] img')?.naturalWidth > 1 &&
        !document.querySelector('.current-champion[data-champion-id="103"], .bench [data-champion-id="22"]')"#,
        "same game and player recover only the mode; fresh picks replace the old roster", || {}).await;

    // A contradictory queue, game or account must forget the prior mode
    // before the next incomplete sample can try to reuse it.
    let mut wrong_queue = selection.clone();
    wrong_queue["queueId"] = json!(420);
    let mut wrong_game = selection.clone();
    wrong_game["gameId"] = json!(7813);
    let mut wrong_player = selection.clone();
    wrong_player["myTeam"][0]["puuid"] = json!("fixture-other-account");
    for conflict in [wrong_queue, wrong_game, wrong_player] {
        server.scene.lock().unwrap().partial_kiwi = Some(DraftFixture {
            gameflow: Some(flow("ChampSelect",2400,"KIWI")),
            selection: Some(selection.clone()), current_champion: Some(103), ..Default::default()
        });
        runtime.sample_fixture(app, &client).await;
        check_renderer(&aux, VISIBLE_CHAMPION, "verified KIWI before a conflicting sample", || {}).await;
        server.scene.lock().unwrap().partial_kiwi = Some(DraftFixture {
            gameflow: Some(flow("ChampSelect",2400,"KIWI")),
            selection: Some(conflict), current_champion: Some(103), ..Default::default()
        });
        runtime.sample_fixture(app, &client).await;
        check_renderer(&aux, STOCK_IDLE_MINI, "the conflicting sample clears the draft", || {}).await;
        let mut incomplete = selection.clone();
        incomplete["queueId"] = Value::Null;
        incomplete["myTeam"][0]["puuid"] = Value::Null;
        server.scene.lock().unwrap().partial_kiwi = Some(DraftFixture {
            selection: Some(incomplete), current_champion: Some(103), ..Default::default()
        });
        runtime.sample_fixture(app, &client).await;
        check_renderer(&aux, STOCK_IDLE_MINI, "a missing queue cannot resurrect a rejected draft", || {}).await;
    }

    selection["gameId"] = json!(7813);
    server.scene.lock().unwrap().partial_kiwi = Some(DraftFixture {
        gameflow:Some(flow("ChampSelect",2400,"KIWI")), selection:Some(selection.clone()),
        current_champion:Some(103), ..Default::default()
    });
    runtime.sample_fixture(app, &client).await;
    check_renderer(
        &aux,
        STOCK_IDLE_MINI,
        "clears data on a conflicting game ID",
        || {},
    )
    .await;

    server
        .scene
        .lock()
        .unwrap()
        .partial_kiwi
        .as_mut()
        .unwrap()
        .gameflow = Some(flow("ChampSelect", 420, "CLASSIC"));
    runtime.sample_fixture(app, &client).await;
    check_renderer(
        &aux,
        STOCK_IDLE_MINI,
        "stale KIWI should not survive a known CLASSIC draft",
        || {},
    )
    .await;

    selection["gameId"] = json!(7812);
    server.scene.lock().unwrap().partial_kiwi = Some(DraftFixture {
        gameflow: Some(flow("ChampSelect", 2400, "KIWI")),
        selection: Some(selection),
        current_champion: Some(103),
        ..Default::default()
    });
    runtime.sample_fixture(app, &client).await;
    check_renderer(
        &aux,
        VISIBLE_CHAMPION,
        "current KIWI before disconnect",
        || {},
    )
    .await;
    runtime
        .select(app, None)
        .expect("disconnect only the owned fixture");
    check_renderer(
        &aux,
        STOCK_IDLE_MINI,
        "disconnect clears the rendered game and roster",
        || {},
    )
    .await;
    reconcile_companions(app);
    wait_for_close(app, "aux", || {}).await;
    {
        let mut scene = server.scene.lock().unwrap();
        assert_eq!(scene.writes.len(), writes);
        scene.partial_kiwi = None;
        scene.phase = previous_phase;
    }
    println!("Win32/WebView2 KIWI: preserved the real visible draft over an out-of-order gameflow and missing roster, blocked partial writes, and cleared changed/disconnected drafts");
}
