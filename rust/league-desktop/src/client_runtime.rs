//! Disconnect-safe snapshots from the local League client for the existing renderer.

use crate::{
    aram_automation::{AramOptions, AramSchedule, ScheduledStep, SelectionScope},
    client_discovery::{
        discover_clients, update_process_state, ClientInstance, LocalClient, UpdateProcessState,
    },
    desktop::{
        aux_window::{AuxObservation, AuxStage, AuxWindow},
        emit,
    },
    lcu::{
        aux_activity::{
            self, AuxActivity, AuxPhase, AuxSelectionAccess, AuxSelectionExtras,
            AuxSelectionObservation, AuxView, ConfirmedDraftMode, RETIRED_GAME_LIMIT,
        },
        game_art::{GameArt, GameArtPath},
        game_data::GameDataEndpoint,
        player_search::PlayerSearchShard,
        player_tab_read::PlayerTabRead,
        AuxChampSelectAction, GameflowSession, LcuError, LcuTarget, LcuTransport, RoomAction,
    },
    opgg_window::{self, OpggTarget, OpggWindow},
    resg_window::{ResgAction, ResgWindow},
    room_flow::{self, RoomFlow, RoomOptions, RoomSample},
};
use futures_util::future::{join, join3, join4};
use maxgamestudio_league_core::{
    aram_queue::{AramMode, QueueIdentity},
    known_puuid,
};
pub(crate) use maxgamestudio_league_core::shell_preferences::LEAGUE_CLIENT as CLIENT;
use serde_json::{json, Map, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

#[path = "lcu_events.rs"]
mod lcu_events;
#[path = "post_game.rs"]
mod post_game;
#[path = "automation.rs"]
mod automation;
#[path = "lobby_automation.rs"]
mod lobby_automation;
#[path = "chat_automation.rs"]
mod chat_automation;
#[path = "live_board.rs"]
mod live_board;
pub(crate) use live_board::NoteCard;
#[path = "live_analysis.rs"]
mod live_analysis;

const CLIENT_DISCOVERY: &str = "league-client-ux-main";
const SGP: &str = "sgp-main";
const REQUEUE_EVIDENCE_WINDOW: Duration = Duration::from_secs(3);

#[derive(Default, PartialEq)]
struct Snapshot {
    known_clients: Vec<ClientInstance>,
    active: Option<ActiveClient>,
}

#[derive(PartialEq)]
struct ActiveClient {
    instance: ClientInstance,
    phase: String,
    session: Value,
    // The renderer session omits map metadata used to identify the finished game.
    post_game_queue: QueueIdentity,
    summoner: Value,
    companions: CompanionTargets,
    aux_activity: AuxActivity,
    draft_mode_conflicted: bool,
    room: Option<RoomSample>,
    room_unconfirmed: bool,
    shard: Option<PlayerSearchShard>,
}

struct DraftIdentity {
    instance: ClientInstance,
    player: String,
    game_id: u64,
    numbered_confirmed: bool,
}

#[derive(Default)]
struct DraftRetirement {
    last_open: Option<DraftIdentity>,
    // Gameflow can still report the canceled draft after its replacement ends.
    retired: [Option<DraftIdentity>; RETIRED_GAME_LIMIT],
    requeue_read: Option<(u64, Instant)>,
}

impl DraftRetirement {
    fn observe_open(&mut self, active: &ActiveClient) {
        let Some(view) = active.aux_activity.view().filter(|view| {
            view.phase == AuxPhase::ChampSelect
                && view.game_mode.is_some()
                && view.local_player_cell_id.is_some()
        }) else {
            return;
        };
        let player = known_puuid(active.summoner["puuid"].as_str());
        if let Some((game_id, player)) = view.game_id.zip(player)
            .filter(|&(_, player)| view.selection_player.as_deref() == Some(player))
        {
            if let Some(previous) = self.last_open.as_mut() {
                if previous.game_id == game_id {
                    previous.numbered_confirmed |= view.numbered_draft_confirmed;
                    return;
                }
                if !view.numbered_draft_confirmed {
                    return;
                }
                // Two agreeing current endpoints identify a new draft for the
                // same player even when the previous terminal sample was missed.
                self.retire_open();
            }
            // The first exit read can clear the view before gameflow confirms
            // the exit. Keep only the identity until the endpoints catch up.
            self.last_open = Some(DraftIdentity {
                instance: active.instance,
                player: player.to_owned(),
                game_id,
                numbered_confirmed: view.numbered_draft_confirmed,
            });
        }
    }

    fn retire_open(&mut self) {
        if let Some(draft) = self.last_open.take() {
            self.retired.rotate_right(1);
            self.retired[0] = Some(draft);
            self.requeue_read = None;
        }
    }

    fn allows_unconfirmed_attachment(&self, game_id: Option<u64>) -> bool {
        match self.last_open.as_ref() {
            Some(open) => !open.numbered_confirmed && game_id == Some(open.game_id),
            None => self.retired.iter().all(Option::is_none),
        }
    }

    fn retain_owner(&mut self, instance: ClientInstance, player: Option<&str>) {
        for draft in std::iter::once(&mut self.last_open).chain(&mut self.retired) {
            if draft.as_ref().is_some_and(|draft| {
                draft.instance != instance || player.is_some_and(|player| draft.player != player)
            }) {
                *draft = None;
            }
        }
    }
}

#[derive(Default, PartialEq)]
struct CompanionTargets {
    opgg: Option<OpggTarget>,
    resg: Option<ResgTarget>,
}

#[derive(Clone, Copy, Default)]
struct CompanionDemand {
    aux: bool,
    opgg: bool,
    resg: bool,
}

impl CompanionDemand {
    fn from_app(app: &AppHandle) -> Self {
        Self {
            aux: app.state::<AuxWindow>().enabled(),
            opgg: app.state::<OpggWindow>().enabled(),
            resg: app.state::<ResgWindow>().enabled(),
        }
    }

    fn reads_aux_selection(self, phase: &str, game: Option<&GameflowSession>) -> bool {
        if !self.aux {
            return false;
        }
        if phase == "ChampSelect" {
            return true;
        }
        let game = match (phase, game) {
            // After a dodge we can miss the entire queue transition. Saw Lobby
            // while gameflow still names a draft? Verify it actually disappeared.
            ("" | "Lobby" | "Matchmaking" | "ReadyCheck", Some(game))
                if game.phase == "ChampSelect"
                    || (matches!(phase, "" | "ReadyCheck") && game.phase == "ReadyCheck"
                        && game.game_data.as_ref().and_then(|data| data.game_id).is_some_and(|id| id > 0)) => game,
            _ => return false,
        };
        QueueIdentity::from_lcu(game.queue_id(), game.aux_game_mode()) != QueueIdentity::Other
    }

    fn reads_selection(self, phase: &str, game: Option<&GameflowSession>, automate: bool) -> bool {
        self.reads_aux_selection(phase, game)
            || (phase == "ChampSelect"
                && game.filter(|game| game.phase == phase).is_some_and(|game| {
                    (game.queue_id().is_none() && (automate || self.opgg || self.resg))
                        || ((automate || self.opgg) && game.is_aram())
                        || (self.resg && game.is_hextech_aram())
                }))
    }

    #[cfg(test)]
    fn aux_activity(
        self,
        phase: &str,
        game: Option<&GameflowSession>,
        lobby: Option<&Value>,
        search: Option<&Value>,
        selection: Option<&Value>,
    ) -> AuxActivity {
        if self.aux {
            AuxActivity::project(phase, game, lobby, search, selection)
        } else {
            AuxActivity::Inactive
        }
    }

    fn targets(
        self,
        instance: ClientInstance,
        game: Option<&GameflowSession>,
        selection: Option<&Value>,
        puuid: Option<&str>,
        previous_chart: Option<ResgTarget>,
    ) -> CompanionTargets {
        let Some(game) = game else {
            return CompanionTargets::default();
        };
        let puuid = known_puuid(puuid);
        let opgg = selection
            .filter(|_| self.opgg)
            .and_then(|select| {
                let owner = puuid?;
                OpggTarget::from_sample(instance, game, select)
                    .filter(|target| target.scope.matches_player(select, owner))
            });
        let mut resg = None;
        if self.resg
            && (game.is_hextech_aram()
                || (game.phase == "ChampSelect" && game.queue_id().is_none() && selection.is_some()))
        {
            let game_id = game
                .game_data
                .as_ref()
                .and_then(|data| data.game_id)
                .filter(|&id| id != 0);
            let chart_selection = if game.phase == "ChampSelect" {
                selection
            } else {
                Some(&Value::Null)
            };
            resg = if let Some(selection) = chart_selection {
                game.resg_champion(selection, puuid)
                    .map(|champion_id| ResgTarget {
                        instance,
                        game_id,
                        champion_id,
                    })
            } else {
                // Keep the current chart during an optional read timeout for the same verified game.
                previous_chart.filter(|previous| {
                    game_id.is_some()
                        && previous.game_id == game_id
                        && previous.instance == instance
                })
            };
        }
        CompanionTargets { opgg, resg }
    }
}

struct Sample {
    client: ActiveClient,
    selection: Option<(GameflowSession, Value)>,
}

struct FreshAuxSelection {
    client: Arc<LocalClient>,
    generation: u64,
    original: AuxView,
    current: AuxView,
    access: AuxSelectionAccess,
    standard_game_confirmed: bool,
    selection: Value,
    extras: AuxSelectionExtras,
}

struct ReadyEventWatch {
    instance: ClientInstance,
    rounds: Arc<Mutex<lcu_events::ReadyEventDeduper>>,
    selection_wake_enabled: Arc<AtomicBool>,
    post_game_wake_enabled: Arc<AtomicBool>,
    post_game_pending: Arc<AtomicBool>,
    task: tauri::async_runtime::JoinHandle<()>,
}

impl Drop for ReadyEventWatch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
struct RoomReads {
    lobby: Option<Value>,
    search: Option<Value>,
    search_read: bool,
    ready_round: u64,
    ready_verified: bool,
}

impl RoomReads {
    fn sample(
        &self,
        client: ClientInstance,
        player: Option<&str>,
        activity: &AuxActivity,
    ) -> Option<RoomSample> {
        let view = activity.view()?;
        let phase = view.phase;
        if phase == AuxPhase::ChampSelect {
            return None;
        }
        let sample = RoomSample::new(
            client,
            phase,
            player.filter(|p| !p.is_empty())?,
            self.lobby.as_ref(),
            self.search.as_ref(),
            self.search_read,
        );
        Some(sample.with_ready_round(self.ready_round, view.game_id))
    }
}

fn epoch_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

async fn optional_lcu<T>(
    read: impl std::future::Future<Output = Result<T, LcuError>>,
) -> Option<T> {
    // The optional reads must leave time to publish connected state and phase.
    tokio::time::timeout(Duration::from_millis(750), read)
        .await
        .ok()
        .and_then(Result::ok)
}

fn aux_sample_read<T>(result: Result<Option<T>, LcuError>, recovering_draft: bool) -> Result<Option<T>, LcuError> {
    match result {
        Err(LcuError::Timeout | LcuError::Transport | LcuError::InvalidPayload
            | LcuError::ResponseTooLarge | LcuError::UnexpectedStatus(500..=599)) if recovering_draft => Ok(None),
        other => other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResgTarget {
    pub(crate) instance: ClientInstance,
    pub(crate) game_id: Option<u64>,
    pub(crate) champion_id: u32,
}

fn client_identity(instance: ClientInstance, shard: Option<&PlayerSearchShard>) -> Value {
    json!({
        "pid": instance.pid,
        "processCreationTime": instance.created_at.to_string(),
        "region": shard.map_or("", |shard| shard.region.as_str()),
        "rsoPlatformId": shard.map_or("", |shard| shard.rso_platform.as_str()),
    })
}

pub(crate) fn client_from_view(value: &Value) -> Option<ClientInstance> {
    Some(ClientInstance {
        pid: u32::try_from(value["pid"].as_u64()?).ok()?,
        created_at: value["processCreationTime"].as_str()?.parse().ok()?,
    })
}

impl Snapshot {
    fn complete_game(&self) -> bool {
        let Some(active) = &self.active else { return false };
        let lineup = &active.session["lineup"];
        self.known_clients == [active.instance]
            && active.phase == "InProgress"
            && active.session["gameData"]["gameId"].as_u64().is_some_and(|id| id > 0)
            && lineup["local"].is_array()
            && lineup["teams"].as_array().is_some_and(|teams| {
                teams.len() == 2 && teams.iter().all(|team| {
                    team.as_array().is_some_and(|slots| {
                        slots.len() == 5 && slots.iter().all(|id| id.as_u64().is_some_and(|id| id > 0))
                    })
                })
            })
    }

    fn selection_owner(&self) -> Option<(ClientInstance, &str)> {
        let active = self.active.as_ref()?;
        let owner = known_puuid(active.summoner["puuid"].as_str())?;
        Some((active.instance, owner))
    }

    fn observe_room(&self, flow: &mut RoomFlow) -> Option<crate::lcu::RoomAction> {
        let active = self.active.as_ref();
        let sample = active.and_then(|client| client.room.as_ref());
        let same_stage_unconfirmed = match active {
            Some(client) => {
                sample.is_none()
                    && client.room_unconfirmed
                    && flow.tracks_stage(
                        client.instance,
                        &client.phase,
                        client.summoner["puuid"].as_str(),
                    )
            }
            None => flow
                .tracked_client()
                .is_some_and(|instance| self.known_clients.contains(&instance)),
        };
        if same_stage_unconfirmed {
            flow.suspend();
            None
        } else {
            flow.observe(sample, Instant::now(), epoch_millis())
        }
    }

    fn left_draft(&self, next: &Self) -> bool {
        let Some(before) = self.active.as_ref().filter(|a| a.phase == "ChampSelect") else {
            return false;
        };
        let game = |a: &ActiveClient| {
            a.session["gameData"]["gameId"]
                .as_u64()
                .filter(|id| *id > 0)
        };
        next.active.as_ref().is_none_or(|after| {
            after.phase != "ChampSelect"
                || before.instance != after.instance
                || game(before).zip(game(after)).is_some_and(|(a, b)| a != b)
        })
    }

    fn fields(&self, namespace: &str, name: &str) -> Option<Value> {
        let active = self.active.as_ref();
        let shard = active.and_then(|client| client.shard.as_ref());
        match (namespace, name) {
            (CLIENT_DISCOVERY, "state") => Some(json!({
                "launchedClients": self.known_clients.iter().copied().map(|instance| {
                    let known_shard = active.filter(|client| client.instance == instance).and(shard);
                    client_identity(instance, known_shard)
                }).collect::<Vec<_>>(),
            })),
            (CLIENT, "state") => Some(json!({
                "connectionState": if active.is_some() { "connected" } else { "disconnected" },
                "auth": active.map(|client| client_identity(client.instance, shard)),
                "connectingClient": null,
            })),
            (CLIENT, "gameflow") => Some(json!({
                "phase": active.map(|client| client.phase.as_str()),
                "session": active.map(|client| &client.session),
            })),
            (CLIENT, "summoner") => Some(json!({"me": active.map(|client| &client.summoner)})),
            (aux_activity::NAMESPACE, "state") => Some(json!({
                "view": active.and_then(|client| client.aux_activity.view()),
            })),
            (opgg_window::NAMESPACE, "state") => Some(json!({
                "draft": active.and_then(|client| client.companions.opgg).map(OpggTarget::view),
            })),
            (SGP, "state") => Some(json!({
                "availability": {
                    "region": shard.map_or("", |shard| shard.region.as_str()),
                    "rsoPlatform": shard.map_or("", |shard| shard.rso_platform.as_str()),
                    "sgpServerId": shard.map_or("", |shard| shard.sgp_server_id.as_str()),
                    "serversSupported": { "matchHistory": false, "common": false },
                },
                "isTokenReady": false, "supportedQueues": [],
                "connectionSuccessesCounted": 0, "connectionFailuresCounted": 0,
            })),
            _ => None,
        }
    }
}

const PUBLIC_STATES: [(&str, &str); 7] = [
    (CLIENT_DISCOVERY, "state"),
    (CLIENT, "state"),
    (CLIENT, "gameflow"),
    (CLIENT, "summoner"),
    (SGP, "state"),
    (aux_activity::NAMESPACE, "state"),
    (opgg_window::NAMESPACE, "state"),
];

#[derive(Default)]
struct RuntimeState {
    generation: u64,
    revision: u64,
    auto_connect: bool,
    manual_client: Option<ClientInstance>,
    manually_disconnected: bool,
    snapshot: Snapshot,
    aram_options: AramOptions,
    aram_paused: bool,
    aram: AramSchedule,
    room_flow: RoomFlow,
    automation: automation::Automation,
    post_game: post_game::PostGame,
    published_room: Value,
    published_draft: Value,
    data_client: Option<ClientInstance>,
    data_ticket: u64,
    data_task: Option<tauri::async_runtime::JoinHandle<()>>,
    game_data: Map<String, Value>,
    art_client: Option<Arc<LocalClient>>,
    confirmed_draft_mode: Option<(ClientInstance, ConfirmedDraftMode)>,
    draft_retirement: DraftRetirement,
    history_access: Option<HistoryAccess>,
    live_samples: live_board::LiveSamples,
    note_search: Option<(HistorySession, String)>,
    note_search_ticket: u64,
    opgg_checked_at: Option<Instant>,
}

#[derive(PartialEq, Eq)]
struct HistorySession {
    instance: ClientInstance,
    generation: u64,
    player: String,
    shard: PlayerSearchShard,
}

struct HistoryAccess {
    session: HistorySession,
    game_ids: VecDeque<u64>,
}

pub(crate) fn empty_game_data() -> Value {
    json!({
        "champions":{},"augments":{},"perks":{},"perkstyles":{"schemaVersion":0,"styles":{}},
        "queues":{},"items":{},"summonerSpells":{},"gameModeMutators":{},"maps":{},
    })
}

impl RuntimeState {
    fn retired_game_ids(
        &self,
        instance: ClientInstance,
        player: Option<&str>,
    ) -> [Option<u64>; RETIRED_GAME_LIMIT] {
        std::array::from_fn(|index| {
            self.draft_retirement.retired[index].as_ref()
                .filter(|retired| retired.instance == instance && Some(retired.player.as_str()) == player)
                .map(|retired| retired.game_id)
        })
    }

    fn draft_mode_context(
        &self,
        instance: ClientInstance,
        player: Option<&str>,
        flow: Option<&GameflowSession>,
        selection: Option<&Value>,
        ready_round: u64,
    ) -> (Option<AramMode>, Option<AramMode>, bool) {
        let Some((_, mode)) = self.confirmed_draft_mode.as_ref()
            .filter(|(owner, _)| *owner == instance)
        else {
            return (None, None, false);
        };
        if !mode.agrees_with_observation(player, flow, selection) {
            return (None, None, true);
        }
        let previous = selection
            .filter(|draft| draft["queueId"].as_u64().unwrap_or(0) == 0)
            .and_then(|draft| mode.mode_for_same_game(player, draft));
        (previous, mode.mode_for_opening(player, ready_round), false)
    }

    fn publish_room(&mut self, app: &AppHandle) {
        publish_live_fields(
            app,
            room_flow::NAMESPACE,
            self.automation.fields(self.room_flow.fields()),
            &mut self.published_room,
            &mut self.revision,
        );
    }

    fn draft_fields(&self) -> Value {
        let mut fields = self.aram.delayed_fields();
        fields["temporarilyDisabled"] = json!(self.aram_paused);
        fields
    }

    fn publish_draft(&mut self, app: &AppHandle) {
        publish_live_fields(
            app,
            "auto-select-main",
            self.draft_fields(),
            &mut self.published_draft,
            &mut self.revision,
        );
    }

    fn history_session(&self) -> Option<HistorySession> {
        let active = self.snapshot.active.as_ref()?;
        Some(HistorySession {
            instance: active.instance,
            generation: self.generation,
            player: active.summoner["puuid"].as_str()?.to_owned(),
            shard: active.shard.clone()?,
        })
    }

    fn live_self_session(&self, game_id: u64, champion_id: u32) -> Option<HistorySession> {
        let active = self.snapshot.active.as_ref()?;
        if active.phase != "InProgress"
            || active.session["phase"] != "InProgress"
            || game_id == 0
            || active.session["gameData"]["gameId"].as_u64() != Some(game_id)
            || !(1..100_000).contains(&champion_id)
        {
            return None;
        }
        let lineup = &active.session["lineup"];
        let [side, slot] = lineup["local"].as_array()?.as_slice() else {
            return None;
        };
        let side = usize::try_from(side.as_u64()?).ok()?;
        let slot = usize::try_from(slot.as_u64()?).ok()?;
        let selected = lineup["teams"].get(side)?.get(slot)?.as_u64()?;
        (selected == u64::from(champion_id))
            .then(|| self.history_session())
            .flatten()
    }

    fn scheduled_selection_generation_is_current(&self, generation: u64) -> bool {
        self.generation == generation && !self.aram_paused
    }

    fn claim_manual_aux_selection(
        &mut self,
        generation: u64,
        instance: ClientInstance,
        expected: &AuxView,
        access: AuxSelectionAccess,
    ) -> Option<u64> {
        let active_matches = self.snapshot.active.as_ref().is_some_and(|active| {
            active.instance == instance
                && active.aux_activity.view().is_some_and(|view| {
                    view.confirms_selection(expected, access)
                })
        });
        if self.generation != generation || !active_matches {
            return None;
        }
        self.aram.cancel();
        self.generation = self.generation.wrapping_add(1);
        Some(self.generation)
    }

    fn verified_opgg_target(&self) -> Option<OpggTarget> {
        let active = self.snapshot.active.as_ref()?;
        let target = active.companions.opgg?;
        let client = self.art_client.as_ref()?;
        (self.opgg_checked_at?.elapsed() <= Duration::from_secs(5)
            && client.instance == active.instance
            && client.alive())
        .then_some(target)
    }

    fn apply_snapshot(
        &mut self,
        app: &AppHandle,
        snapshot: Snapshot,
        client: Option<Arc<LocalClient>>,
    ) -> Option<crate::lcu::RoomAction> {
        let due = snapshot.observe_room(&mut self.room_flow);
        self.post_game.observe(&snapshot, Instant::now());
        self.automation.observe(&snapshot, Instant::now(), epoch_millis());
        if self.snapshot.selection_owner() != snapshot.selection_owner() {
            self.aram.reset();
        }
        if let Some(active) = snapshot.active.as_ref() {
            self.draft_retirement.observe_open(active);
        }
        let previous_mode = self.confirmed_draft_mode.take();
        self.confirmed_draft_mode = snapshot.active.as_ref().and_then(|active| {
            let view = active.aux_activity.view();
            if let Some(mode) = view.and_then(AuxView::confirmed_mode) {
                return Some((active.instance, mode));
            }
            if active.draft_mode_conflicted
                || !matches!(active.phase.as_str(), "ReadyCheck" | "ChampSelect")
                || matches!(active.aux_activity, AuxActivity::Inactive)
            {
                return None;
            }
            previous_mode.filter(|(instance, mode)| {
                *instance == active.instance
                    && mode.matches_available_identity(
                        active.summoner["puuid"].as_str(),
                        view.and_then(|view| view.game_id)
                            .or_else(|| active.session["gameData"]["gameId"].as_u64()),
                    )
                    && view.is_none_or(|view| view.game_mode == Some(mode.mode))
                    && (!mode.from_accepted_ready || active.phase == "ChampSelect"
                        || view.is_some_and(|view| view.phase == AuxPhase::ChampSelect))
            })
        });
        if self.aram_paused && self.snapshot.left_draft(&snapshot) {
            self.aram_paused = false;
            self.aram.reset();
            self.publish_draft(app);
        }
        self.publish_room(app);
        if self.snapshot != snapshot {
            self.revision += 1;
            publish_changes(app, &self.snapshot, &snapshot, self.revision);
            self.snapshot = snapshot;
            if !self.live_samples_current() {
                self.live_samples.clear();
            }
            if self.note_search.as_ref().is_some_and(|(owner, _)| self.history_session().as_ref() != Some(owner)) {
                self.note_search = None;
            }
        }
        let active = self.snapshot.active.as_ref();
        self.art_client =
            client.filter(|client| active.is_some_and(|active| active.instance == client.instance));
        self.opgg_checked_at =
            active.and_then(|active| active.companions.opgg.map(|_| Instant::now()));
        due
    }

    fn refresh_game_data(&mut self, app: &AppHandle) {
        let active = self.snapshot.active.as_ref().map(|client| client.instance);
        if self.data_client == active {
            return;
        }
        self.data_client = active;
        self.data_ticket += 1;
        if let Some(task) = self.data_task.take() {
            task.abort();
        }
        let defaults = empty_game_data();
        for (key, _) in std::mem::take(&mut self.game_data) {
            publish_property(
                app,
                CLIENT,
                "gameData",
                &key,
                &defaults[&key],
                self.revision,
            );
        }
        self.start_game_data_read(app, GameDataEndpoint::ALL.to_vec());
    }

    fn retry_missing_history_art(&mut self, app: &AppHandle) {
        let missing = GameDataEndpoint::HISTORY_ART
            .into_iter()
            .filter(|catalog| !self.game_data.contains_key(catalog.property()))
            .collect();
        self.start_game_data_read(app, missing);
    }

    fn start_game_data_read(&mut self, app: &AppHandle, catalogs: Vec<GameDataEndpoint>) {
        if catalogs.is_empty()
            || self.data_task.as_ref().is_some_and(|task| !task.inner().is_finished())
        {
            return;
        }
        if let Some(client) = self.art_client.as_ref() {
            self.data_task = Some(tauri::async_runtime::spawn(load_game_data(
                app.clone(),
                Arc::clone(client),
                self.data_ticket,
                catalogs,
            )));
        }
    }
}

pub(crate) struct ClientRuntime {
    transport: LcuTransport,
    background_game: AtomicBool,
    state: Mutex<RuntimeState>,
    wake: Arc<tokio::sync::Notify>,
    art_reads: tokio::sync::Semaphore,
    live_profile_read: tokio::sync::Mutex<()>,
    live_board_read: tokio::sync::Mutex<()>,
    room_writes: tokio::sync::Mutex<()>,
    automation_writer: Arc<tokio::sync::Mutex<()>>,
    post_game_writes: Arc<tokio::sync::Mutex<()>>,
    selection_writes: tokio::sync::Mutex<()>,
    ready_event_watch: Mutex<Option<ReadyEventWatch>>,
    #[cfg(test)]
    fixture_clients: Mutex<Option<Vec<Arc<LocalClient>>>>,
    #[cfg(test)]
    fixture_events_disabled: std::sync::atomic::AtomicBool,
}

impl ClientRuntime {
    pub(crate) fn new(auto_connect: bool, aram_options: AramOptions) -> Result<Self, LcuError> {
        Ok(Self {
            transport: LcuTransport::new()?,
            background_game: AtomicBool::new(false),
            state: Mutex::new(RuntimeState {
                auto_connect,
                aram_options,
                ..Default::default()
            }),
            wake: Arc::new(tokio::sync::Notify::new()),
            art_reads: tokio::sync::Semaphore::new(4),
            live_profile_read: tokio::sync::Mutex::new(()),
            live_board_read: tokio::sync::Mutex::new(()),
            room_writes: tokio::sync::Mutex::new(()),
            automation_writer: Arc::new(tokio::sync::Mutex::new(())),
            post_game_writes: Arc::new(tokio::sync::Mutex::new(())),
            selection_writes: tokio::sync::Mutex::new(()),
            ready_event_watch: Mutex::new(None),
            #[cfg(test)]
            fixture_clients: Mutex::new(None),
            #[cfg(test)]
            fixture_events_disabled: std::sync::atomic::AtomicBool::new(false),
        })
    }

    #[cfg(test)]
    pub(crate) fn use_fixture_clients(&self, clients: Vec<Arc<LocalClient>>) {
        if let Ok(mut state) = self.state.lock() {
            state.snapshot.known_clients = clients.iter().map(|client| client.instance).collect();
        }
        *self.fixture_clients.lock().unwrap() = Some(clients);
    }

    #[cfg(test)]
    fn disable_fixture_events(&self) {
        self.fixture_events_disabled
            .store(true, std::sync::atomic::Ordering::Release);
    }

    fn ensure_ready_event_watch(
        &self,
        candidate: Option<&Arc<LocalClient>>,
        generation: u64,
        selection_wake_enabled: bool,
    ) {
        #[cfg(test)]
        let candidate = candidate.filter(|_| !self.fixture_events_disabled.load(Ordering::Acquire));
        let client = candidate.filter(|client| client.alive());
        let Ok(state) = self.state.lock() else {
            return;
        };
        if state.generation != generation {
            return;
        }
        let options = &state.room_flow.options;
        let post_game_wake_enabled = options.honor || options.play_again;
        let initial_bench = state.snapshot.active.as_ref()
            .filter(|active| client.is_some_and(|client| client.instance == active.instance))
            .and_then(|active| active.aux_activity.view())
            .filter(|view| selection_wake_enabled && view.phase == AuxPhase::ChampSelect)
            .map(|view| view.bench.clone());

        let Ok(mut watch) = self.ready_event_watch.lock() else {
            return;
        };
        if let Some(current) = watch.as_ref().filter(|current| {
            client
                .as_ref()
                .is_some_and(|client| client.instance == current.instance)
        }) {
            let was_enabled = current
                .selection_wake_enabled
                .swap(selection_wake_enabled, Ordering::AcqRel);
            current
                .post_game_wake_enabled
                .store(post_game_wake_enabled, Ordering::Release);
            if selection_wake_enabled && !was_enabled {
                if let Ok(mut rounds) = current.rounds.lock() {
                    rounds.seed_bench(initial_bench);
                }
            }
            return;
        }
        if let Some(previous) = watch.take() {
            previous.task.abort();
        }
        if let Some(client) = client.cloned() {
            let instance = client.instance;
            let transport = self.transport.clone();
            let wake = Arc::clone(&self.wake);
            let rounds = Arc::new(Mutex::new(lcu_events::ReadyEventDeduper::default()));
            if let Ok(mut state) = rounds.lock() {
                state.seed_bench(initial_bench);
            }
            let events = Arc::clone(&rounds);
            let selection_wake_enabled = Arc::new(AtomicBool::new(selection_wake_enabled));
            let post_game_wake_enabled = Arc::new(AtomicBool::new(post_game_wake_enabled));
            let post_game_pending = Arc::new(AtomicBool::new(false));
            let selection_gate = Arc::clone(&selection_wake_enabled);
            let post_game_gate = Arc::clone(&post_game_wake_enabled);
            let event_pending = Arc::clone(&post_game_pending);
            let task = tauri::async_runtime::spawn(async move {
                lcu_events::watch_ready_events(
                    client,
                    transport,
                    wake,
                    events,
                    selection_gate,
                    post_game_gate,
                    event_pending,
                )
                .await;
            });
            *watch = Some(ReadyEventWatch {
                instance,
                rounds,
                selection_wake_enabled,
                post_game_wake_enabled,
                post_game_pending,
                task,
            });
        }
    }

    fn consume_post_game_wake(&self, instance: ClientInstance) {
        let pending = self.ready_event_watch.lock().is_ok_and(|watch| {
            watch.as_ref().is_some_and(|watch| {
                watch.instance == instance && watch.post_game_pending.swap(false, Ordering::AcqRel)
            })
        });
        if !pending {
            return;
        }
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.snapshot.active.as_ref().is_some_and(|active| active.instance == instance) {
            state.post_game.event_wake();
        }
    }

    fn wake_after_post_game(&self, instance: ClientInstance) {
        let pending_event = self.ready_event_watch.lock().is_ok_and(|watch| {
            watch.as_ref().is_some_and(|watch| {
                watch.instance == instance && watch.post_game_pending.load(Ordering::Acquire)
            })
        });
        let nearing_return = self.state.lock().is_ok_and(|state| {
            state.snapshot.active.as_ref().is_some_and(|active| active.instance == instance)
                && state
                    .post_game
                    .next_wake(&state.room_flow.options, Instant::now())
                    .is_some_and(|delay| delay < Duration::from_secs(2))
        });
        if pending_event || nearing_return {
            self.wake.notify_one();
        }
    }

    pub(crate) fn fields(
        &self,
        namespace: &str,
        name: &str,
    ) -> Result<Option<(u64, Value)>, &'static str> {
        let state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        if (namespace, name) == (room_flow::NAMESPACE, "state") {
            return Ok(Some((state.revision, state.automation.fields(state.room_flow.fields()))));
        }
        if (namespace, name) == (CLIENT, "gameData") {
            let mut fields = empty_game_data();
            fields
                .as_object_mut()
                .expect("known game data fields")
                .extend(state.game_data.clone());
            return Ok(Some((state.revision, fields)));
        }
        Ok(state
            .snapshot
            .fields(namespace, name)
            .map(|fields| (state.revision, fields)))
    }

    pub(crate) fn resg_target(&self) -> Option<ResgTarget> {
        self.state
            .lock()
            .ok()?
            .snapshot
            .active
            .as_ref()?
            .companions
            .resg
    }

    pub(crate) fn aux_observation(&self) -> AuxObservation {
        let Ok(state) = self.state.lock() else {
            return AuxObservation::Unconfirmed;
        };
        let Some(active) = state.snapshot.active.as_ref() else {
            return if state.manually_disconnected {
                AuxObservation::Inactive
            } else {
                AuxObservation::Unconfirmed
            };
        };
        let view = match &active.aux_activity {
            AuxActivity::Inactive => return AuxObservation::Inactive,
            AuxActivity::Unconfirmed => return AuxObservation::Unconfirmed,
            AuxActivity::Active(view) => view,
        };
        let Some(client) = state
            .art_client
            .as_ref()
            .filter(|client| client.instance == active.instance && client.alive())
        else {
            return AuxObservation::Unconfirmed;
        };
        let stage = if view.phase == AuxPhase::ChampSelect {
            AuxStage::Selection
        } else {
            AuxStage::Room
        };
        AuxObservation::Active {
            stage,
            client: Arc::clone(client),
            game_id: view.game_id,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_score_fixture_port(&mut self, port: u16) {
        self.transport.score_fixture_port = Some(port);
    }

    #[cfg(test)]
    pub(crate) fn use_fixture_transport(
        &mut self,
        root: rustls::pki_types::CertificateDer<'static>,
    ) {
        self.transport = LcuTransport::with_root(root).expect("fixture TLS root");
    }

    #[cfg(test)]
    pub(crate) fn fixture_draft_game_id(&self) -> Option<u64> {
        // Game identity is intentionally excluded from the renderer payload.
        let (_, _, view) = self.aux_snapshot().expect("expected an active Mini fixture");
        assert_eq!(view.phase, AuxPhase::ChampSelect);
        view.game_id
    }

    #[cfg(test)]
    pub(crate) async fn sample_fixture(&self, app: &AppHandle, client: &Arc<LocalClient>) {
        let generation = self.state.lock().unwrap().generation;
        let sample = self
            .sample(client, generation, CompanionDemand::from_app(app), None, None, false)
            .await
            .expect("sample loopback League fixture")
            .expect("fixture is active");
        let (due, generation) = {
            let mut state = self.state.lock().unwrap();
            let due = state.apply_snapshot(
                app,
                Snapshot {
                    known_clients: vec![client.instance],
                    active: Some(sample.client),
                },
                Some(Arc::clone(client)),
            );
            state.refresh_game_data(app);
            (due, state.generation)
        };
        if let Some(action) = due {
            self.dispatch_due_room(app, client, generation, action)
                .await;
        }
        if let Some(turn) = self.post_game_turn(client.instance) {
            self.process_post_game(app, client, generation, turn).await;
        }
    }

    #[cfg(test)]
    pub(crate) async fn automate_aram_fixture(
        &self,
        client: &LocalClient,
        flow: &Value,
        select: &Value,
        pick: &Value,
    ) {
        let generation = self.state.lock().unwrap().generation;
        let flow = serde_json::from_value(flow.clone()).expect("fixture gameflow");
        let options = AramOptions::from_saved(pick, &Value::Null);
        self.automate_aram(generation, client, &flow, select, &options)
            .await;
    }

    #[cfg(test)]
    pub(crate) fn apply_companion_fixture(
        &self,
        app: &AppHandle,
        session: GameflowSession,
        selection: Value,
        lobby: Option<Value>,
        search: Option<Value>,
    ) {
        const PLAYER: &str = "fixture-player";
        let client = Arc::new(LocalClient::fixture().expect("retain current fixture process"));
        let instance = client.instance;
        let demand = CompanionDemand::from_app(app);
        let selection = demand
            .reads_selection(&session.phase, Some(&session), false)
            .then_some(&selection);
        let companions = demand.targets(instance, Some(&session), selection, Some(PLAYER), None);
        let aux_activity = demand.aux_activity(
            &session.phase,
            Some(&session),
            lobby.as_ref(),
            search.as_ref(),
            selection,
        );
        let room = RoomReads {
            lobby,
            search,
            search_read: true,
            ready_round: 0,
            ready_verified: false,
        }
        .sample(instance, Some(PLAYER), &aux_activity);
        let room_unconfirmed = matches!(aux_activity, AuxActivity::Unconfirmed);
        self.state.lock().unwrap().apply_snapshot(
            app,
            Snapshot {
                known_clients: vec![instance],
                active: Some(ActiveClient {
                    instance,
                    phase: session.phase.clone(),
                    session: session.renderer_view(Some(PLAYER)),
                    post_game_queue: post_game::queue_identity(Some(&session)),
                    summoner: json!({"puuid": PLAYER}),
                    companions,
                    aux_activity,
                    draft_mode_conflicted: false,
                    room,
                    room_unconfirmed,
                    shard: None,
                }),
            },
            Some(client),
        );
    }

    pub(crate) fn opgg_target(&self) -> Option<OpggTarget> {
        self.state.lock().ok()?.verified_opgg_target()
    }

    pub(crate) fn opgg_guide(&self) -> Option<(OpggTarget, String)> {
        let state = self.state.lock().ok()?;
        let target = state.verified_opgg_target()?;
        let alias = target.champion_id.and_then(|id| {
            state
                .game_data
                .get("champions")?
                .get(id.to_string())?
                .get("alias")?
                .as_str()
        });
        Some((target, target.guide_url(alias)))
    }

    pub(crate) fn refresh_soon(&self) {
        self.wake.notify_one();
    }

    pub(crate) fn set_background_game(&self, background: bool) {
        if self.background_game.swap(background, Ordering::AcqRel) && !background {
            self.refresh_soon();
        }
    }

    pub(crate) async fn game_art(&self, path: &GameArtPath) -> Option<GameArt> {
        let queued_for = self.state.lock().ok()?.art_client.as_ref()?.instance;
        // Give the current batch time for its four-second read and one short
        // retry before expiring the next image. Only four reads run at once.
        let _permit = tokio::time::timeout(Duration::from_secs(6), self.art_reads.acquire())
            .await
            .ok()?
            .ok()?;
        let client = self.selected_client().filter(|client| client.instance == queued_for)?;
        let target = client.target().ok()?;
        let art = match self.transport.read_game_art(&target, path).await {
            Err(LcuError::Timeout | LcuError::Transport | LcuError::UnexpectedStatus(500..=599)) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let current = self.selected_client().filter(|current| current.instance == client.instance)?;
                let target = current.target().ok()?;
                tokio::time::timeout(Duration::from_secs(1), self.transport.read_game_art(&target, path))
                    .await
                    .ok()?
            }
            result => result,
        }.ok()??;
        self.state
            .lock()
            .ok()?
            .art_client
            .as_ref()
            .is_some_and(|current| current.instance == client.instance && client.alive())
            .then_some(art)
    }

    pub(crate) fn selected_client(&self) -> Option<Arc<LocalClient>> {
        let state = self.state.lock().ok()?;
        let active = state.snapshot.active.as_ref()?;
        let client = state.art_client.as_ref()?;
        (client.instance == active.instance && client.alive()).then(|| Arc::clone(client))
    }

    pub(crate) async fn automatic_update_idle(&self) -> bool {
        let (pid, ux_pid) = match read_update_processes().await {
            Some(UpdateProcessState::NoClient) => return true,
            Some(UpdateProcessState::Client { pid, ux_pid }) => (pid, ux_pid),
            None => return false,
        };
        let Some(client) = self
            .selected_client()
            .filter(|client| client.instance.pid == pid)
        else {
            return false;
        };
        if let Some(ux_pid) = ux_pid {
            if !client
                .verified_ux_process()
                .is_ok_and(|ux| ux.pid == ux_pid)
            {
                return false;
            }
        }
        let Ok(target) = client.target() else {
            return false;
        };
        let phase =
            tokio::time::timeout(Duration::from_secs(2), self.transport.read_phase(&target))
                .await
                .unwrap_or(Err(LcuError::Timeout));
        if !update_phase_is_idle(phase) {
            return false;
        }
        // A second process scan catches a client or game starting during the phase read.
        read_update_processes().await == Some(UpdateProcessState::Client { pid, ux_pid })
            && self
                .selected_client()
                .is_some_and(|selected| selected.instance == client.instance)
    }

    fn aux_snapshot(&self) -> Result<(Arc<LocalClient>, u64, AuxView), String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "客户端状态不可用。".to_owned())?;
        let active = state
            .snapshot
            .active
            .as_ref()
            .ok_or("请先连接英雄联盟客户端。")?;
        let view = active
            .aux_activity
            .view()
            .cloned()
            .ok_or("当前客户端没有可操作的大乱斗状态。")?;
        let client = state
            .art_client
            .as_ref()
            .filter(|client| client.instance == active.instance && client.alive())
            .cloned()
            .ok_or("客户端已断开，请重新连接。")?;
        Ok((client, state.generation, view))
    }

    fn aux_snapshot_is_current(
        &self,
        client: &LocalClient,
        generation: u64,
        expected: &AuxView,
        access: AuxSelectionAccess,
    ) -> bool {
        if access != AuxSelectionAccess::Controls
            && self.ready_round(client.instance).number != expected.ready_round
        {
            return false;
        }
        self.state.lock().is_ok_and(|state| {
            state.generation == generation
                && state
                    .art_client
                    .as_ref()
                    .is_some_and(|current| current.instance == client.instance && current.alive())
                && state.snapshot.active.as_ref().is_some_and(|active| {
                    active.instance == client.instance
                        && active.aux_activity.view().is_some_and(|view| {
                            view.confirms_selection(expected, access)
                        })
                })
        })
    }

    async fn read_aux_current_champion(&self, target: &LcuTarget<'_>) -> Option<u32> {
        tokio::time::timeout(
            Duration::from_millis(550),
            self.transport.read_aux_current_champion(target),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
    }

    fn draft_event(&self, instance: ClientInstance) -> (bool, Option<Arc<Value>>) {
        self.ready_event_watch
            .lock()
            .ok()
            .and_then(|watch| {
                let watch = watch.as_ref().filter(|watch| watch.instance == instance)?;
                let events = watch.rounds.lock().ok()?;
                Some((events.has_draft_phase(), events.draft_session()))
            })
            .unwrap_or_default()
    }

    async fn fresh_aux_selection(
        &self,
        client: Arc<LocalClient>,
        generation: u64,
        original: AuxView,
        access: AuxSelectionAccess,
    ) -> Result<FreshAuxSelection, String> {
        if original.phase != AuxPhase::ChampSelect {
            return Err("当前不在大乱斗英雄选择阶段。".into());
        }
        if !original.allows_selection(access) {
            return Err("仍在确认当前选人状态，请稍后再试。".into());
        }
        let ready_round = self.ready_round(client.instance).number;
        let target = client.target().map_err(|_| "客户端已断开，请重新连接。")?;
        let phase =
            tokio::time::timeout(Duration::from_secs(2), self.transport.read_phase(&target))
                .await
                .map_err(|_| "读取当前游戏阶段超时，请重试。")?
                .map_err(|_| "无法读取当前游戏阶段，请重试。")?;
        if phase.as_deref() != Some("ChampSelect") {
            return Err("英雄选择阶段已经结束，请重新查看状态。".into());
        }
        let (flow, selection, player, current_champion) = join4(
            tokio::time::timeout(
                Duration::from_secs(2),
                self.transport.read_gameflow_session(&target),
            ),
            tokio::time::timeout(
                Duration::from_secs(2),
                self.transport.read_champ_select(&target),
            ),
            tokio::time::timeout(
                Duration::from_secs(2),
                self.transport.read_current_summoner(&target),
            ),
            self.read_aux_current_champion(&target),
        )
        .await;
        let flow = aux_sample_read(flow.unwrap_or(Err(LcuError::Timeout)), true)
            .map_err(|_| "无法读取当前大乱斗会话，请重试。")?;
        let selection = selection
            .map_err(|_| "读取英雄选择状态超时，请重试。")?
            .map_err(|_| "无法读取英雄选择状态，请重试。")?;
        let player = player
            .ok()
            .and_then(Result::ok)
            .flatten()
            .filter(|player| original.selection_player.as_deref() == Some(player.puuid.as_str()))
            .ok_or("当前登录玩家已变化或暂时无法确认，请重新查看状态。")?;
        if selection["isCustomGame"] == true {
            return Err("自定义对局不支持此操作。".into());
        }
        let extras = self
            .transport
            .read_aux_selection_extras(&target, &selection)
            .await
            .unwrap_or_default();
        let (previous_game_mode, accepted_ready_mode, retired_game_ids) = {
            let state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
            let player = Some(player.puuid.as_str());
            let (previous, accepted, _) = state.draft_mode_context(
                client.instance, player, flow.as_ref(), Some(&selection), ready_round,
            );
            (previous, accepted, state.retired_game_ids(client.instance, player))
        };
        let activity = AuxActivity::project_observed(
            "ChampSelect",
            flow.as_ref(),
            None,
            None,
            AuxSelectionObservation {
                session: Some(&selection),
                extras: Some(&extras),
                current_champion,
                player: Some(&player.puuid),
                previous_game_mode,
                accepted_ready_mode,
                ready_round,
                retired_game_ids,
                ..Default::default()
            },
        );
        let current = activity
            .view()
            .cloned()
            .ok_or("当前大乱斗英雄选择状态不可确认，请重试。")?;
        if !current.confirms_selection(&original, access) {
            return Err("当前对局已变化，请重新查看状态。".into());
        }
        if !self.aux_snapshot_is_current(&client, generation, &original, access) {
            return Err("当前连接或对局状态已变化，请重新查看。".into());
        }
        let standard_game_confirmed = selection["isCustomGame"] == false
            || flow.as_ref().is_some_and(|flow| flow.phase == "ChampSelect"
                && flow.game_data.as_ref().is_some_and(|data| {
                    data.is_custom_game == Some(false)
                        && data.game_id.filter(|&id| id > 0).is_none_or(|id| current.game_id == Some(id))
                }));
        Ok(FreshAuxSelection {
            client,
            generation,
            original,
            current,
            access,
            standard_game_confirmed,
            selection,
            extras,
        })
    }

    async fn aux_room_action(
        &self,
        action: RoomAction,
        expected_phase: AuxPhase,
    ) -> Result<(), String> {
        let (client, generation, view) = self.aux_snapshot()?;
        if view.phase != expected_phase {
            return Err("房间或准备确认状态已经变化，请重新查看。".into());
        }
        self.guarded_room_write(&client, action, generation).await
    }

    pub(crate) async fn aux_action(
        &self,
        app: &AppHandle,
        method: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        match method {
            "cancelMatchmaking" if args.is_empty() => {
                self.aux_room_action(RoomAction::CancelMatchmaking, AuxPhase::Matchmaking)
                    .await?;
            }
            "acceptReadyCheck" if args.is_empty() => {
                self.aux_room_action(RoomAction::AcceptReadyCheck, AuxPhase::ReadyCheck)
                    .await?;
            }
            "declineReadyCheck" if args.is_empty() => {
                self.aux_room_action(RoomAction::DeclineReadyCheck, AuxPhase::ReadyCheck)
                    .await?;
            }
            "pauseAutoSelect" if args.len() == 1 => {
                let paused = args[0].as_bool().ok_or("无效的自动选禁暂停状态。")?;
                let (client, generation, original) = self.aux_snapshot()?;
                let fresh = self
                    .fresh_aux_selection(client, generation, original, AuxSelectionAccess::Controls)
                    .await?;
                if !self.aux_snapshot_is_current(&fresh.client, fresh.generation, &fresh.original, fresh.access) {
                    return Err("当前连接或对局状态已变化，请重新查看。".into());
                }
                self.pause_aram(app, paused)
                    .map_err(|error| error.to_owned())?;
                return Ok(Value::Null);
            }
            "chooseChampion" if args.len() == 2 => {
                let champion_id = aux_champion_arg(&args[0])?;
                let complete = args[1].as_bool().ok_or("无效的选人操作。")?;
                let (client, generation, original) = self.aux_snapshot()?;
                let fresh = self
                    .fresh_aux_selection(client, generation, original, AuxSelectionAccess::FirstCard)
                    .await?;
                let action = validate_choose_champion(&fresh, champion_id, complete)?;
                self.apply_aux_selection_action(&fresh, action).await?;
            }
            "swapBenchChampion" if args.len() == 1 => {
                let champion_id = aux_champion_arg(&args[0])?;
                let (client, generation, original) = self.aux_snapshot()?;
                let fresh = self
                    .fresh_aux_selection(client, generation, original, AuxSelectionAccess::BenchSwap)
                    .await?;
                let action = validate_bench_swap(&fresh, champion_id)?;
                self.apply_aux_selection_action(&fresh, action).await?;
            }
            "reroll" if args.is_empty() => {
                let (client, generation, original) = self.aux_snapshot()?;
                let fresh = self
                    .fresh_aux_selection(client, generation, original, AuxSelectionAccess::Controls)
                    .await?;
                validate_reroll(&fresh.current)?;
                self.apply_aux_selection_action(&fresh, AuxChampSelectAction::Reroll)
                    .await?;
            }
            "charityReroll" if args.is_empty() => {
                return self.aux_charity_reroll().await;
            }
            "selectSkin" if args.len() == 1 => {
                let skin_id = aux_skin_arg(&args[0])?;
                let (client, generation, original) = self.aux_snapshot()?;
                let fresh = self
                    .fresh_aux_selection(client, generation, original, AuxSelectionAccess::Controls)
                    .await?;
                validate_skin(&fresh, skin_id)?;
                self.apply_aux_selection_action(
                    &fresh,
                    AuxChampSelectAction::SelectSkin { skin_id },
                )
                .await?;
            }
            "leaveGame" if args.is_empty() => {
                let (client, generation, original) = self.aux_snapshot()?;
                let fresh = self
                    .fresh_aux_selection(client, generation, original, AuxSelectionAccess::Controls)
                    .await?;
                if !fresh.standard_game_confirmed {
                    return Err("无法确认这是普通大乱斗对局，已阻止离开操作。".into());
                }
                self.apply_aux_selection_action(&fresh, AuxChampSelectAction::Leave)
                    .await?;
            }
            _ => return Err("此大乱斗操作不可用或参数无效。".into()),
        }
        Ok(Value::Null)
    }

    async fn apply_aux_selection_action(
        &self,
        fresh: &FreshAuxSelection,
        action: AuxChampSelectAction,
    ) -> Result<u64, String> {
        let _writer = self.selection_writes.lock().await;
        if fresh.access != AuxSelectionAccess::Controls
            && self.ready_round(fresh.client.instance).number != fresh.original.ready_round
        {
            return Err("当前对局已变化，请重新查看状态。".into());
        }
        let generation =
            {
                let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
                if state.art_client.as_ref().is_none_or(|client| {
                    client.instance != fresh.client.instance || !client.alive()
                }) {
                    return Err("当前连接或对局状态已变化，请重新查看。".into());
                }
                state
                    .claim_manual_aux_selection(
                        fresh.generation,
                        fresh.client.instance,
                        &fresh.original,
                        fresh.access,
                    )
                    .ok_or("当前连接或对局状态已变化，请重新查看。")?
            };
        let target = fresh
            .client
            .target()
            .map_err(|_| "客户端已断开，请重新连接。")?;
        self.transport
            .apply_aux_champ_select_action(&target, action)
            .await
            .map_err(|error| format!("客户端操作失败：{error}"))?;
        self.refresh_soon();
        Ok(generation)
    }

    async fn aux_charity_reroll(&self) -> Result<Value, String> {
        let (client, generation, original) = self.aux_snapshot()?;
        let fresh = self
            .fresh_aux_selection(client, generation, original, AuxSelectionAccess::Controls)
            .await?;
        validate_reroll(&fresh.current)?;
        let held_champion = fresh
            .current
            .champion_id
            .ok_or("当前没有已选择的英雄，无法执行慈善重随。")?;
        let generation = self
            .apply_aux_selection_action(&fresh, AuxChampSelectAction::Reroll)
            .await?;

        let result = match self
            .fresh_aux_selection(
                Arc::clone(&fresh.client),
                generation,
                fresh.original.clone(),
                AuxSelectionAccess::Controls,
            )
            .await
        {
            Ok(after) => match validate_return_swap(&after, held_champion) {
                Ok(()) => match self
                    .apply_aux_selection_action(
                        &after,
                        AuxChampSelectAction::BenchSwap {
                            champion_id: held_champion,
                        },
                    )
                    .await
                {
                    Ok(_) => json!({"rerolled":true,"grabbedBack":true}),
                    Err(error) => json!({"rerolled":true,"grabbedBack":false,"swapReason":error}),
                },
                Err(error) => json!({"rerolled":true,"grabbedBack":false,"swapReason":error}),
            },
            Err(error) => json!({"rerolled":true,"grabbedBack":false,"swapReason":error}),
        };
        Ok(result)
    }

    pub(crate) async fn resize_client_window(&self, width: u32, height: u32) -> Result<(), String> {
        let client = self.selected_client().ok_or("请先连接英雄联盟客户端。")?;
        let target = client.target().map_err(|_| "客户端已断开，请重新连接。")?;
        let zoom = self
            .transport
            .read_window_zoom(&target)
            .await
            .map_err(|_| "无法读取客户端窗口缩放比例，请重试。")?;
        if self
            .selected_client()
            .is_none_or(|current| current.instance != client.instance)
        {
            return Err("当前连接的客户端已变更，请重试。".into());
        }
        tauri::async_runtime::spawn_blocking(move || {
            crate::windows_tools::resize_league_client_window(&client, width, height, zoom)
        })
        .await
        .map_err(|_| "窗口调整失败。".to_owned())?
    }

    pub(crate) async fn read_live_self(
        &self,
        game_id: u64,
        champion_id: u32,
        tickets: &[u64],
    ) -> Result<Value, &'static str> {
        const UNCONFIRMED: &str = "无法确认当前对局或本人英雄。";
        const CHANGED: &str = "当前对局或登录账号已变化，请重新打开。";
        let _read = self
            .live_profile_read
            .try_lock()
            .map_err(|_| "正在读取本人资料。")?;
        let (session, client) = {
            let state = self.state.lock().map_err(|_| UNCONFIRMED)?;
            let session = state
                .live_self_session(game_id, champion_id)
                .ok_or(UNCONFIRMED)?;
            let client = state
                .art_client
                .as_ref()
                .filter(|client| client.instance == session.instance)
                .ok_or(UNCONFIRMED)?;
            (session, Arc::clone(client))
        };
        let same_snapshot = || {
            self.state.lock().is_ok_and(|state| {
                state.live_self_session(game_id, champion_id).as_ref() == Some(&session)
            })
        };

        let target = client.target().map_err(|_| UNCONFIRMED)?;
        if !self
            .verify_live_self(&target, &session, game_id, champion_id, None)
            .await
            || !same_snapshot()
        {
            return Err(UNCONFIRMED);
        }
        let data = self
            .transport
            .read_live_self_data(&target, &session.player, &session.shard)
            .await
            .map_err(|_| "暂时无法读取本人资料。")?;

        let target = client.target().map_err(|_| CHANGED)?;
        if !same_snapshot()
            || !self
                .verify_live_self(&target, &session, game_id, champion_id, None)
                .await
            || !client.alive()
            || !same_snapshot()
        {
            return Err(CHANGED);
        }
        self.attach_live_analysis(game_id, &session, None, tickets, data)
    }

    async fn verify_live_self(
        &self,
        target: &LcuTarget<'_>,
        session: &HistorySession,
        game_id: u64,
        champion_id: u32,
        expected_lineup: Option<&Value>,
    ) -> bool {
        tokio::time::timeout(
            Duration::from_millis(1500),
            join3(
                self.transport.read_phase(target),
                self.transport.read_gameflow_session(target),
                self.transport.read_player_search_shard(target, &session.player),
            ),
        )
        .await
        .is_ok_and(|(phase, flow, shard)| {
            matches!(phase, Ok(Some(phase)) if phase == "InProgress")
                && matches!(flow, Ok(Some(flow))
                    if flow.confirms_live_self(game_id, champion_id, &session.player)
                        && expected_lineup.is_none_or(|lineup| {
                            flow.renderer_view(Some(&session.player)).get("lineup") == Some(lineup)
                        }))
                && shard.is_ok_and(|shard| shard == session.shard)
        })
    }

    pub(crate) async fn read_player_tab(
        &self,
        app: &AppHandle,
        request: PlayerTabRead,
    ) -> Result<Value, String> {
        let (session, client) = {
            let state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
            let session = state
                .history_session()
                .ok_or("请启动并登录英雄联盟客户端。")?;
            let client = state
                .art_client
                .as_ref()
                .filter(|client| client.instance == session.instance)
                .ok_or("客户端已断开，请重新连接。")?;
            if request.detail_id().is_some_and(|id| {
                !state.history_access.as_ref().is_some_and(|history| {
                    history.session == session && history.game_ids.contains(&id)
                })
            }) {
                return Err("请先加载这场对局所在的战绩页。".into());
            }
            (session, Arc::clone(client))
        };
        let target = client.target().map_err(|_| "客户端已断开，请重新连接。")?;
        let data = self
            .transport
            .read_player_tab(&target, &request, &session.player, &session.shard)
            .await
            .map_err(|error| match error {
                LcuError::Timeout => "读取战绩或玩家资料超时，请重试。",
                LcuError::AuthenticationRejected => "当前客户端拒绝读取该玩家的资料或战绩。",
                LcuError::UnexpectedStatus(404) => "客户端没有返回所请求的资料，请稍后重试。",
                _ => "读取战绩或玩家资料失败，请检查客户端连接后重试。",
            })?;
        // The active snapshot is polled. Verify the session at the LCU again
        // before showing results or admitting detail IDs from the page.
        if !self
            .transport
            .read_player_search_shard(&target, &session.player)
            .await
            .is_ok_and(|observed| observed == session.shard)
        {
            return Err("无法确认当前登录账号，请重新查询。".into());
        }
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        if !client.alive() || state.history_session().as_ref() != Some(&session) {
            return Err("客户端或登录账号已变更，请重新查询。".into());
        }
        if request.is_page() {
            state.retry_missing_history_art(app);
            if state
                .history_access
                .as_ref()
                .is_none_or(|history| history.session != session)
            {
                state.history_access = Some(HistoryAccess {
                    session,
                    game_ids: VecDeque::new(),
                });
            }
            let history = state.history_access.as_mut().expect("active history");
            if let Some(games) = data["games"]["games"].as_array() {
                for id in games.iter().filter_map(|game| game["gameId"].as_u64()) {
                    if !history.game_ids.contains(&id) {
                        history.game_ids.push_back(id);
                    }
                }
                history
                    .game_ids
                    .drain(..history.game_ids.len().saturating_sub(1000));
            }
        }
        Ok(data)
    }

    pub(crate) fn replace_room_options(
        &self,
        app: &AppHandle,
        options: RoomOptions,
    ) -> Result<(), &'static str> {
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        if state.room_flow.options != options {
            state.room_flow.options = options;
            let state = &mut *state;
            state.snapshot.observe_room(&mut state.room_flow);
            state.publish_room(app);
            state.generation += 1;
            self.refresh_soon();
        }
        Ok(())
    }

    pub(crate) fn cancel_room_timer(
        &self,
        app: &AppHandle,
        action: crate::lcu::RoomAction,
    ) -> Result<(), &'static str> {
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        state.room_flow.cancel(action);
        state.publish_room(app);
        self.refresh_soon();
        Ok(())
    }

    pub(crate) fn replace_aram_options(
        &self,
        app: &AppHandle,
        options: AramOptions,
    ) -> Result<(), &'static str> {
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        state.aram_options = options;
        state.aram.cancel();
        state.publish_draft(app);
        state.generation += 1;
        self.refresh_soon();
        Ok(())
    }

    pub(crate) fn aram_state(&self) -> Result<(u64, Value), &'static str> {
        let state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        Ok((state.revision, state.draft_fields()))
    }

    pub(crate) fn pause_aram(&self, app: &AppHandle, paused: bool) -> Result<(), &'static str> {
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        if state.aram_paused != paused {
            state.aram_paused = paused;
            state.aram.cancel();
            state.generation += 1;
            state.publish_draft(app);
            self.refresh_soon();
        }
        Ok(())
    }

    pub(crate) async fn lookup_player(&self, shard: &str, input: &str) -> Result<Value, String> {
        let (instance, own_puuid, generation) = {
            let state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
            let active = state
                .snapshot
                .active
                .as_ref()
                .ok_or("请启动并登录英雄联盟客户端。")?;
            let own_puuid = active.summoner["puuid"]
                .as_str()
                .ok_or("请登录英雄联盟客户端后查询。")?;
            if active
                .shard
                .as_ref()
                .is_none_or(|active| active.sgp_server_id != shard)
            {
                return Err("当前区服不可用，请检查客户端登录状态。".to_owned());
            }
            (active.instance, own_puuid.to_owned(), state.generation)
        };
        let local = tauri::async_runtime::spawn_blocking(move || {
            discover_clients()
                .ok()?
                .into_iter()
                .find(|client| client.instance == instance)
        })
        .await
        .map_err(|_| "无法读取当前客户端。")?
        .ok_or("客户端已退出，请重新连接。")?;
        let target = local.target().map_err(|error| error.to_string())?;
        let result = tokio::time::timeout(
            Duration::from_secs(8),
            self.transport
                .lookup_player(&target, &own_puuid, Some(shard), input),
        )
        .await
        .map_err(|_| "玩家查询超时，请重试。")?
        .map_err(|error| error.to_string())?;
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        let same_account = state.snapshot.active.as_ref().is_some_and(|active| {
            active.instance == instance
                && active.summoner["puuid"].as_str() == Some(own_puuid.as_str())
                && active
                    .shard
                    .as_ref()
                    .is_some_and(|current| current.sgp_server_id == shard)
        });
        if state.generation != generation || !same_account || !local.alive() {
            return Err("客户端或登录账号已变更，请重新查询。".to_owned());
        }
        let mut result = serde_json::to_value(result).map_err(|error| error.to_string())?;
        // Use the same canonical UUID as the verified live card, keeping the
        // original casing of the client's profile in the search response.
        state.note_search = result["puuid"]
            .as_str()
            .filter(|id| result["privacy"] == "PUBLIC" && !id.eq_ignore_ascii_case(&own_puuid))
            .and_then(|id| Some((state.history_session()?, id.to_ascii_lowercase())));
        if state.note_search.is_some() {
            state.note_search_ticket += 1;
            result["noteTicket"] = Value::from(state.note_search_ticket);
        }
        Ok(result)
    }

    pub(crate) fn set_auto_connect(&self, enabled: bool) -> Result<(), &'static str> {
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        if state.auto_connect != enabled {
            state.auto_connect = enabled;
            if enabled {
                state.manually_disconnected = false;
            }
            state.generation += 1;
            self.wake.notify_one();
        }
        Ok(())
    }

    pub(crate) fn select(
        &self,
        app: &AppHandle,
        selection: Option<ClientInstance>,
    ) -> Result<(), &'static str> {
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        if selection.is_some_and(|client| !state.snapshot.known_clients.contains(&client)) {
            return Err("客户端已退出或尚未完成检测。");
        }
        state.generation += 1;
        state.manual_client = selection;
        state.manually_disconnected = selection.is_none();
        state.art_client = None;
        state.confirmed_draft_mode = None;
        state.draft_retirement = DraftRetirement::default();
        state.history_access = None;
        state.aram_paused = false;
        state.aram.reset();
        state.publish_draft(app);
        state
            .room_flow
            .observe(None, Instant::now(), epoch_millis());
        state.publish_room(app);
        let previous = Snapshot {
            active: state.snapshot.active.take(),
            known_clients: state.snapshot.known_clients.clone(),
        };
        state.revision += 1;
        publish_changes(app, &previous, &state.snapshot, state.revision);
        state.refresh_game_data(app);
        self.wake.notify_one();
        Ok(())
    }

    fn ready_round(&self, instance: ClientInstance) -> lcu_events::ReadyRound {
        self.ready_event_watch.lock().ok().and_then(|watch| {
            let watch = watch.as_ref().filter(|w| w.instance == instance)?;
            watch.rounds.lock().ok().map(|rounds| rounds.current())
        }).unwrap_or_default()
    }

    fn next_ready_poll(&self, now: Instant) -> Option<Duration> {
        let watch = self.ready_event_watch.lock().ok()?;
        let rounds = watch.as_ref()?.rounds.lock().ok()?;
        rounds.next_ready_poll(now)
    }

    fn verify_ready_read(
        &self,
        instance: ClientInstance,
        before: lcu_events::ReadyRound,
        read: Option<lcu_events::ReadyHttpRead>,
    ) -> (lcu_events::ReadyRound, bool) {
        if let Ok(watch) = self.ready_event_watch.lock() {
            if let Some(watch) = watch.as_ref().filter(|watch| watch.instance == instance) {
                if let Ok(mut rounds) = watch.rounds.lock() {
                    let verified = read.is_some_and(|read| rounds.confirm_http(before, read));
                    return (rounds.current(), verified);
                }
            }
        }
        let after = lcu_events::ReadyRound::default();
        let in_progress = matches!(
            read,
            Some(lcu_events::ReadyHttpRead::Pending | lcu_events::ReadyHttpRead::Answered)
        );
        (after, in_progress && before == after)
    }

    async fn read_aux_room(
        &self,
        target: &LcuTarget<'_>,
        instance: ClientInstance,
        phase: &str,
        enabled: bool,
        before: lcu_events::ReadyRound,
    ) -> RoomReads {
        if !enabled || !matches!(phase, "Lobby" | "Matchmaking" | "ReadyCheck") {
            return RoomReads::default();
        }
        let direct_ready = async {
            if phase != "ReadyCheck" {
                return None;
            }
            optional_lcu(self.transport.read_aux_ready_check(target))
                .await
        };
        let (lobby, search_result, direct_ready) = join3(
            optional_lcu(self.transport.read_aux_lobby(target)),
            optional_lcu(self.transport.read_aux_matchmaking(target)),
            direct_ready,
        )
        .await;
        let search_read = search_result.is_some();
        let mut search = search_result.flatten().filter(Value::is_object);
        use lcu_events::ReadyHttpRead;
        let read = if phase == "Matchmaking" {
            Some(ReadyHttpRead::Matchmaking)
        } else {
            direct_ready
                .as_ref()
                .and_then(Option::as_ref)
                .filter(|ready| ready["state"] == "InProgress")
                .and_then(|ready| match ready["playerResponse"].as_str() {
                    Some("None") => Some(ReadyHttpRead::Pending),
                    Some("Accepted" | "Declined") => Some(ReadyHttpRead::Answered),
                    _ => None,
                })
        };
        let (after, ready_verified) = self.verify_ready_read(instance, before, read);
        if phase == "ReadyCheck" {
            if ready_verified {
                // The nested search result can still hold the previous round's answer.
                search.get_or_insert_with(|| json!({}))["readyCheck"] =
                    direct_ready.flatten().expect("verified ready response");
            } else if after.closed || before != after || direct_ready.is_some() {
                if let Some(search) = &mut search {
                    search["readyCheck"] = Value::Null;
                }
            }
        }
        RoomReads {
            lobby: lobby.flatten(),
            search,
            search_read,
            ready_round: after.number,
            ready_verified,
        }
    }

    fn note_draft_exit(
        &self,
        instance: ClientInstance,
        generation: u64,
        phase: &str,
        flow: Option<&GameflowSession>,
        player: Option<&str>,
        reads: Option<&RoomReads>,
        activity: Option<&AuxActivity>,
        draft_absent: bool,
    ) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.generation != generation {
            return;
        }
        let retired = state.retired_game_ids(instance, player);
        let retirement = &mut state.draft_retirement;
        let Some(draft) = retirement.last_open.as_ref().filter(|draft| {
            draft.instance == instance && player == Some(draft.player.as_str())
        }) else {
            retirement.requeue_read = None;
            return;
        };
        let mut requeue_read = retirement.requeue_read
            .filter(|(observed_generation, _)| *observed_generation == generation)
            .map(|(_, observed_at)| observed_at);
        if draft_exit_is_confirmed(phase, draft, flow, reads, activity, draft_absent, &retired, &mut requeue_read) {
            retirement.retire_open();
        } else {
            retirement.requeue_read = requeue_read.map(|read_at| (generation, read_at));
        }
    }

    async fn sample(
        &self,
        client: &LocalClient,
        generation: u64,
        demand: CompanionDemand,
        previous_chart: Option<ResgTarget>,
        previous_shard: Option<(String, PlayerSearchShard)>,
        automate: bool,
    ) -> Result<Option<Sample>, LcuError> {
        if !client.alive() {
            return Ok(None);
        }
        let target = client.target()?;
        let room_enabled = self
            .state
            .lock()
            .is_ok_and(|s| s.room_flow.options.search || s.room_flow.options.accept);
        let ready_before = self.ready_round(client.instance);
        let phase_read = self.transport.read_phase(&target);
        let summoner_read = self.transport.read_current_summoner(&target);
        tokio::pin!(phase_read, summoner_read);
        let first = Duration::from_millis(750);
        let (session, direct, summoner) = join3(
            optional_lcu(self.transport.read_gameflow_session(&target)),
            tokio::time::timeout(first, &mut phase_read),
            tokio::time::timeout(first, &mut summoner_read),
        )
        .await;
        let flow_snapshot = session.flatten();
        let flow = flow_snapshot.as_ref();
        let flow_is_draft = demand.reads_aux_selection("", flow);
        let (event_phase, event_draft) = if demand.aux {
            self.draft_event(client.instance)
        } else {
            (false, None)
        };
        // A missing endpoint can only be replaced by other fresh evidence from this client.
        // Keep the usual request deadline in other modes and propagate authentication failures.
        let direct = match direct {
            Ok(result) => result,
            Err(_) if flow_is_draft || event_phase => Err(LcuError::Timeout),
            Err(_) => phase_read.await,
        };
        let direct = aux_sample_read(direct, flow_is_draft || event_phase)?;
        let direct_phase = direct.as_deref().filter(|phase| !phase.is_empty());
        let early_player = match &summoner {
            Ok(Ok(Some(player))) => Some(player.puuid.as_str()),
            _ => None,
        };
        let opening_event = event_draft.as_deref()
            .and_then(|draft| aux_activity::opening_event_is_current(draft, early_player, flow));
        let phase_from_event = event_phase && match (direct_phase, opening_event) {
            (None | Some("ReadyCheck" | "Matchmaking"), Some(is_current)) => is_current,
            (None, None) => true,
            (Some("ReadyCheck" | "Matchmaking"), None) => flow.is_none()
                && event_draft.as_deref().is_some_and(|draft| {
                    draft["gameId"].as_u64().is_some_and(|id| id > 0)
                        && draft["queueId"].as_u64().and_then(AramMode::from_queue_id).is_some()
                }),
            _ => false,
        };
        let raw_phase = if phase_from_event { "ChampSelect" } else { direct_phase.unwrap_or("") };
        let phase = match raw_phase {
            phase if !phase.is_empty() => phase,
            _ if flow_is_draft && flow.is_some_and(|game| game.phase == "ReadyCheck") => "ReadyCheck",
            _ if flow_is_draft => "ChampSelect",
            _ => return Ok(None),
        };
        let read_aux_draft = demand.reads_aux_selection(raw_phase, flow);
        let summoner = match summoner {
            Ok(result) => result,
            Err(_) if read_aux_draft => Err(LcuError::Timeout),
            Err(_) => summoner_read.await,
        };
        let summoner = aux_sample_read(summoner, read_aux_draft)?;
        let player = summoner.as_ref().map(|player| player.puuid.as_str());
        let session = flow_snapshot
            .as_ref()
            .filter(|session| session.phase == raw_phase);
        let mut shard = None;
        if let Some(player) = summoner.as_ref() {
            shard = if let Some((_, shard)) =
                previous_shard.filter(|(puuid, _)| *puuid == player.puuid)
            {
                Some(shard)
            } else {
                tokio::time::timeout(
                    Duration::from_millis(550),
                    self.transport
                        .read_player_search_shard(&target, &player.puuid),
                )
                .await
                .ok()
                .and_then(Result::ok)
            };
        }
        let select = async {
            if !demand.reads_selection(raw_phase, flow, automate) {
                return Ok((None, false, false));
            }
            let sample = tokio::time::timeout(first, self.transport.read_champ_select(&target))
                .await
                .unwrap_or(Err(LcuError::Timeout));
            let draft_absent = sample.as_ref().is_ok_and(Value::is_null);
            let live = if read_aux_draft {
                aux_sample_read(sample.map(Some), true)?
            } else {
                sample.ok()
            }.filter(|value| value.as_object().is_some_and(|draft| !draft.is_empty()));
            if live.is_some() || !read_aux_draft || raw_phase != "ChampSelect" {
                return Ok((live, false, draft_absent));
            }
            let cached = self.draft_event(client.instance).1.filter(|draft| {
                aux_activity::opening_event_is_current(draft, player, flow).unwrap_or(true)
            });
            Ok((cached.as_deref().cloned(), cached.is_some(), draft_absent))
        };
        let own_champion = async {
            if read_aux_draft && raw_phase != "Lobby" {
                self.read_aux_current_champion(&target).await
            } else {
                None
            }
        };
        let (selection, current_champion, reads) = join3(
            select,
            own_champion,
            self.read_aux_room(&target, client.instance, raw_phase, demand.aux || room_enabled, ready_before),
        ).await;
        let (selection, selection_from_event, draft_absent) = selection?;
        let presentation_only = selection_from_event || phase_from_event;
        let live_selection = selection.as_ref().filter(|_| !presentation_only);
        let (previous_game_mode, accepted_ready_mode, draft_mode_conflicted, retired_game_ids, allow_unconfirmed_attachment) = if demand.aux {
            let mut state = self.state.lock().ok().filter(|state| state.generation == generation);
            if let Some(state) = state.as_deref_mut() {
                state.draft_retirement.retain_owner(client.instance, player);
            }
            let retired_game_ids = state.as_ref()
                .map_or([None; RETIRED_GAME_LIMIT], |state| state.retired_game_ids(client.instance, player));
            let allow_unconfirmed_attachment = state.as_ref().is_some_and(|state| {
                let game_id = live_selection.and_then(|draft| draft["gameId"].as_u64());
                state.draft_retirement.allows_unconfirmed_attachment(game_id)
            });
            let (previous, accepted, conflicted) = state.as_ref().map_or(
                (None, None, false),
                |state| state.draft_mode_context(client.instance, player, flow, selection.as_ref(), ready_before.number),
            );
            (previous, accepted, conflicted, retired_game_ids, allow_unconfirmed_attachment)
        } else {
            (None, None, false, [None; RETIRED_GAME_LIMIT], false)
        };
        let companions = demand.targets(
            client.instance,
            session,
            live_selection,
            summoner.as_ref().map(|player| player.puuid.as_str()),
            previous_chart,
        );
        let extras = if demand.aux && raw_phase == "ChampSelect" {
            if let Some(select) = selection.as_ref().filter(|select| {
                !presentation_only || aux_activity::opening_event_is_current(select, player, flow) == Some(true)
            }) {
                self.transport
                    .read_aux_selection_extras(&target, select)
                    .await
                    .ok()
            } else {
                None
            }
        } else {
            None
        };
        let activity = AuxActivity::project_observed(
            raw_phase,
            flow_snapshot.as_ref(),
            reads.lobby.as_ref(),
            reads.search.as_ref(),
            AuxSelectionObservation {
                session: selection.as_ref(),
                extras: extras.as_ref(),
                current_champion,
                player,
                previous_game_mode,
                accepted_ready_mode,
                ready_verified: reads.ready_verified,
                ready_round: if raw_phase == "ReadyCheck" {
                    reads.ready_round
                } else {
                    ready_before.number
                },
                retired_game_ids,
                presentation_only,
                allow_unconfirmed_attachment,
            },
        );
        if demand.aux {
            self.note_draft_exit(
                client.instance,
                generation,
                raw_phase,
                flow,
                player,
                Some(&reads),
                Some(&activity),
                draft_absent,
            );
        }
        let room = reads.sample(
            client.instance,
            summoner.as_ref().map(|s| s.puuid.as_str()),
            &activity,
        );
        let room_unconfirmed = matches!(activity, AuxActivity::Unconfirmed)
            || (room.is_none()
                && activity
                    .view()
                    .is_some_and(|view| view.phase != AuxPhase::ChampSelect));
        let aux_activity = if demand.aux {
            activity
        } else {
            AuxActivity::Inactive
        };
        let post_game_queue = post_game::queue_identity(session);
        let gameflow_view = session.map_or(Value::Null, |game| game.renderer_view(player));
        let use_for_automation = automate && live_selection.is_some() && session.is_some();
        Ok(client.alive().then(|| {
            let client = ActiveClient {
                instance: client.instance,
                phase: phase.to_owned(),
                session: gameflow_view,
                post_game_queue,
                summoner: json!(summoner),
                companions,
                aux_activity,
                draft_mode_conflicted,
                room,
                room_unconfirmed,
                shard,
            };
            let selection = if use_for_automation {
                flow_snapshot.zip(selection)
            } else {
                None
            };
            Sample { client, selection }
        }))
    }

    async fn still_playing(&self, client: &LocalClient, generation: u64) -> bool {
        let complete = self.state.lock().is_ok_and(|state| {
            state.generation == generation && state.snapshot.complete_game()
        });
        if !complete {
            return false;
        }
        let Ok(target) = client.target() else { return false };
        let phase = tokio::time::timeout(
            Duration::from_millis(350),
            self.transport.read_phase(&target),
        ).await;
        matches!(phase, Ok(Ok(Some(phase))) if phase == "InProgress")
    }

    async fn refresh(&self, app: &AppHandle, demand: CompanionDemand, ordinary_tick: bool) {
        let (generation, manual, connected, auto_connect, previous_chart, previous_shard, options) = {
            let Ok(state) = self.state.lock() else {
                return;
            };
            (
                state.generation,
                state.manual_client,
                state.snapshot.active.as_ref().map(|client| client.instance),
                state.auto_connect && !state.manually_disconnected,
                state
                    .snapshot
                    .active
                    .as_ref()
                    .and_then(|client| client.companions.resg),
                state.snapshot.active.as_ref().and_then(|client| {
                    Some((
                        client.summoner["puuid"].as_str()?.to_owned(),
                        client.shard.clone()?,
                    ))
                }),
                (!state.aram_paused && state.aram_options.any_enabled())
                    .then(|| state.aram_options.clone()),
            )
        };
        let clients = self.discover_clients_for_refresh().await;
        let find_client = |instance| clients.iter().find(|client| client.instance == instance);
        let candidate = if let Some(selection) = manual {
            find_client(selection)
        } else {
            connected
                .and_then(find_client)
                .or_else(|| (auto_connect && clients.len() == 1).then(|| &clients[0]))
        };
        // Subscribe as soon as discovery identifies the intended client. A running
        // client may have passed ReadyCheck before this process sees its first HTTP response.
        self.ensure_ready_event_watch(candidate, generation, demand.aux);
        // Keep discovery, port ownership and a fresh phase read on every tick. Only skip
        // repeated profile and team reads in a complete, unchanged background game.
        if ordinary_tick && self.background_game.load(Ordering::Acquire) && clients.len() == 1 {
            if let Some(client) = candidate.filter(|c| Some(c.instance) == connected) {
                if self.still_playing(client, generation).await {
                    return;
                }
            }
        }
        let sample = match candidate {
            Some(client) => tokio::time::timeout(
                Duration::from_secs(4),
                self.sample(
                    client,
                    generation,
                    demand,
                    previous_chart,
                    previous_shard.filter(|_| Some(client.instance) == connected),
                    options.is_some(),
                ),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .flatten(),
            None => None,
        };
        let (active, selection) = match sample {
            Some(sample) => (Some(sample.client), sample.selection),
            None => (None, None),
        };
        let mut known_clients: Vec<_> = clients.iter().map(|client| client.instance).collect();
        known_clients.sort_unstable();
        let snapshot = Snapshot {
            known_clients,
            active,
        };
        let due = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            if state.generation != generation {
                return;
            }
            // An unavailable status read clears the view, but the selected
            // client can still be running and ready on the next sample.
            if state.manual_client
                .is_some_and(|client| !snapshot.known_clients.contains(&client))
            {
                state.manual_client = None;
            }
            let due = state.apply_snapshot(app, snapshot, candidate.cloned());
            state.refresh_game_data(app);
            if state
                .snapshot
                .active
                .as_ref()
                .is_none_or(|client| client.phase != "ChampSelect")
            {
                state.aram.reset();
            } else if selection.is_none() {
                state.aram.cancel();
            }
            due
        };
        if let (Some(action), Some(client)) = (due, candidate) {
            self.dispatch_due_room(app, client, generation, action)
                .await;
        }
        if let Some(client) = candidate {
            self.schedule_automation(app, client, generation);
            if let Some(turn) = self.post_game_turn(client.instance) {
                let app = app.clone();
                let client = Arc::clone(client);
                tauri::async_runtime::spawn(async move {
                    app.state::<ClientRuntime>()
                        .process_post_game(&app, &client, generation, turn)
                        .await;
                });
            }
        }
        if let (Some(client), Some(options), Some((flow, select))) = (candidate, options, selection)
        {
            self.automate_aram(generation, client, &flow, &select, &options)
                .await;
        }
        if let Ok(mut state) = self.state.lock() {
            state.publish_draft(app);
        }
    }

    async fn discover_clients_for_refresh(&self) -> Vec<Arc<LocalClient>> {
        #[cfg(test)]
        if let Some(clients) = self
            .fixture_clients
            .lock()
            .ok()
            .and_then(|clients| clients.clone())
        {
            return clients;
        }
        tauri::async_runtime::spawn_blocking(discover_clients)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
            .into_iter()
            .map(Arc::new)
            .collect()
    }

    async fn dispatch_due_room(
        &self,
        app: &AppHandle,
        client: &LocalClient,
        generation: u64,
        action: crate::lcu::RoomAction,
    ) {
        let result = self.write_room(client, action, generation, true).await;
        let retry_read = matches!(result, Ok(false)) && action == RoomAction::AcceptReadyCheck;
        if let Err(error) = result {
            let event = if action == crate::lcu::RoomAction::AcceptReadyCheck {
                "error-accept-match"
            } else {
                "error-matchmaking"
            };
            for label in ["main", "aux"] {
                if let Some(window) = app.get_webview_window(label) {
                    let _ = emit(&window, room_flow::NAMESPACE, event, json!([error]));
                }
            }
        }
        if let Ok(mut state) = self.state.lock() {
            if state.generation == generation && !retry_read {
                state.room_flow.cancel(action);
            }
            state.publish_room(app);
        }
    }

    pub(crate) async fn guarded_room_write(
        &self,
        client: &LocalClient,
        action: crate::lcu::RoomAction,
        generation: u64,
    ) -> Result<(), String> {
        self.write_room(client, action, generation, false)
            .await
            .map(|_| ())
    }

    async fn write_room(
        &self,
        client: &LocalClient,
        action: crate::lcu::RoomAction,
        generation: u64,
        automatic: bool,
    ) -> Result<bool, String> {
        let _writer = self.room_writes.lock().await;
        let same_client = |state: &RuntimeState| {
            state.generation == generation
                && state.art_client.as_ref().is_some_and(|verified| {
                    verified.instance == client.instance && verified.alive()
                })
        };
        let expected = {
            let state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
            state
                .snapshot
                .active
                .as_ref()
                .filter(|_| same_client(&state))
                .and_then(|a| a.room.clone())
        };
        let stale = || {
            if automatic {
                Ok(false)
            } else {
                Err("房间或准备确认状态已改变，请重新查看。".to_string())
            }
        };
        let Some(expected) = expected else {
            return stale();
        };
        let target = client.target().map_err(|e| e.to_string())?;
        let ready_before = self.ready_round(client.instance);
        let phase = self
            .transport
            .read_phase(&target)
            .await
            .map_err(|e| e.to_string())?;
        let Some(phase) = phase else {
            return stale();
        };
        let (summoner, flow, reads) = join3(
            self.transport.read_current_summoner(&target),
            optional_lcu(self.transport.read_gameflow_session(&target)),
            self.read_aux_room(&target, client.instance, &phase, true, ready_before),
        )
        .await;
        if matches!(action, RoomAction::AcceptReadyCheck | RoomAction::DeclineReadyCheck)
            && !reads.ready_verified
        {
            return stale();
        }
        let summoner = summoner.map_err(|e| e.to_string())?;
        let activity = AuxActivity::project_observed(
            &phase,
            flow.flatten().as_ref(),
            reads.lobby.as_ref(),
            reads.search.as_ref(),
            AuxSelectionObservation::default(),
        );
        let fresh = reads.sample(
            client.instance,
            summoner.as_ref().map(|s| s.puuid.as_str()),
            &activity,
        );
        let Some(fresh) = fresh.filter(|s| expected.same_room(s) && s.allows(action)) else {
            return stale();
        };
        {
            let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
            let round = self.ready_round(client.instance);
            if !same_client(&state) || !fresh.round_is_current(round.number, round.closed)
                || !state.room_flow.current(&fresh, action, automatic) {
                return stale();
            }
            state.room_flow.mark_sent(action);
        }
        let result = self.transport.apply_room_action(&target, action).await;
        if result.is_err() {
            if let Ok(mut state) = self.state.lock() {
                state.room_flow.manual_retry_after_error(&fresh, action);
            }
        }
        self.refresh_soon();
        result.map(|_| true).map_err(|e| e.to_string())
    }

    async fn automate_aram(
        &self,
        generation: u64,
        client: &LocalClient,
        flow: &GameflowSession,
        select: &Value,
        options: &AramOptions,
    ) {
        let cancel = |failed_step| {
            if let Ok(mut state) = self.state.lock() {
                if state.generation == generation {
                    if matches!(failed_step, Some(ScheduledStep::Trade { .. })) {
                        state.aram.cancel_trade();
                    } else {
                        state.aram.cancel();
                    }
                }
            }
        };
        let Some(scope) = SelectionScope::from_sample(client.instance, flow, select) else {
            return cancel(None);
        };
        let owner = self.state.lock().ok().and_then(|state| {
            let (instance, owner) = state.snapshot.selection_owner()?;
            (instance == client.instance).then(|| owner.to_owned())
        });
        let Some(owner) = owner.filter(|owner| scope.matches_player(select, owner)) else {
            return cancel(None);
        };
        let expected_owner = Some((client.instance, owner.as_str()));
        let Ok(target) = client.target() else {
            return cancel(None);
        };
        let Ok(Ok(mut lists)) = tokio::time::timeout(
            Duration::from_millis(1200),
            self.transport.read_selection_lists(
                &target,
                options,
                select["allowSubsetChampionPicks"] == true,
            ),
        )
        .await
        else {
            return cancel(None);
        };
        if options.want_trade() && select["benchEnabled"] == true {
            lists.incoming_trade = tokio::time::timeout(
                Duration::from_millis(250),
                self.transport.read_champion_trade(&target),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .flatten();
        }
        let due = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            if !state.scheduled_selection_generation_is_current(generation)
                || state.snapshot.selection_owner() != expected_owner
            {
                return;
            }
            state
                .aram
                .observe(scope, flow, select, &lists, options, Instant::now())
        };
        let Some(due) = due else {
            return;
        };
        let latest = tokio::time::timeout(Duration::from_millis(650), async {
            let (phase, summoner) = join(
                self.transport.read_phase(&target),
                self.transport.read_current_summoner(&target),
            )
            .await;
            let summoner = summoner?;
            if phase?.as_deref() != Some("ChampSelect")
                || known_puuid(summoner.as_ref().map(|player| player.puuid.as_str()))
                    != Some(owner.as_str())
            {
                return Ok(Value::Null);
            }
            let current_flow = if let ScheduledStep::Trade { offer, .. } = due.step {
                let Some(current_flow) = self.transport.read_gameflow_session(&target).await?
                else {
                    return Ok(Value::Null);
                };
                if current_flow.queue() != flow.queue()
                    || self.transport.read_champion_trade(&target).await? != Some(offer)
                {
                    return Ok(Value::Null);
                }
                Some(current_flow)
            } else {
                None
            };
            let latest = self.transport.read_champ_select(&target).await?;
            let latest_flow = current_flow.as_ref().unwrap_or(flow);
            if SelectionScope::from_sample(client.instance, latest_flow, &latest) != Some(due.scope)
                || !due.scope.matches_player(&latest, &owner)
            {
                return Ok(Value::Null);
            }
            Ok::<_, LcuError>(latest)
        })
        .await;
        let Ok(Ok(latest)) = latest else {
            return cancel(Some(due.step));
        };
        if !due.still_applies(select, &latest, &lists.subset) {
            return cancel(Some(due.step));
        }
        let Ok(target) = client.target() else {
            return cancel(None);
        };
        let _writer = self.selection_writes.lock().await;
        let authorized = self.state.lock().is_ok_and(|mut state| {
            state.scheduled_selection_generation_is_current(generation)
                && state.snapshot.selection_owner() == expected_owner
                && state.aram.mark_attempted(due)
        });
        if authorized {
            let _ = self.transport.apply_selection(&target, due.step).await;
        }
    }
}

