use crate::{
    client_launchers::{self, Launcher},
    client_runtime::{client_from_view, monitor, ClientRuntime, NoteCard, CLIENT},
    lcu::{game_art::GameArtPath, player_tab_read::PlayerTabRead},
    opgg_window::{self, OpggPreferences, OpggWindow},
    profile::DesktopProfile,
    resg_window::{self, ResgAction, ResgWindow},
    windows_tools::{terminate_foreground_game, GameClientHotkey},
};
use maxgamestudio_league_core::{
    profile_database::PROFILE_DB_VERSION,
    resg::RESG_NAMESPACE,
    shell_preferences::{ShellPreference, APP_COMMON, MAIN_WINDOW},
};
use serde_json::{json, Map, Value};
use std::{
    io,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_opener::OpenerExt;

#[path = "aux_window.rs"]
pub(crate) mod aux_window;

#[path = "bootstrap.rs"]
mod bootstrap;

#[path = "webview_activity.rs"]
mod webview_activity;
pub(crate) use webview_activity::{main_visible, set_in_game};

#[cfg(test)]
#[path = "companion_window_smoke.rs"]
mod companion_window_smoke;

#[path = "updater.rs"]
mod updater;

#[path = "notice.rs"]
mod notice;

use aux_window::AuxWindow;
use bootstrap::{AUTO_SELECT, AUX_WINDOW, OPGG_WINDOW};

const SYNC_NAMESPACE: &str = "mobx-utils-main";
const LOCAL_WINDOWS: [&str; 3] = ["main", "aux", "opgg"];
const GAME_ART_SCHEME: &str = "league-art";
const GAME_CLIENT: &str = "game-client-main";

struct GameTools {
    hotkey: Option<GameClientHotkey>,
    startup_error: Mutex<Option<String>>,
}

fn serve_game_art(
    context: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    use tauri::http::{Method, Response, StatusCode};
    let allowed = LOCAL_WINDOWS.contains(&context.webview_label())
        && request.method() == Method::GET
        && request.uri().query().is_none();
    let path = allowed
        .then(|| GameArtPath::parse(request.uri().path()))
        .flatten();
    let Some(path) = path else {
        responder.respond(
            Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Vec::new())
                .expect("valid HTTP response"),
        );
        return;
    };
    let app = context.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        let runtime = app.state::<ClientRuntime>();
        let result = runtime.game_art(&path).await;
        let builder = Response::builder()
            .header("Access-Control-Allow-Origin", "http://tauri.localhost")
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff");
        let response = if let Some(art) = result {
            builder
                .header("Content-Type", art.content_type)
                .body(art.body)
        } else {
            builder.status(StatusCode::NOT_FOUND).body(Vec::new())
        };
        responder.respond(response.expect("valid game image HTTP response"));
    });
}

#[derive(Default)]
struct SettingsRevision(AtomicU64);

impl SettingsRevision {
    // Both operations run while holding the profile database lock.
    fn current(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed) + 1
    }
}

fn saved_close_action(profile: &DesktopProfile) -> Result<&'static str, String> {
    let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
    let saved = ShellPreference::CloseAction
        .read(&db, profile.system_locale)
        .map_err(|error| error.to_string())?;
    Ok(match saved.as_str() {
        Some("minimize-to-tray") => "minimize-to-tray",
        Some("quit") => "quit",
        _ => "ask",
    })
}

fn show_main(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("main") {
        window.show()?;
        window.unminimize()?;
        webview_activity::sync(&window, Some(true));
        window.set_focus()?;
        publish_window_property(&window, "show", json!(true))?;
    }
    Ok(())
}

fn hide_window(window: &WebviewWindow) -> tauri::Result<()> {
    window.hide()?;
    webview_activity::sync(window, Some(false));
    publish_window_property(window, "show", json!(false))
}

pub(crate) fn emit(
    window: &WebviewWindow,
    namespace: &str,
    event_name: &str,
    args: Value,
) -> tauri::Result<()> {
    window.emit_to(
        window.label(),
        "league-ipc-event",
        json!({ "namespace": namespace, "eventName": event_name, "args": args }),
    )
}

fn publish_window_property(window: &WebviewWindow, key: &str, value: Value) -> tauri::Result<()> {
    let namespace = match window.label() {
        "main" => MAIN_WINDOW,
        "aux" => AUX_WINDOW,
        "opgg" => OPGG_WINDOW,
        _ => return Ok(()),
    };
    let event = format!("update-state-prop/{namespace}:state");
    let args = json!([key, value, {"action":"update","raw":false}]);
    for label in LOCAL_WINDOWS {
        if let Some(target) = window.app_handle().get_webview_window(label) {
            emit(&target, SYNC_NAMESPACE, &event, args.clone())?;
        }
    }
    Ok(())
}

fn window_status(window: &WebviewWindow) -> tauri::Result<&'static str> {
    if window.is_minimized()? {
        Ok("minimized")
    } else if window.is_maximized()? {
        Ok("maximized")
    } else {
        Ok("normal")
    }
}

fn close_main(window: &WebviewWindow, action: &str) -> Result<(), String> {
    let result = match action {
        "minimize-to-tray" => hide_window(window),
        "ask" => show_main(window.app_handle())
            .and_then(|()| emit(window, MAIN_WINDOW, "close-asking", json!([]))),
        "quit" => {
            window.app_handle().exit(0);
            Ok(())
        }
        _ => return Err("无效的关闭方式。".into()),
    };
    result.map_err(|error| error.to_string())
}

fn field(value: Value) -> Value {
    json!({ "value": value, "config": { "raw": false } })
}