fn draft_exit_is_confirmed(
    phase: &str,
    draft: &DraftIdentity,
    flow: Option<&GameflowSession>,
    reads: Option<&RoomReads>,
    activity: Option<&AuxActivity>,
    draft_absent: bool,
    retired_game_ids: &[Option<u64>],
    requeue_read: &mut Option<Instant>,
) -> bool {
    let recently_requeued = requeue_read.take()
        .is_some_and(|read_at| read_at.elapsed() <= REQUEUE_EVIDENCE_WINDOW);
    let is_exit_phase = |phase: &str| matches!(
        phase,
        "None" | "Lobby" | "Matchmaking" | "ReadyCheck" | "GameStart"
            | "InProgress" | "Reconnect" | "WaitingForStats" | "PreEndOfGame"
            | "EndOfGame" | "TerminatedInError"
    );
    if !is_exit_phase(phase)
        || activity.and_then(AuxActivity::view).is_some_and(|view| {
            view.phase == AuxPhase::ChampSelect && view.game_id == Some(draft.game_id)
        })
    {
        return false;
    }

    let eligible_flow = |flow: &GameflowSession| {
        flow.game_data.as_ref().is_none_or(|data| data.is_custom_game != Some(true))
            && if flow.queue().and_then(|queue| queue.id).is_some() {
                flow.queue_id().and_then(AramMode::from_queue_id).is_some()
            } else {
                QueueIdentity::from_lcu(None, flow.aux_game_mode()) != QueueIdentity::Other
            }
    };
    let flow_confirms_exit = flow.is_some_and(|flow| {
        let flow_game_id = flow.game_data.as_ref().and_then(|data| data.game_id);
        let game_id_matches = flow_game_id
            .filter(|&id| id > 0)
            .is_none_or(|id| id == draft.game_id);
        is_exit_phase(&flow.phase) && game_id_matches && eligible_flow(flow)
    });
    if flow.is_some_and(|flow| !eligible_flow(flow)) {
        return false;
    }

    let room_confirms_exit = reads.is_some_and(|reads| match phase {
        "Lobby" => reads.lobby.as_ref().is_some_and(|lobby| {
            lobby["gameConfig"]["queueId"].as_u64().and_then(AramMode::from_queue_id).is_some()
                && lobby["gameConfig"]["isCustom"] != true
                && lobby["members"].as_array().is_some_and(|members| {
                    members
                        .iter()
                        .any(|member| member["puuid"].as_str() == Some(&draft.player))
                })
        }),
        "Matchmaking" => reads.search_read && reads.search.as_ref().is_some_and(|search| {
            search["queueId"].as_u64().and_then(AramMode::from_queue_id).is_some()
        }),
        "ReadyCheck" => reads.ready_verified && reads.search.as_ref().is_some_and(|search| {
            search["queueId"].as_u64().and_then(AramMode::from_queue_id).is_some()
        }),
        _ => false,
    });
    if let Some(old) = flow.filter(|flow| flow.phase == "ChampSelect") {
        let old_game = old.game_data.as_ref().and_then(|data| data.game_id);
        if !old_game.is_some_and(|id| id == draft.game_id || retired_game_ids.contains(&Some(id))) {
            return false;
        }
        // Gameflow can lag on the draft ending here or on an earlier draft.
        // Use the previous search read once if the current search is unavailable.
        let requeued = match phase {
            "Matchmaking" => reads.is_some_and(|reads| {
                if room_confirms_exit && reads.search.as_ref().is_some_and(|search| search["searchState"] == "Searching") {
                    *requeue_read = Some(Instant::now());
                    return true;
                }
                recently_requeued && !reads.search_read && reads.lobby.as_ref().is_none_or(|lobby| {
                    let config = &lobby["gameConfig"];
                    config["isCustom"] != true && config["queueId"].as_u64()
                        .is_none_or(|id| AramMode::from_queue_id(id).is_some())
                })
            }),
            "Lobby" | "ReadyCheck" => room_confirms_exit,
            _ => false,
        };
        return requeued && draft_absent;
    }

    flow_confirms_exit || room_confirms_exit
}

async fn load_game_data(
    app: AppHandle,
    client: Arc<LocalClient>,
    ticket: u64,
    mut catalogs: Vec<GameDataEndpoint>,
) {
    let runtime = app.state::<ClientRuntime>();
    // A connected League client may still be preparing some of its game data.
    // Publish healthy catalogs promptly and retry only the ones that failed temporarily.
    for delay in [0, 350, 1000] {
        if catalogs.is_empty() {
            break;
        }
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        let Ok(target) = client.target() else {
            return;
        };
        let Ok(read) = runtime.transport.read_game_data(&target, &catalogs).await else {
            return;
        };
        let Ok(mut state) = runtime.state.lock() else {
            return;
        };
        if state.data_ticket != ticket || state.data_client != Some(client.instance) || !client.alive() {
            return;
        }
        if !read.fields.is_empty() {
            state.revision += 1;
            for (key, value) in read.fields {
                publish_property(&app, CLIENT, "gameData", &key, &value, state.revision);
                state.game_data.insert(key, value);
            }
        }
        catalogs.clear();
        catalogs.extend(read.unavailable.into_iter()
            .filter_map(|(endpoint, error)| error.can_retry().then_some(endpoint)));
    }
}

fn aux_champion_arg(value: &Value) -> Result<u32, String> {
    let id = value
        .as_u64()
        .and_then(|id| u32::try_from(id).ok())
        .filter(|&id| (1..100_000).contains(&id))
        .ok_or("无效的英雄 ID。")?;
    Ok(id)
}