fn response(result: Result<Value, impl std::fmt::Display>) -> Value {
    match result {
        Ok(data) => json!({"success":true,"data":data}),
        Err(error) => json!({"success":false,"error":{"message":error.to_string()}}),
    }
}

fn write_game_shortcut(app: &AppHandle, key: &str, value: &Value) -> Result<Value, String> {
    let tools = app
        .try_state::<GameTools>()
        .ok_or("Windows 快捷键未能初始化。")?;
    let hotkey = tools.hotkey.as_ref().ok_or("Windows 快捷键未能初始化。")?;
    let profile = app.state::<DesktopProfile>();
    let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
    let old = bootstrap::initial_state(&db, GAME_CLIENT, "settings")
        .map_err(|error| error.to_string())?
        .expect("known game client settings");
    let old_enabled = old["terminateGameClientWithShortcut"] == true;
    let old_shortcut = old["terminateShortcut"].as_str();
    let (shortcut, enabled) = match key {
        "terminateGameClientWithShortcut" => (
            old_shortcut,
            value.as_bool().ok_or("无效的游戏快捷键设置。")?,
        ),
        "terminateShortcut" => {
            if !value.is_null() && !value.is_string() {
                return Err("无效的快捷键组合。".into());
            }
            if old_enabled && value.is_null() {
                return Err("请先关闭结束游戏快捷键，再清除组合。".into());
            }
            (value.as_str(), old_enabled)
        }
        _ => return Err("未知的游戏快捷键设置。".into()),
    };
    if enabled && shortcut.is_none() {
        return Err("请先选择结束游戏快捷键。".into());
    }
    if let ("terminateShortcut", Some(shortcut)) = (key, shortcut) {
        GameClientHotkey::validate(shortcut)?;
    }
    hotkey.replace(shortcut, enabled)?;
    let saved = bootstrap::backend_pref(GAME_CLIENT, key)
        .expect("known game client preference")
        .write(&db, value);
    if let Err(error) = saved {
        if hotkey.replace(old_shortcut, old_enabled).is_err() {
            let _ = hotkey.replace(None, false);
        }
        return Err(error.to_string());
    }
    let revision = app.state::<SettingsRevision>().next();
    drop(db);
    if let Ok(mut startup_error) = tools.startup_error.lock() {
        *startup_error = None;
    }
    settings_changed(app, GAME_CLIENT, key, value, revision).map_err(|error| error.to_string())?;
    Ok(Value::Null)
}

async fn set_game_shortcut(app: &AppHandle, key: String, value: Value) -> Result<Value, String> {
    let (reply, receive) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let result = write_game_shortcut(&handle, &key, &value);
        let _ = reply.send(result);
    })
    .map_err(|_| "Windows 快捷键暂时不可用。")?;
    receive.await.map_err(|_| "无法更新 Windows 快捷键。")?
}

async fn update_call(
    window: &WebviewWindow,
    client: &ClientRuntime,
    method: &str,
    args: &[Value],
) -> Result<Value, String> {
    let updater = window.state::<updater::LeagueUpdater>();
    let download_directory = || {
        window
            .app_handle()
            .path()
            .download_dir()
            .map_err(|_| "无法访问系统下载目录。".to_owned())
    };
    match (method, args) {
        ("check", []) => {
            let installed = window.app_handle().package_info().version.to_string();
            let check = updater
                .check(&installed)
                .await
                .map_err(|error| error.to_string())?;
            Ok(json!(check))
        }
        (
            method @ ("installUpdate" | "installAutomaticUpdate"),
            [Value::String(version), Value::Bool(cleanup)],
        ) => {
            let directory = download_directory()?;
            let outcome = if method == "installAutomaticUpdate" {
                updater
                    .install_automatic(version, &directory, *cleanup, client)
                    .await
                    .map_err(|error| error.to_string())?
            } else {
                updater
                    .install(version, &directory, *cleanup)
                    .await
                    .map_err(|error| error.to_string())?;
                updater::InstallOutcome::Started
            };
            Ok(finish_update(outcome, || window.app_handle().exit(0)))
        }
        ("prepareUpdate", [Value::String(version)]) => {
            updater
                .prepare(version, &download_directory()?)
                .await
                .map_err(|error| error.to_string())?;
            Ok(Value::Null)
        }
        ("openDownload", [Value::String(version)]) => {
            let path = updater
                .download(version, &download_directory()?)
                .await
                .map_err(|error| error.to_string())?;
            window
                .opener()
                .reveal_item_in_dir(path)
                .map_err(|_| "League 安装包已保存，但无法打开文件所在目录。".to_owned())?;
            Ok(Value::Null)
        }
        _ => Err("无效的 League 更新操作。".into()),
    }
}

fn finish_update(outcome: updater::InstallOutcome, exit: impl FnOnce()) -> Value {
    match outcome {
        updater::InstallOutcome::Started => {
            // The validated installer waits for this process to exit before replacing files.
            exit();
            Value::Null
        }
        updater::InstallOutcome::Deferred => json!({ "deferred": true }),
        updater::InstallOutcome::Interrupted => json!({ "interrupted": true }),
    }
}

fn state_fields(fields: Value, revision: Option<u64>) -> Value {
    let Value::Object(fields) = fields else {
        unreachable!("renderer state is a JSON object");
    };
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| {
                let mut field = field(value);
                if let Some(revision) = revision {
                    field["config"]["revision"] = json!(revision);
                }
                (key, field)
            })
            .collect(),
    )
}