fn aux_skin_arg(value: &Value) -> Result<u32, String> {
    value
        .as_u64()
        .and_then(|id| u32::try_from(id).ok())
        .filter(|&id| (1..1_000_000).contains(&id))
        .ok_or_else(|| "无效的皮肤 ID。".to_owned())
}

fn require_pickable(fresh: &FreshAuxSelection, champion_id: u32) -> Result<(), String> {
    if !fresh
        .extras
        .pickable_champion_ids
        .as_ref()
        .is_some_and(|ids| ids.contains(&champion_id))
    {
        return Err("无法确认该英雄当前可选，或该英雄已经被占用。".into());
    }
    if fresh.current.allow_subset_champion_picks
        && fresh.current.timer_phase.as_deref() == Some("BAN_PICK")
        && !fresh
            .extras
            .subset_champion_ids
            .as_ref()
            .is_some_and(|ids| ids.contains(&champion_id))
    {
        return Err("该英雄不在当前可选英雄子集内。".into());
    }
    Ok(())
}

fn validate_choose_champion(
    fresh: &FreshAuxSelection,
    champion_id: u32,
    complete: bool,
) -> Result<AuxChampSelectAction, String> {
    require_pickable(fresh, champion_id)?;
    let action_id = fresh.current.first_pick_action_id
        .ok_or("当前没有可操作的英雄选择动作，请稍后重试。")?;
    Ok(AuxChampSelectAction::Pick {
        action_id,
        champion_id,
        complete,
    })
}

fn validate_bench_swap(
    fresh: &FreshAuxSelection,
    champion_id: u32,
) -> Result<AuxChampSelectAction, String> {
    if (!fresh.original.selection_actionable || !fresh.current.selection_actionable)
        && (!fresh.original.bench.contains(&champion_id) || !fresh.current.bench.contains(&champion_id))
    {
        return Err("备战席已变化，请重新查看。".into());
    }
    let phase = fresh.current.timer_phase.as_deref();
    let phase_allows_swap = phase == Some("FINALIZATION")
        || (phase == Some("BAN_PICK") && fresh.current.allow_subset_champion_picks);
    if fresh.selection["benchEnabled"] != true || !phase_allows_swap {
        return Err("当前阶段不允许从备战席换取英雄。".into());
    }
    if fresh.current.champion_id == Some(champion_id) {
        return Err("该英雄已经是当前选择。".into());
    }
    require_pickable(fresh, champion_id)?;
    let in_bench = fresh.current.bench.contains(&champion_id);
    let in_subset = phase == Some("BAN_PICK")
        && fresh.current.allow_subset_champion_picks
        && fresh
            .extras
            .subset_champion_ids
            .as_ref()
            .is_some_and(|ids| ids.contains(&champion_id));
    if !in_bench && !in_subset {
        return Err("该英雄不在当前备战席或可选英雄子集中。".into());
    }
    Ok(AuxChampSelectAction::BenchSwap { champion_id })
}