fn settings_changed(
    app: &AppHandle,
    namespace: &str,
    key: &str,
    value: &Value,
    revision: u64,
) -> tauri::Result<()> {
    let event = format!("update-state-prop/{namespace}:settings");
    let args = json!([key, value, {"action":"update","raw":false,"revision":revision}]);
    for label in LOCAL_WINDOWS {
        if let Some(target) = app.get_webview_window(label) {
            emit(&target, SYNC_NAMESPACE, &event, args.clone())?;
        }
    }
    Ok(())
}

fn window_label(namespace: &str) -> Option<&'static str> {
    match namespace {
        MAIN_WINDOW => Some("main"),
        AUX_WINDOW => Some("aux"),
        OPGG_WINDOW => Some("opgg"),
        _ => None,
    }
}

fn window_state(app: &AppHandle, label: &str) -> tauri::Result<Value> {
    let Some(window) = app.get_webview_window(label) else {
        return Ok(
            json!({"status":"normal","focus":"blurred","show":false,"ready":false,"trackedBounds":null}),
        );
    };
    Ok(json!({
        "status":window_status(&window)?,
        "focus":if window.is_focused()? { "focused" } else { "blurred" },
        "show":window.is_visible()?,
        "ready":true,
    }))
}

fn bundled_navigation(url: &tauri::Url) -> bool {
    url.port().is_none()
        && matches!(
            (url.scheme(), url.host_str()),
            ("tauri", Some("localhost")) | ("http", Some("tauri.localhost"))
        )
}

pub(crate) fn show_opgg_companion(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    show_companion(app, OPGG_WINDOW, true)
}

pub(crate) fn close_opgg_companion(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("opgg") {
        window.destroy()?;
        publish_window_property(&window, "show", json!(false))?;
        publish_window_property(&window, "ready", json!(false))?;
    }
    Ok(())
}

pub(crate) fn show_companion(
    app: &AppHandle,
    namespace: &str,
    inactive: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let opgg_draft = if namespace == OPGG_WINDOW {
        Some(
            app.state::<OpggWindow>()
                .target(app)
                .ok_or("请先开启 OP.GG 并进入大乱斗选人。")?
                .scope,
        )
    } else {
        None
    };
    let (label, entry, title, width, height, min_height) = match namespace {
        AUX_WINDOW => ("aux", "aux-window.html", "小型辅助面板", 340., 420., 420.),
        OPGG_WINDOW => ("opgg", "opgg-window.html", "OP.GG", 530., 720., 530.),
        _ => return Err("未知的辅助窗口。".into()),
    };
    let profile = app.state::<DesktopProfile>();
    let (enabled, pinned) = {
        let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
        let preferences = bootstrap::initial_state(&db, namespace, "settings")
            .map_err(|error| error.to_string())?
            .ok_or("辅助窗口设置不可用。")?;
        (
            preferences["enabled"] == true,
            preferences["pinned"] == true,
        )
    };
    if !enabled {
        return Err("该辅助窗口已关闭。".into());
    }
    let target = if let Some(target) = app.get_webview_window(label) {
        target
    } else {
        let created = WebviewWindowBuilder::new(app, label, WebviewUrl::App(entry.into()))
            .data_directory(profile.webview_directory()?)
            .title(title)
            .inner_size(width, height)
            .min_inner_size(width, min_height)
            .decorations(false)
            .always_on_top(pinned)
            .visible(false)
            .focused(!inactive)
            .on_navigation(bundled_navigation)
            .build();
        match created {
            Ok(window) => window,
            Err(error) => app.get_webview_window(label).ok_or(error)?,
        }
    };
    // A setting can change while WebView2 is creating the window.
    let enabled = {
        let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
        bootstrap::backend_pref(namespace, "enabled")
            .expect("known companion preference")
            .read(&db)
            .map_err(|error| error.to_string())?
            == true
    };
    if !enabled {
        if opgg_draft.is_some() {
            let _ = close_opgg_companion(app);
        }
        return Err("该辅助窗口已关闭。".into());
    }
    if let Some(expected) = opgg_draft {
        let opgg = app.state::<OpggWindow>();
        match opgg.target(app) {
            Some(current) if current.scope == expected => {}
            Some(_) => return Err("当前大乱斗选人已变更。".into()),
            None => {
                // Cold WebView2 creation can outlast the snapshot's freshness window.
                // Keep the new window hidden until the monitor refreshes or closes it.
                return Err("大乱斗选人数据需要刷新。".into());
            }
        }
    }
    target.show()?;
    webview_activity::sync(&target, Some(true));
    if let Some(scope) = opgg_draft {
        app.state::<OpggWindow>().mark_shown(scope);
    } else if !inactive {
        let observation = app.state::<ClientRuntime>().aux_observation();
        app.state::<AuxWindow>().mark_manual_show(observation);
    }
    if !inactive {
        target.unminimize()?;
        target.set_focus()?;
    }
    publish_window_property(&target, "ready", json!(true))?;
    publish_window_property(&target, "show", json!(true))?;
    Ok(())
}

#[tauri::command]
async fn league_call(
    window: WebviewWindow,
    profile: State<'_, DesktopProfile>,
    client: State<'_, ClientRuntime>,
    revision: State<'_, SettingsRevision>,
    namespace: String,
    method: String,
    args: Vec<Value>,
) -> Result<Value, String> {
    if !LOCAL_WINDOWS.contains(&window.label()) {
        return Err("此窗口无法调用工具箱。".into());
    }
    if namespace == notice::NAMESPACE {
        let notices = window.app_handle().state::<notice::LeagueNotices>();
        let snapshot = notices.call(window.label(), &method, &args).await?;
        return Ok(json!({"success":true,"data":snapshot}));
    }
    if namespace == updater::NAMESPACE {
        if window.label() != "main" {
            return Err("只能从主窗检查 League 更新。".into());
        }
        return Ok(response(
            update_call(&window, &client, &method, &args).await,
        ));
    }
    if namespace == crate::lcu::aux_activity::NAMESPACE {
        if window.label() != "aux" {
            return Err("大乱斗面板操作只能从辅助窗执行。".into());
        }
        return Ok(response(
            client
                .aux_action(&window.app_handle(), &method, &args)
                .await,
        ));
    }
    if namespace == "league-live-main" {
        if window.label() != "main" || !window.is_visible().unwrap_or(false)
            || window.is_minimized().unwrap_or(true)
        {
            return Err("请在主窗对局页查看。".into());
        }
        let game = args.first().and_then(Value::as_u64).filter(|n| *n > 0)
            .ok_or("缺少对局编号。")?;
        if method == "readBoard" && args.len() == 1 {
            return Ok(response(client.read_live_board(game).await));
        }
        let tickets = args.last().and_then(Value::as_array)
            .filter(|items| items.len() <= 20)
            .and_then(|items| items.iter().map(Value::as_u64).collect::<Option<Vec<_>>>())
            .ok_or("对局战绩引用无效。")?;
        return Ok(response(match (method.as_str(), args.as_slice()) {
            ("saveNote", [_, ticket, note, _]) => {
                let ticket = ticket.as_u64().filter(|id| tickets.contains(id)).ok_or("玩家引用已失效。")?;
                client.save_note(&profile, NoteCard::Live { game, ticket }, note).await
            }
            ("readDetail", [_, ticket, index, _]) => {
                let ticket = ticket.as_u64().filter(|id| tickets.contains(id)).ok_or("战绩引用已失效。")?;
                let index = index.as_u64().filter(|n| *n < 50).ok_or("无效战绩位置。")?;
                client.read_live_detail(game, ticket, index as usize, &tickets).await
            }
            ("readPlayer", [_, side, slot, id, _]) => {
                let side = side.as_u64().filter(|n| *n < 2).ok_or("无效队伍。")?;
                let slot = slot.as_u64().filter(|n| *n < 10).ok_or("无效位置。")?;
                let champion = id.as_u64().filter(|n| (1..100_000).contains(n)).ok_or("缺少英雄编号。")?;
                client.read_live_player(game, side as usize, slot as usize, champion as u32, &tickets).await
                    .map(|mut data| {
                        if let Some(ticket) = data["ticket"].as_u64() {
                            client.attach_note(&profile, NoteCard::Live { game, ticket }, &mut data);
                        }
                        data
                    })
            }
            ("readSelf", [_, id, _]) => {
                let champion = id.as_u64().and_then(|n| u32::try_from(n).ok())
                    .filter(|n| (1..100_000).contains(n)).ok_or("缺少英雄编号。")?;
                client.read_live_self(game, champion, &tickets).await
            }
            _ => return Err("无效的对局请求。".into()),
        }));
    }
    if namespace == "player-search-main" && method == "saveNote" && window.label() == "main" {
        let [ticket, note] = args.as_slice() else {
            return Err("无效的备注请求。".into());
        };
        let ticket = ticket.as_u64().ok_or("缺少玩家查询记录。")?;
        if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(true) {
            return Err("请在主窗编辑玩家备注。".into());
        }
        return Ok(response(client.save_note(&profile, NoteCard::Search(ticket), note).await));
    }
    if namespace == "player-search-main" && method == "lookup" && window.label() == "main" {
        let [shard, input] = args.as_slice() else {
            return Err("缺少玩家查询条件。".into());
        };
        let shard = shard.as_str().ok_or("缺少区服。")?;
        let input = input.as_str().ok_or("缺少玩家名称和标签。")?;
        return Ok(response(client.lookup_player(shard, input).await.map(|mut data| {
            if let Some(ticket) = data["noteTicket"].as_u64() {
                client.attach_note(&profile, NoteCard::Search(ticket), &mut data);
            }
            data
        })));
    }
    if namespace == "player-history-main" && method == "read" && window.label() == "main" {
        let [path, params] = args.as_slice() else {
            return Err("无效的战绩读取请求。".into());
        };
        let Some(request) = path
            .as_str()
            .and_then(|path| PlayerTabRead::parse(path, params))
        else {
            return Ok(response(Err("此客户端操作暂不可用。")));
        };
        return Ok(response(client.read_player_tab(window.app_handle(), request).await));
    }
    if namespace == CLIENT && method == "fixWindowMethodA" && window.label() == "main" {
        let [options] = args.as_slice() else {
            return Err("缺少客户端窗口尺寸。".into());
        };
        let dimension = |key: &str| {
            options[key]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .ok_or("请输入有效的窗口尺寸。")
        };
        let result = client
            .resize_client_window(dimension("baseWidth")?, dimension("baseHeight")?)
            .await
            .map(|()| Value::Null);
        return Ok(response(result));
    }
    if namespace == "setting-factory-main"
        && method == "set"
        && args.first().and_then(Value::as_str) == Some(GAME_CLIENT)
    {
        let [_, key, value] = args.as_slice() else {
            return Err("缺少游戏快捷键设置。".into());
        };
        if window.label() != "main" {
            return Err("只能从主窗修改游戏快捷键。".into());
        }
        let key = key.as_str().ok_or("缺少设置名称。")?;
        return Ok(response(
            set_game_shortcut(window.app_handle(), key.to_owned(), value.clone()).await,
        ));
    }
    if namespace == SYNC_NAMESPACE
        && method == "subscribeAndGetInitialState"
        && matches!(
            args.as_slice(),
            [namespace, name] if namespace.as_str() == Some(client_launchers::NAMESPACE)
                && name.as_str() == Some("state")
        )
    {
        let state = tauri::async_runtime::spawn_blocking(client_launchers::state)
            .await
            .map_err(|error| error.to_string())?;
        return Ok(response(Ok::<_, io::Error>(state_fields(state, None))));
    }
    if namespace == client_launchers::NAMESPACE {
        if window.label() != "main" || !args.is_empty() {
            return Err("无效的客户端启动请求。".into());
        }
        let launcher = Launcher::from_method(&method).ok_or("未知的客户端启动方式。")?;
        let result = tauri::async_runtime::spawn_blocking(move || launcher.launch())
            .await
            .map_err(|error| error.to_string())?;
        return Ok(response(result));
    }
    let app = window.app_handle();
    let invoke = || -> Result<Value, Box<dyn std::error::Error>> {
        match (namespace.as_str(), method.as_str()) {
            (APP_COMMON, "getVersion") => Ok(json!(app.package_info().version.to_string())),
            ("windows-tools-main", "capabilities") if window.label() == "main" => {
                let tools = app.try_state::<GameTools>();
                Ok(json!({
                    "gameHotkey": tools.as_ref().is_some_and(|tools| tools.hotkey.is_some()),
                    "gameHotkeyError": tools.as_ref().and_then(|tools| tools.startup_error.lock().ok()?.clone()),
                    "resize": true,
                }))
            }
            (APP_COMMON, "openUserDataDir") => {
                window
                    .opener()
                    .open_path(profile.directory.to_string_lossy(), None::<String>)?;
                Ok(Value::Null)
            }
            (APP_COMMON, "exit") => {
                window.app_handle().exit(0);
                Ok(Value::Null)
            }
            (CLIENT, "connect" | "disconnect") if window.label() == "main" => {
                let selection = if method == "connect" {
                    Some(
                        args.first()
                            .and_then(client_from_view)
                            .ok_or("无效的客户端进程。")?,
                    )
                } else {
                    None
                };
                client.select(window.app_handle(), selection)?;
                Ok(Value::Null)
            }
            (crate::room_flow::NAMESPACE, "watchFriends") if window.label()=="main" && args.len()==1 => {
                client.watch_friends(app,args[0].as_bool().ok_or("无效的好友订阅。")?)?;
                Ok(Value::Null)
            }
            (crate::room_flow::NAMESPACE, "setFriendsToBeInvited") if window.label()=="main" && args.len()==1 => {
                let players=serde_json::from_value::<Vec<String>>(args[0].clone()).map_err(|_|"无效的预约好友。")?;
                client.schedule_friends(app,players)?;
                Ok(Value::Null)
            }
            (crate::room_flow::NAMESPACE, "cancelAutoAccept" | "cancelAutoMatchmaking")
                if matches!(window.label(), "main" | "aux") && args.is_empty() =>
            {
                let action = if method == "cancelAutoAccept" {
                    crate::lcu::RoomAction::AcceptReadyCheck
                } else {
                    crate::lcu::RoomAction::StartMatchmaking
                };
                client.cancel_room_timer(app, action)?;
                Ok(Value::Null)
            }
            ("ongoing-game-main", "getAll") => Ok(bootstrap::ongoing_game_data()),
            ("renderer-debug-main", "setSendAllNativeLcuEvents")
                if args.first() == Some(&json!(false)) =>
            {
                Ok(Value::Null)
            }
            (AUTO_SELECT, "setPickConfig" | "setBanConfig") if window.label() == "main" => {
                let group = args
                    .first()
                    .and_then(Value::as_str)
                    .ok_or("缺少选人分组。")?;
                let patch = args.get(1).ok_or("缺少选人配置。")?;
                let key = if method == "setPickConfig" {
                    "pickConfig"
                } else {
                    "banConfig"
                };
                let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
                let value = bootstrap::set_aram_config(&db, key, group, patch)
                    .map_err(|error| error.to_string())?;
                client.replace_aram_options(
                    app,
                    bootstrap::aram_options(&db).map_err(io::Error::other)?,
                )?;
                let revision = revision.next();
                drop(db);
                settings_changed(app, AUTO_SELECT, key, &value, revision)?;
                Ok(Value::Null)
            }
            (AUTO_SELECT, "setTemporarilyDisabled") if window.label() == "main" => {
                let paused = args
                    .first()
                    .and_then(Value::as_bool)
                    .ok_or("缺少自动选禁暂停状态。")?;
                client.pause_aram(app, paused)?;
                Ok(Value::Null)
            }
            (
                RESG_NAMESPACE,
                method @ ("setEnabled" | "setAutoShow" | "setAlwaysOnTop" | "setDisplayMode"),
            ) if window.label() == "main" => {
                let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
                let key = match method {
                    "setEnabled" => "enabled",
                    "setAutoShow" => "autoShow",
                    "setAlwaysOnTop" => "alwaysOnTop",
                    "setDisplayMode" => "displayMode",
                    _ => unreachable!("known RESG method"),
                };
                let value = args.first().ok_or("缺少 RESG 设置值。")?;
                bootstrap::backend_pref(RESG_NAMESPACE, key)
                    .expect("known RESG preference")
                    .write(&db, value)
                    .map_err(|error| error.to_string())?;
                let controller = app.state::<ResgWindow>();
                controller.replace_preferences(
                    bootstrap::resg_preferences(&db).map_err(io::Error::other)?,
                )?;
                drop(db);
                if key == "enabled" {
                    client.refresh_soon();
                }
                Ok(controller.reconcile(app, ResgAction::Synchronize)?)
            }
            (RESG_NAMESPACE, method @ ("getSnapshot" | "show" | "close" | "retry"))
                if window.label() == "main" =>
            {
                let action = match method {
                    "show" => ResgAction::Show,
                    "close" => ResgAction::Close,
                    "retry" => ResgAction::Retry,
                    _ => ResgAction::Synchronize,
                };
                Ok(app.state::<ResgWindow>().reconcile(app, action)?)
            }
            (opgg_window::NAMESPACE, "openGuide")
                if window.label() == "opgg" && args.is_empty() =>
            {
                app.state::<OpggWindow>().open_guide(app)?;
                Ok(Value::Null)
            }
            (SYNC_NAMESPACE, "subscribeAndGetInitialState") => {
                match (
                    args.first().and_then(Value::as_str),
                    args.get(1).and_then(Value::as_str),
                ) {
                    (Some("storage-main"), Some("state")) => {
                        let version = profile
                            .database
                            .lock()
                            .map_err(|_| "数据库连接中断。")?
                            .version();
                        Ok(json!({
                            "usingHigherVersionDb": field(json!(version > PROFILE_DB_VERSION)),
                        }))
                    }
                    (Some(APP_COMMON), Some("state")) => Ok(json!({
                        "platform": field(json!("win32")),
                    })),
                    (Some(APP_COMMON), Some("settings")) => {
                        let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
                        let mut values = Map::new();
                        for preference in ShellPreference::APP_SETTINGS {
                            let value = preference
                                .read(&db, profile.system_locale)
                                .map_err(|error| error.to_string())?;
                            values.insert(preference.key().into(), value);
                        }
                        Ok(state_fields(
                            Value::Object(values),
                            Some(revision.current()),
                        ))
                    }
                    (Some(CLIENT), Some("settings")) => {
                        let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
                        let enabled = ShellPreference::ClientAutoConnect
                            .read(&db, profile.system_locale)
                            .map_err(|error| error.to_string())?;
                        Ok(state_fields(
                            json!({"autoConnect":enabled}),
                            Some(revision.current()),
                        ))
                    }
                    (Some(namespace), Some("state")) if window_label(namespace).is_some() => Ok(
                        state_fields(window_state(app, window_label(namespace).unwrap())?, None),
                    ),
                    (Some(namespace), Some(name)) => {
                        if let Some((revision, mut fields)) = client.fields(namespace, name)? {
                            if namespace==crate::room_flow::NAMESPACE && name=="state" && window.label()!="main" {
                                if let Some(data)=fields.as_object_mut() {
                                    for key in ["friends","friendsToBeInvited","canScheduleInvites"] {data.remove(key);}
                                }
                            }
                            return Ok(state_fields(fields, Some(revision)));
                        }
                        let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
                        let mut state = bootstrap::initial_state(&db, namespace, name)
                            .map_err(|error| error.to_string())?
                            .ok_or("对应的工具箱状态尚未接入 Rust 运行时。")?;
                        if (namespace, name) == (MAIN_WINDOW, "settings") {
                            state["closeAction"] = ShellPreference::CloseAction
                                .read(&db, profile.system_locale)
                                .map_err(|error| error.to_string())?;
                        }
                        if (namespace, name) == (AUTO_SELECT, "state") {
                            let (revision, fields) = client.aram_state()?;
                            if let Value::Object(fields) = fields {
                                state
                                    .as_object_mut()
                                    .expect("auto-select state fields")
                                    .extend(fields);
                            }
                            return Ok(state_fields(state, Some(revision)));
                        }
                        Ok(state_fields(
                            state,
                            (name == "settings").then(|| revision.current()),
                        ))
                    }
                    _ => Err("无效的工具箱状态订阅。".into()),
                }
            }
            ("setting-factory-main", "get" | "set") => {
                let namespace = args
                    .first()
                    .and_then(Value::as_str)
                    .ok_or("缺少设置分组。")?;
                let key = args
                    .get(1)
                    .and_then(Value::as_str)
                    .ok_or("缺少设置名称。")?;
                let db = profile.database.lock().map_err(|_| "数据库连接中断。")?;
                let value = if method == "set" {
                    Some(args.get(2).ok_or("缺少设置值。")?)
                } else {
                    None
                };
                if let Some(preference) = bootstrap::renderer_pref(window.label(), namespace, key) {
                    if let Some(value) = value {
                        preference
                            .write(&db, value)
                            .map_err(|error| error.to_string())?;
                        return Ok(Value::Null);
                    }
                    return Ok(preference
                        .saved(&db)
                        .map_err(|error| error.to_string())?
                        .unwrap_or(Value::Null));
                }
                let shell = ShellPreference::from_ipc(namespace, key);
                if let Some(preference) = shell {
                    let Some(value) = value else {
                        return preference
                            .read(&db, profile.system_locale)
                            .map_err(|error| error.to_string().into());
                    };
                    if preference == ShellPreference::CloseAction && window.label() != "main" {
                        return Err("只能从主窗修改关闭方式。".into());
                    }
                    preference
                        .write(&db, value)
                        .map_err(|error| error.to_string())?;
                    if preference == ShellPreference::ClientAutoConnect {
                        client.set_auto_connect(value.as_bool().ok_or("无效的自动连接设置。")?)?;
                    }
                } else {
                    let preference = bootstrap::backend_pref(namespace, key)
                        .filter(|_| namespace != RESG_NAMESPACE)
                        .ok_or("对应的工具箱设置尚未接入 Rust 运行时。")?;
                    let Some(value) = value else {
                        return preference
                            .read(&db)
                            .map_err(|error| error.to_string().into());
                    };
                    let room = namespace == crate::room_flow::NAMESPACE
                        && crate::room_flow::is_room_setting(key);
                    let automation = !room && (namespace==crate::room_flow::NAMESPACE || namespace=="auto-misc-main");
                    if automation && window.label()!="main" {
                        return Err("只能从主窗更改自动化设置。".into());
                    }
                    if room && !matches!(window.label(), "main" | "aux") {
                        return Err("只能从主窗或小型辅助面板更改房间设置。".into());
                    }
                    preference
                        .write(&db, value)
                        .map_err(|error| error.to_string())?;
                    if room {
                        client.replace_room_options(
                            app,
                            bootstrap::room_options(&db).map_err(io::Error::other)?,
                        )?;
                    } else if automation {
                        let (gameflow,misc)=bootstrap::automation_settings(&db).map_err(io::Error::other)?;
                        client.replace_automation(app,gameflow,misc)?;
                    }
                }
                let value = value.expect("settings reads have returned");
                let revision = revision.next();
                drop(db);
                if namespace == AUX_WINDOW && matches!(key, "enabled" | "autoShow") {
                    let value = value.as_bool().ok_or("无效的小型辅助面板设置值。")?;
                    app.state::<AuxWindow>().update_setting(key, value)?;
                    client.refresh_soon();
                }
                if namespace == OPGG_WINDOW && matches!(key, "enabled" | "autoShow") {
                    let opgg = app.state::<OpggWindow>();
                    let value = value.as_bool().ok_or("无效的 OP.GG 设置值。")?;
                    opgg.update_setting(key, value)?;
                    client.refresh_soon();
                    if key == "enabled" && !value {
                        opgg.reconcile(app)?;
                    }
                }
                if let Some(target) =
                    window_label(namespace).and_then(|label| app.get_webview_window(label))
                {
                    match (key, value.as_bool()) {
                        ("pinned", Some(pinned)) => target.set_always_on_top(pinned)?,
                        ("enabled", Some(false)) if target.label() != "main" => {
                            hide_window(&target)?;
                        }
                        _ => {}
                    }
                }
                settings_changed(app, namespace, key, value, revision)?;
                Ok(Value::Null)
            }
            (MAIN_WINDOW, method) if window.label() == "main" => {
                match method {
                    "toggleMaximize" if args.is_empty() => {
                        if window.is_maximized()? {
                            window.unmaximize()?;
                        } else {
                            window.maximize()?;
                        }
                    }
                    "minimize" => window.minimize()?,
                    "maximize" => window.maximize()?,
                    "unmaximize" => window.unmaximize()?,
                    "restore" => show_main(window.app_handle())?,
                    "startDragging" => window.start_dragging()?,
                    "closeMainWindow" => {
                        let action = match args.first() {
                            None | Some(Value::Null) => saved_close_action(&profile)?,
                            Some(action) => action.as_str().ok_or("无效的关闭方式。")?,
                        };
                        close_main(&window, action)?;
                    }
                    "closeMainWindowForce" => close_main(&window, "quit")?,
                    _ => return Err("对应的窗口操作尚未接入 Rust 运行时。".into()),
                }
                Ok(Value::Null)
            }
            (AUX_WINDOW | OPGG_WINDOW, "show") if window.label() == "main" => {
                show_companion(
                    app,
                    &namespace,
                    args.first().and_then(Value::as_bool).unwrap_or(false),
                )?;
                Ok(Value::Null)
            }
            (AUX_WINDOW | OPGG_WINDOW, method)
                if window_label(&namespace) == Some(window.label()) =>
            {
                match method {
                    "minimize" => window.minimize()?,
                    "maximize" => window.maximize()?,
                    "unmaximize" => window.unmaximize()?,
                    "startDragging" => window.start_dragging()?,
                    "close" | "hide" => {
                        hide_window(&window)?;
                    }
                    _ => return Err("对应的窗口操作尚未接入 Rust 运行时。".into()),
                }
                Ok(Value::Null)
            }
            _ => Err("该工具箱功能尚未接入 Rust 运行时。".into()),
        }
    };
    Ok(response(invoke()))
}