fn validate_reroll(view: &AuxView) -> Result<(), String> {
    if !view.allow_rerolling || view.rerolls_remaining == 0 {
        return Err("客户端当前未明确支持重随或没有剩余次数。".into());
    }
    Ok(())
}

fn validate_skin(fresh: &FreshAuxSelection, skin_id: u32) -> Result<(), String> {
    if !fresh.current.skin_selector_available || fresh.current.skin_selection_disabled {
        return Err("当前英雄或阶段不可切换皮肤。".into());
    }
    let champion_id = fresh.current.champion_id.ok_or("请先选择当前英雄。")?;
    if fresh.extras.selected_skin_champion_id != Some(champion_id)
        || !fresh.extras.skins.iter().any(|skin| skin.id == skin_id)
    {
        return Err("该皮肤当前不可用，或不属于当前已选择英雄。".into());
    }
    Ok(())
}

fn validate_return_swap(fresh: &FreshAuxSelection, champion_id: u32) -> Result<(), String> {
    if !fresh.current.bench.contains(&champion_id) {
        return Err("原英雄没有进入重随后的备战席。".into());
    }
    validate_bench_swap(fresh, champion_id).map(|_| ())
}

pub(crate) fn reconcile_companions(app: &AppHandle) {
    let _ = app.state::<AuxWindow>().reconcile(app);
    // Opening the external RESG page can outlast OP.GG's fresh draft sample.
    if let Err(_error) = app.state::<OpggWindow>().reconcile(app) {
        #[cfg(test)]
        eprintln!("OP.GG reconciliation: {_error}");
    }
    let _ = app
        .state::<ResgWindow>()
        .reconcile(app, ResgAction::Synchronize);
}

async fn read_update_processes() -> Option<UpdateProcessState> {
    tokio::time::timeout(
        Duration::from_secs(2),
        tauri::async_runtime::spawn_blocking(update_process_state),
    )
    .await
    .ok()?
    .ok()?
}

fn update_phase_is_idle(phase: Result<Option<String>, LcuError>) -> bool {
    matches!(phase, Ok(Some(phase)) if matches!(phase.as_str(), "None" | "Lobby"))
}

#[cfg(test)]
#[test]
fn update_only_allows_a_fresh_explicit_idle_phase() {
    for allowed in ["None", "Lobby"] {
        assert!(update_phase_is_idle(Ok(Some(allowed.to_owned()))));
    }
    for denied in [
        "",
        "lobby",
        "Matchmaking",
        "ReadyCheck",
        "ChampSelect",
        "GameStart",
        "InProgress",
        "Reconnect",
        "WatchInProgress",
        "WaitingForStats",
        "PreEndOfGame",
        "EndOfGame",
        "TerminatedInError",
        "FuturePhase",
    ] {
        assert!(!update_phase_is_idle(Ok(Some(denied.to_owned()))));
    }
    assert!(!update_phase_is_idle(Ok(None)));
    assert!(!update_phase_is_idle(Err(LcuError::Timeout)));
    assert!(!update_phase_is_idle(Err(LcuError::AuthenticationRejected)));
}

pub(crate) async fn monitor(app: AppHandle) {
    let runtime = app.state::<ClientRuntime>();
    let mut tick = 0;
    loop {
        let demand = CompanionDemand::from_app(&app);
        runtime.refresh(&app, demand, tick != 0).await;
        reconcile_companions(&app);
        let interval = runtime
            .state
            .lock()
            .map_or(Duration::from_secs(2), |state| {
                let now = Instant::now();
                let interval = state.aram.next_poll();
                let room = state.room_flow.next_poll(now);
                let post_game = runtime.post_game_writes.try_lock().ok().and_then(|_writer| {
                    state.post_game.next_wake(&state.room_flow.options, now)
                });
                let ready = state
                    .room_flow
                    .options
                    .accept
                    .then(|| runtime.next_ready_poll(now))
                    .flatten();
                room.into_iter().chain(ready).chain(post_game)
                    .chain(state.automation.next_wake(now)).fold(interval, Duration::min)
            });
        // Notifications, short deadlines and at least every third tick get a full sample.
        let elapsed = tokio::time::timeout(interval, runtime.wake.notified()).await.is_err();
        tick = if elapsed && interval == Duration::from_secs(2) { (tick + 1) % 3 } else { 0 };
    }
}

fn publish_changes(app: &AppHandle, before: &Snapshot, after: &Snapshot, revision: u64) {
    let playing = |snapshot: &Snapshot| {
        snapshot.active.as_ref().is_some_and(|client| {
            matches!(client.phase.as_str(), "InProgress" | "WatchInProgress" | "Reconnect")
        })
    };
    let in_game = playing(after);
    if playing(before) != in_game {
        crate::desktop::set_in_game(app, in_game);
    }
    for (namespace, name) in PUBLIC_STATES {
        let (Some(Value::Object(before)), Some(Value::Object(after))) = (
            before.fields(namespace, name),
            after.fields(namespace, name),
        ) else {
            continue;
        };
        for (key, value) in after {
            if before.get(&key) == Some(&value) {
                continue;
            }
            publish_property(app, namespace, name, &key, &value, revision);
        }
    }
}

fn publish_live_fields(
    app: &AppHandle,
    namespace: &str,
    fields: Value,
    last: &mut Value,
    revision: &mut u64,
) {
    if fields == *last {
        return;
    }
    *revision += 1;
    for (key, value) in fields.as_object().expect("native state properties") {
        if last.get(key) != Some(value) {
            publish_property(app, namespace, "state", key, value, *revision);
        }
    }
    *last = fields;
}

fn publish_property(
    app: &AppHandle,
    namespace: &str,
    name: &str,
    key: &str,
    value: &Value,
    revision: u64,
) {
    let event = format!("update-state-prop/{namespace}:{name}");
    let args = json!([key, value, { "action": "update", "raw": false, "revision": revision }]);
    for label in ["main", "aux", "opgg"] {
        if namespace == room_flow::NAMESPACE && matches!(key, "friends" | "friendsToBeInvited" | "canScheduleInvites") && label != "main" {
            continue;
        }
        if let Some(window) = app.get_webview_window(label) {
            let _ = emit(&window, "mobx-utils-main", &event, args.clone());
        }
    }
}