pub(crate) fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        .manage(webview_activity::WindowActivity::default())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = show_main(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol(GAME_ART_SCHEME, serve_game_art)
        .invoke_handler(tauri::generate_handler![league_call])
        .setup(|app| {
            // Setup runs after the single-instance plugin has taken ownership of this process.
            let profile = DesktopProfile::prepare(app)
                .map_err(|error| io::Error::other(format!("工具箱数据无法准备。{error}")))?;
            let webview_directory = profile.webview_directory()?;
            let (
                auto_connect,
                resg_preferences,
                aram_options,
                room_options,
                automation_settings,
                aux,
                opgg_preferences,
                game_shortcut,
            ) = {
                let db = profile
                    .database
                    .lock()
                    .map_err(|_| io::Error::other("数据库连接中断。"))?;
                let auto_connect = ShellPreference::ClientAutoConnect
                    .read(&db, profile.system_locale)
                    .map_err(io::Error::other)?
                    .as_bool()
                    .unwrap_or(true);
                let aux = bootstrap::initial_state(&db, AUX_WINDOW, "settings")
                    .map_err(io::Error::other)?
                    .expect("known auxiliary window settings");
                let opgg = bootstrap::initial_state(&db, OPGG_WINDOW, "settings")
                    .map_err(io::Error::other)?
                    .expect("known OP.GG window settings");
                (
                    auto_connect,
                    bootstrap::resg_preferences(&db).map_err(io::Error::other)?,
                    bootstrap::aram_options(&db).map_err(io::Error::other)?,
                    bootstrap::room_options(&db).map_err(io::Error::other)?,
                    bootstrap::automation_settings(&db).map_err(io::Error::other)?,
                    AuxWindow::new(aux["enabled"] == true, aux["autoShow"] == true),
                    OpggPreferences {
                        enabled: opgg["enabled"] == true,
                        auto_show: opgg["autoShow"] == true,
                    },
                    bootstrap::initial_state(&db, GAME_CLIENT, "settings")
                        .map_err(io::Error::other)?
                        .expect("known game client settings"),
                )
            };
            app.manage(profile);
            let client = ClientRuntime::new(auto_connect, aram_options)?;
            client.replace_automation(app.handle(),automation_settings.0,automation_settings.1)
                .map_err(io::Error::other)?;
            client
                .replace_room_options(app.handle(), room_options)
                .map_err(io::Error::other)?;
            app.manage(client);
            app.manage(ResgWindow::new(resg_preferences));
            app.manage(aux);
            app.manage(OpggWindow::new(opgg_preferences));
            app.manage(SettingsRevision::default());
            app.manage(updater::LeagueUpdater::default());
            app.manage(notice::LeagueNotices::new(
                &app.package_info().version.to_string(),
                app.path()
                    .app_local_data_dir()
                    .ok()
                    .map(|path| path.join("notices")),
            ));
            let show = MenuItem::with_id(app, "show", "显示工具箱", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出工具箱", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("英雄联盟工具箱")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        let _ = show_main(app);
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let _ = show_main(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            let main =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("main-window.html".into()))
                    .data_directory(webview_directory)
                    .title("英雄联盟工具箱")
                    .inner_size(1500.0, 860.0)
                    .min_inner_size(840.0, 600.0)
                    .decorations(false)
                    .on_navigation(bundled_navigation)
                    .build()?;
            let handle = app.handle().clone();
            let game_hotkey = main.hwnd().ok().and_then(|hwnd| {
                GameClientHotkey::attach(hwnd.0, move || {
                    if let Some(client) = handle.state::<ClientRuntime>().selected_client() {
                        let _ = terminate_foreground_game(&client);
                    }
                })
                .ok()
            });
            let startup_error = game_hotkey.as_ref().and_then(|hotkey| {
                hotkey
                    .replace(
                        game_shortcut["terminateShortcut"].as_str(),
                        game_shortcut["terminateGameClientWithShortcut"] == true,
                    )
                    .err()
            });
            app.manage(GameTools {
                hotkey: game_hotkey,
                startup_error: Mutex::new(startup_error),
            });
            tauri::async_runtime::spawn(monitor(app.handle().clone()));
            Ok(())
        })
        .on_window_event(handle_window_event)
        .run(tauri::generate_context!())
}

fn handle_window_event(window: &tauri::Window, event: &WindowEvent) {
    if window.label() == resg_window::LABEL && matches!(event, WindowEvent::Destroyed) {
        let app = window.app_handle().clone();
        tauri::async_runtime::spawn(async move {
            if let Some(controller) = app.try_state::<ResgWindow>() {
                let _ = controller.reconcile(&app, ResgAction::Synchronize);
            }
        });
        return;
    }
    if window.label() == resg_window::LABEL && matches!(event, WindowEvent::Resized(_)) {
        if let Some(chart) = window.app_handle().get_webview_window(window.label()) {
            webview_activity::sync(&chart, None);
        }
        return;
    }
    if !LOCAL_WINDOWS.contains(&window.label()) {
        return;
    }
    let Some(webview) = window.app_handle().get_webview_window(window.label()) else {
        return;
    };
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if window.label() == "main" {
                let profile = window.state::<DesktopProfile>();
                let _ = close_main(&webview, saved_close_action(&profile).unwrap_or("ask"));
            } else {
                let _ = hide_window(&webview);
            }
        }
        WindowEvent::Focused(focused) => {
            if window.label() == "main" {
                webview_activity::sync(&webview, None);
            }
            let _ = publish_window_property(
                &webview,
                "focus",
                json!(if *focused { "focused" } else { "blurred" }),
            );
        }
        WindowEvent::Resized(_) => {
            webview_activity::sync(&webview, None);
            if let Ok(status) = window_status(&webview) {
                let _ = publish_window_property(&webview, "status", json!(status));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod packaged_assets {
    use tauri::utils::{assets::AssetKey, config::FrontendDist};

    #[test]
    fn all_league_windows_embed_their_vue_entry_scripts() {
        let context: tauri::Context<tauri::Wry> = tauri::generate_context!();
        assert!(
            matches!(
                context.config().build.frontend_dist,
                Some(FrontendDist::Directory(_))
            ),
            "League must load a bundled renderer directory",
        );
        for page in ["main-window.html", "aux-window.html", "opgg-window.html"] {
            let html = context
                .assets()
                .get(&AssetKey::from(page))
                .unwrap_or_else(|| panic!("Missing bundled renderer page: {page}"));
            let html = std::str::from_utf8(&html).expect("UTF-8 renderer HTML");
            assert!(html.contains("id=\"app\""), "Missing Vue root in {page}");
            let script = html
                .split(" src=\"./assets/")
                .find_map(|part| {
                    let name = part.split_once('"')?.0;
                    (name.ends_with(".js") && !name.contains(['<', '>', '/'])).then_some(name)
                })
                .unwrap_or_else(|| panic!("Missing bundled module in {page}"));
            assert!(
                context
                    .assets()
                    .get(&AssetKey::from(format!("assets/{script}")))
                    .is_some_and(|asset| !asset.is_empty()),
                "Could not resolve the entry script for {page}",
            );
        }
    }
}