#[cfg(test)]
mod companion_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn live_self_snapshot_binds_the_selected_account_to_its_own_slot() {
        let instance = ClientInstance {
            pid: 42,
            created_at: 1,
        };
        let shard = PlayerSearchShard {
            region: "TENCENT".into(),
            rso_platform: "HN10".into(),
            sgp_server_id: "TENCENT_HN10".into(),
        };
        let player = "77b065f2-1823-4500-be40-346b0b211555";
        let mut state = RuntimeState {
            generation: 7,
            snapshot: Snapshot {
                active: Some(ActiveClient {
                    instance,
                    phase: "InProgress".into(),
                    session: json!({
                        "phase": "InProgress",
                        "gameData": {"gameId": 91},
                        "lineup":{"teams":[[22],[55]],"local":[1,0]},
                    }),
                    post_game_queue: QueueIdentity::Other,
                    summoner: json!({"puuid":player}),
                    companions: CompanionTargets::default(),
                    aux_activity: AuxActivity::Inactive,
                    draft_mode_conflicted: false,
                    room: None,
                    room_unconfirmed: false,
                    shard: Some(shard.clone()),
                }),
                known_clients: vec![instance],
            },
            ..RuntimeState::default()
        };
        let session = state.live_self_session(91, 55).unwrap();
        assert!(
            session
                == HistorySession {
                    instance,
                    generation: 7,
                    player: player.into(),
                    shard,
                }
        );
        assert!(state.live_self_session(91, 22).is_none());
        assert!(state.live_self_session(92, 55).is_none());
        state.snapshot.active.as_mut().unwrap().session["lineup"]["local"] = Value::Null;
        assert!(state.live_self_session(91, 55).is_none());
        state.snapshot.active.as_mut().unwrap().session["lineup"]["local"] = json!([1, 0]);
        state.snapshot.active.as_mut().unwrap().phase = "Reconnect".into();
        assert!(state.live_self_session(91, 55).is_none());
    }

    #[test]
    fn a_confirmed_numbered_draft_can_retire_one_with_a_missing_exit_sample() {
        let instance = ClientInstance { pid: 42, created_at: 1 };
        let current = |game_id| {
            let flow = json!({
                "phase":"ChampSelect","gameData":{"gameId":game_id,"queue":{"id":2400,"gameMode":"KIWI"}}
            });
            let selection = json!({
                "gameId":game_id,"queueId":2400,"localPlayerCellId":0,
                "myTeam":[{"cellId":0,"puuid":"owner","championId":55}],
                "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":3000}
            });
            ActiveClient {
                instance,
                phase: "ChampSelect".to_owned(),
                session: flow.clone(),
                post_game_queue: QueueIdentity::Aram(AramMode::Kiwi),
                summoner: json!({"puuid":"owner"}),
                companions: CompanionTargets::default(),
                aux_activity: AuxActivity::project_observed(
                    "ChampSelect", Some(&serde_json::from_value(flow).unwrap()), None, None,
                    AuxSelectionObservation {
                        session: Some(&selection), player: Some("owner"), current_champion: Some(55),
                        ..Default::default()
                    },
                ),
                draft_mode_conflicted: false,
                room: None,
                room_unconfirmed: false,
                shard: None,
            }
        };
        let mut retirement = DraftRetirement::default();
        retirement.observe_open(&current(8521));
        retirement.observe_open(&current(8522));
        assert_eq!(retirement.last_open.as_ref().map(|draft| draft.game_id), Some(8522));
        let retired_games = |retirement: &DraftRetirement| {
            retirement.retired.each_ref().map(|draft| draft.as_ref().map(|draft| draft.game_id))
        };
        assert_eq!(retired_games(&retirement), [Some(8521), None]);
        retirement.observe_open(&current(8523));
        assert_eq!(retired_games(&retirement), [Some(8522), Some(8521)]);
        retirement.observe_open(&current(8524));
        assert_eq!(retired_games(&retirement), [Some(8523), Some(8522)]);
        retirement.retain_owner(instance, Some("another-account"));
        assert!(retirement.last_open.is_none());
        assert_eq!(retired_games(&retirement), [None, None]);
    }

    #[test]
    fn lagged_readycheck_and_search_cannot_retire_a_confirmed_live_draft() {
        let retired = DraftIdentity {
            instance: ClientInstance {
                pid: 42,
                created_at: 1,
            },
            player: "owner".to_owned(),
            game_id: 8521,
            numbered_confirmed: true,
        };
        let live_flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":8521,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let selection = json!({
            "gameId":8521,"queueId":2400,"localPlayerCellId":0,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":55}],
            "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":5000}
        });
        let active = AuxActivity::project_observed(
            "ReadyCheck",
            Some(&live_flow),
            None,
            None,
            AuxSelectionObservation {
                session: Some(&selection),
                current_champion: Some(55),
                player: Some("owner"),
                ..Default::default()
            },
        );
        assert_eq!(active.view().and_then(|view| view.game_id), Some(8521));
        let lagged_room = RoomReads {
            search: Some(json!({"queueId":2400,"readyCheck":{"state":"InProgress"}})),
            search_read: true,
            ready_verified: true,
            ..Default::default()
        };
        assert!(!draft_exit_is_confirmed(
            "ReadyCheck",
            &retired,
            Some(&live_flow),
            Some(&lagged_room),
            Some(&active),
            false,
            &[],
            &mut None,
        ));

        let terminal_flow: GameflowSession = serde_json::from_value(json!({
            "phase":"EndOfGame","gameData":{"gameId":8521,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        assert!(draft_exit_is_confirmed(
            "EndOfGame",
            &retired,
            Some(&terminal_flow),
            None,
            None,
            false,
            &[],
            &mut None,
        ));
    }

    #[test]
    fn owned_lobby_requires_an_absent_draft_before_retiring_a_stale_flow() {
        let old = DraftIdentity {
            instance: ClientInstance { pid: 42, created_at: 1 },
            player: "owner".to_owned(),
            game_id: 8522,
            numbered_confirmed: true,
        };
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":8522,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let demand = CompanionDemand { aux: true, ..Default::default() };
        assert!(demand.reads_selection("Lobby", Some(&flow), false));
        assert!(!CompanionDemand::default().reads_selection("Lobby", Some(&flow), false));
        let exit = |member, queue, custom, absent| {
            let room = RoomReads {
                lobby: Some(json!({
                    "gameConfig":{"queueId":queue,"isCustom":custom},
                    "members":[{"puuid":member}]
                })),
                ..Default::default()
            };
            draft_exit_is_confirmed(
                "Lobby", &old, Some(&flow), Some(&room), None, absent, &[], &mut None,
            )
        };
        assert!(exit("owner", 2400, false, true));
        assert!(!exit("owner", 2400, false, false));
        assert!(!exit("another", 2400, false, true));
        assert!(!exit("owner", 420, false, true));
        assert!(!exit("owner", 2400, true, true));
    }

    #[test]
    fn confirmed_requeue_and_missing_draft_retire_lagged_champ_select_flow() {
        let old = DraftIdentity {
            instance: ClientInstance { pid: 42, created_at: 1 },
            player: "owner".to_owned(),
            game_id: 8522,
            numbered_confirmed: true,
        };
        let mut flow = json!({
            "phase":"ChampSelect","gameData":{"gameId":8522,"queue":{"id":2400,"gameMode":"KIWI"}}
        });
        let mut room = RoomReads {
            search: Some(json!({"queueId":2400,"searchState":"Searching"})),
            search_read: true,
            ..Default::default()
        };
        let retired = |flow: &Value, room: &RoomReads, draft_absent, previous: &[Option<u64>], requeue: &mut Option<Instant>| {
            let flow = serde_json::from_value(flow.clone()).unwrap();
            draft_exit_is_confirmed("Matchmaking", &old, Some(&flow), Some(room), None, draft_absent, previous, requeue)
        };
        assert!(retired(&flow, &room, true, &[], &mut None));
        assert!(!retired(&flow, &room, false, &[], &mut None));
        room.search.as_mut().unwrap()["searchState"] = json!("Invalid");
        assert!(!retired(&flow, &room, true, &[], &mut None));
        room.search.as_mut().unwrap()["searchState"] = json!("Searching");
        flow["gameData"]["gameId"] = json!(8521);
        assert!(!retired(&flow, &room, true, &[], &mut None));
        let previous = [Some(8521)];
        assert!(retired(&flow, &room, true, &previous, &mut None));

        let mut requeue = None;
        assert!(!retired(&flow, &room, false, &previous, &mut requeue));
        let unavailable = RoomReads::default();
        assert!(retired(&flow, &unavailable, true, &previous, &mut requeue));
        assert!(!retired(&flow, &unavailable, true, &previous, &mut requeue));

        let mut expired = Instant::now().checked_sub(Duration::from_secs(4));
        assert!(!retired(&flow, &unavailable, true, &previous, &mut expired));
        let mut recent = Some(Instant::now());
        let different_queue = RoomReads {
            lobby: Some(json!({"gameConfig":{"queueId":420,"isCustom":false}})),
            ..Default::default()
        };
        assert!(!retired(&flow, &different_queue, true, &previous, &mut recent));
    }

    #[test]
    fn draft_pause_ends_on_exit_or_new_game_but_survives_the_initial_game_id() {
        let snapshot = |phase: &str, id: u64| Snapshot {
            known_clients: vec![],
            active: Some(ActiveClient {
                instance: ClientInstance {
                    pid: 42,
                    created_at: 1,
                },
                phase: phase.to_owned(),
                session: json!({"gameData":{"gameId":id}}),
                post_game_queue: QueueIdentity::Unknown,
                summoner: Value::Null,
                companions: CompanionTargets::default(),
                aux_activity: AuxActivity::Inactive,
                draft_mode_conflicted: false,
                room: None,
                room_unconfirmed: false,
                shard: None,
            }),
        };
        assert!(!snapshot("ChampSelect", 0).left_draft(&snapshot("ChampSelect", 25)));
        assert!(snapshot("ChampSelect", 25).left_draft(&snapshot("Lobby", 0)));
        assert!(snapshot("ChampSelect", 25).left_draft(&snapshot("ChampSelect", 26)));
        assert!(snapshot("ChampSelect", 25).left_draft(&Snapshot::default()));
    }

    #[test]
    fn resg_discovers_a_numbered_hextech_draft_without_a_flow_queue_number() {
        let demand = CompanionDemand { resg: true, ..Default::default() };
        let instance = ClientInstance { pid: 42, created_at: 1 };
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase": "ChampSelect",
            "gameData": {
                "gameId": 8521, "isCustomGame": false,
                "queue": {"gameMode": "ARAM", "type": "ARAM"}
            }
        })).unwrap();
        let mut selection = json!({
            "gameId": 8521, "queueId": 2400, "localPlayerCellId": 0,
            "isCustomGame": false, "isSpectating": false,
            "myTeam": [{"cellId": 0, "puuid": "owner", "championId": 55}]
        });
        assert!(demand.reads_selection("ChampSelect", Some(&flow), false));
        assert_eq!(
            demand.targets(instance, Some(&flow), Some(&selection), Some("owner"), None)
                .resg.map(|target| target.champion_id),
            Some(55)
        );
        let both = CompanionDemand { opgg: true, ..demand };
        let targets = |draft: &Value| {
            both.targets(instance, Some(&flow), Some(draft), Some("owner"), None)
        };
        let valid = targets(&selection);
        assert!(valid.opgg.is_some() && valid.resg.is_some());
        selection["myTeam"][0]["puuid"] = json!("different-owner");
        let conflicting = targets(&selection);
        assert!(conflicting.opgg.is_none() && conflicting.resg.is_none());
        selection["myTeam"][0]["puuid"] = json!("00000000-0000-0000-0000-000000000000");
        let anonymous = targets(&selection);
        assert!(anonymous.opgg.is_some() && anonymous.resg.is_some());

        selection["queueId"] = json!(450);
        assert!(targets(&selection).resg.is_none());
    }

    #[test]
    fn aux_reads_direct_champ_select_before_deciding_which_queue_to_display() {
        let demand = CompanionDemand {
            aux: true,
            ..CompanionDemand::default()
        };
        for (phase, mode, expected) in [
            ("ChampSelect", "ARAM", true),
            ("ChampSelect", "KIWI", true),
            ("ChampSelect", "CLASSIC", true),
            ("Lobby", "ARAM", false),
            ("InProgress", "KIWI", false),
        ] {
            let game: GameflowSession = serde_json::from_value(json!({
                "phase": phase,
                "gameData": {"queue": {"gameMode": mode}}
            }))
            .unwrap();
            assert_eq!(
                demand.reads_selection(phase, Some(&game), false),
                expected,
                "{phase} / {mode}"
            );
        }
    }
}

#[cfg(test)]
mod aux_action_tests {
    use super::*;

    #[test]
    fn first_card_lookup_selects_a_unique_unfinished_local_pick_in_any_group() {
        let current = json!({"actions":[
            [{"id":8,"actorCellId":1,"type":"pick","completed":false,"isInProgress":true}],
            [{"id":0,"actorCellId":0,"type":"pick","completed":false,"isInProgress":false}]
        ]});
        assert_eq!(aux_activity::first_local_pick_action(&current, 1), Some(8));
        assert_eq!(aux_activity::first_local_pick_action(&current, 0), Some(0));
        assert_eq!(aux_activity::first_local_pick_action(&current, 2), None);

        let mut local = json!({"actions":[
            [{"id":0,"actorCellId":0,"type":"pick","completed":false}],
            [{"id":1,"actorCellId":0,"type":"pick","completed":false}]
        ]});
        assert_eq!(aux_activity::first_local_pick_action(&local, 0), None);
        local["actions"][1][0]["type"] = json!("ban");
        assert_eq!(aux_activity::first_local_pick_action(&local, 0), Some(0));
        local["actions"][0][0]["completed"] = json!(true);
        assert_eq!(aux_activity::first_local_pick_action(&local, 0), None);
    }

    #[test]
    fn aux_action_ids_are_typed_and_bounded_before_route_construction() {
        assert_eq!(aux_champion_arg(&json!(57)).unwrap(), 57);
        for value in [json!(0), json!(-1), json!(100_000), json!("57")] {
            assert!(aux_champion_arg(&value).is_err());
        }
        assert_eq!(aux_skin_arg(&json!(1001)).unwrap(), 1001);
        for value in [json!(0), json!(-1), json!(1_000_000), json!("1001")] {
            assert!(aux_skin_arg(&value).is_err());
        }
    }

    #[test]
    fn manual_selection_claim_invalidates_a_queued_automatic_write() {
        let client = Arc::new(LocalClient::fixture().expect("test process handle"));
        let instance = client.instance;
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect",
            "gameData":{"queue":{"id":450,"gameMode":"ARAM"}}
        }))
        .unwrap();
        let selection = json!({
            "queueId":450,"gameId":0,"localPlayerCellId":0,
            "myTeam":[{"cellId":0,"championId":22}]
        });
        let activity = AuxActivity::project_observed(
            "ChampSelect",
            Some(&flow),
            None,
            None,
            AuxSelectionObservation {
                session: Some(&selection),
                player: Some("fixture-player"),
                ..Default::default()
            },
        );
        let expected = activity.view().cloned().expect("projected ARAM draft");
        let mut state = RuntimeState {
            generation: 7,
            snapshot: Snapshot {
                active: Some(ActiveClient {
                    instance,
                    phase: "ChampSelect".into(),
                    session: Value::Null,
                    post_game_queue: QueueIdentity::Unknown,
                    summoner: Value::Null,
                    companions: CompanionTargets::default(),
                    aux_activity: activity,
                    draft_mode_conflicted: false,
                    room: None,
                    room_unconfirmed: false,
                    shard: None,
                }),
                ..Snapshot::default()
            },
            art_client: Some(client),
            ..RuntimeState::default()
        };

        assert!(state.scheduled_selection_generation_is_current(7));
        assert_eq!(
            state.claim_manual_aux_selection(7, instance, &expected, AuxSelectionAccess::Controls),
            Some(8)
        );
        assert!(!state.scheduled_selection_generation_is_current(7));
        assert!(state.scheduled_selection_generation_is_current(8));
        assert_eq!(
            state.claim_manual_aux_selection(7, instance, &expected, AuxSelectionAccess::Controls),
            None
        );
    }
}

#[cfg(test)]
#[path = "ready_accept_smoke.rs"]
mod ready_accept_smoke;
