//! Optional automation runs off the UI and sampling loops. Revalidate the selected
//! client, player, phase and settings after network reads, before every write.
use super::chat_automation::{ChatAutomation, ChatOptions, ChatOwner, ChatSend, IncomingMessage};
use super::lobby_automation::{friend_display, valid_lobby, LobbyAutomation, LobbyEffect};
use super::*;
use crate::lcu::automation_lcu::{AutomationRead, AutomationWrite};

const RECONNECT_DELAY: Duration = Duration::from_secs(10);

#[derive(Default)]
struct SearchClock {
    party: String,
    elapsed: f64,
    penalty: f64,
    cancelled: bool,
}

impl SearchClock {
    fn due(&mut self, options: &Value, lobby: &Value, search: &Value, player: &str) -> bool {
        let Some(party) = lobby["partyId"].as_str().filter(|s| !s.is_empty()) else {
            return false;
        };
        if !valid_lobby(lobby)
            || lobby["localMember"]["isLeader"] != true
            || lobby["localMember"]["puuid"].as_str() != Some(player)
            || search["searchState"] != "Searching"
            || search["isCurrentlyInQueue"] != true
            || search["queueId"]
                .as_u64()
                .is_some_and(|id| Some(id) != lobby["gameConfig"]["queueId"].as_u64())
            || matches!(
                search["readyCheck"]["state"].as_str(),
                Some("InProgress" | "EveryoneReady")
            )
        {
            return false;
        }
        let Some(elapsed) = search["timeInQueue"].as_f64().filter(|n| *n >= 0.) else {
            return false;
        };
        if self.party != party || elapsed < self.elapsed {
            *self = Self {
                party: party.to_owned(),
                penalty: search["lowPriorityData"]["penaltyTime"]
                    .as_f64()
                    .unwrap_or_default()
                    .max(0.),
                ..Self::default()
            };
        }
        self.elapsed = elapsed;
        let threshold = match options["autoMatchmakingRematchStrategy"].as_str() {
            Some("fixed-duration") => options["autoMatchmakingRematchFixedDuration"].as_f64(),
            Some("estimated-duration") => search["estimatedQueueTime"].as_f64(),
            _ => None,
        };
        !self.cancelled
            && threshold.is_some_and(|seconds| seconds >= 1. && elapsed - self.penalty >= seconds)
    }
}

#[derive(Default)]
pub(super) struct Automation {
    settings: Value,
    options: ChatOptions,
    epoch: u64,
    owner: Option<ChatOwner>,
    phase: String,
    chat: ChatAutomation,
    lobby: LobbyAutomation,
    watch: bool,
    friends: Value,
    selected: Vec<String>,
    can_schedule: bool,
    search: SearchClock,
    rejoin: Option<(u64, Instant, i64)>,
    rejoined: Option<u64>,
    last_read: Option<Instant>,
    announced: Option<u64>,
}

impl Automation {
    fn reset_work(&mut self) {
        self.epoch += 1;
        self.last_read = None;
    }

    pub(super) fn observe(&mut self, snapshot: &Snapshot, now: Instant, millis: i64) {
        let active = snapshot.active.as_ref();
        let owner = snapshot
            .selection_owner()
            .map(|(instance, player)| ChatOwner {
                instance,
                player: player.to_owned(),
                summoner_id: active.and_then(|a| a.summoner["summonerId"].as_u64()),
            });
        if self.owner != owner {
            self.owner = owner;
            self.lobby = LobbyAutomation::default();
            self.selected.clear();
            self.can_schedule = false;
            self.friends = Value::Null;
            self.search = SearchClock::default();
            self.rejoin = None;
            self.rejoined = None;
            self.announced = None;
            self.reset_work();
        }
        let phase = active.map_or("", |a| a.phase.as_str());
        if self.phase != phase {
            self.phase = phase.to_owned();
            self.reset_work();
            self.can_schedule = false;
            self.friends = Value::Null;
            if phase != "Matchmaking" {
                self.search = SearchClock::default();
            }
            if phase != "ChampSelect" {
                self.announced = None;
            }
            if !matches!(phase, "Lobby" | "ReadyCheck" | "Matchmaking" | "") {
                self.selected.clear();
                self.lobby = LobbyAutomation::default();
            }
        }
        if self.announced.is_some()
            && active
                .and_then(|a| a.session["gameData"]["gameId"].as_u64())
                .is_some_and(|id| id > 0 && self.announced != Some(id))
        {
            self.announced = None;
        }
        let game = active
            .filter(|a| {
                self.owner.is_some()
                    && phase == "Reconnect"
                    && self.settings["autoReconnectEnabled"] == true
                    && a.post_game_queue.aram_mode().is_some()
            })
            .and_then(|a| a.session["gameData"]["gameId"].as_u64())
            .filter(|id| *id != 0);
        if phase != "Reconnect" {
            self.rejoined = None;
        }
        match game {
            Some(id) if self.rejoined != Some(id) => {
                if self.rejoin.map(|r| r.0) != Some(id) {
                    self.rejoin = Some((id, now + RECONNECT_DELAY, millis + 10_000));
                }
            }
            _ => self.rejoin = None,
        }
    }

    pub(super) fn fields(&self, mut fields: Value) -> Value {
        fields["friendsToBeInvited"] = json!(self.selected);
        fields["friends"] = if self.watch && self.friends.is_array() {
            self.friends.clone()
        } else {
            json!([])
        };
        fields["canScheduleInvites"] = json!(self.can_schedule);
        fields["willReconnectAt"] = json!(self.rejoin.map_or(-1, |r| r.2));
        fields
    }

    pub(super) fn next_wake(&self, now: Instant) -> Option<Duration> {
        self.rejoin
            .and_then(|(_, deadline, _)| deadline.checked_duration_since(now))
    }

    fn plan(&mut self, now: Instant, messages: bool, main_visible: bool) -> Option<Work> {
        let owner = self.owner.clone()?;
        let opt = &self.settings;
        let lobby = self.phase == "Lobby";
        let invites =
            (lobby || self.phase == "None") && opt["autoHandleInvitationsEnabled"] == true;
        let rematch = self.phase == "Matchmaking"
            && matches!(
                opt["autoMatchmakingRematchStrategy"].as_str(),
                Some("fixed-duration" | "estimated-duration")
            );
        // Only the lobby can display the picker. Scheduled invites still run in the tray.
        let friends = lobby && ((self.watch && main_visible) || !self.selected.is_empty());
        let room =
            rematch || (lobby && (friends || invites || opt["autoSkipLeaderEnabled"] == true));
        let rejoin = self.rejoin.filter(|r| now >= r.1).map(|r| r.0);
        let side = self.phase == "ChampSelect"
            && self.options.team_side_enabled
            && self.announced.is_none();
        let reply =
            self.options.reply_enabled && !self.options.reply_text.trim().is_empty() && messages;
        if !reply
            && (!room && !invites && !side && rejoin.is_none()
                || self.last_read.is_some_and(|t| {
                    now.duration_since(t) < Duration::from_millis(750)
                        && !self
                            .rejoin
                            .is_some_and(|(_, deadline, _)| t < deadline && deadline <= now)
                }))
        {
            return None;
        }
        self.last_read = Some(now);
        Some(Work {
            epoch: self.epoch,
            owner,
            phase: self.phase.clone(),
            room,
            rematch,
            friends,
            invites,
            side,
            reply,
            rejoin,
            need_presence: reply || (invites && opt["rejectInvitationWhenAway"] == true),
        })
    }
}

struct Work {
    epoch: u64,
    owner: ChatOwner,
    phase: String,
    room: bool,
    rematch: bool,
    friends: bool,
    invites: bool,
    side: bool,
    reply: bool,
    rejoin: Option<u64>,
    need_presence: bool,
}

impl Work {
    fn current(&self, state: &RuntimeState, generation: u64) -> bool {
        let a = &state.automation;
        state.generation == generation
            && a.epoch == self.epoch
            && a.owner.as_ref() == Some(&self.owner)
            && a.phase == self.phase
            && state
                .art_client
                .as_ref()
                .is_some_and(|c| c.instance == self.owner.instance && c.alive())
    }
}

impl ClientRuntime {
    pub(crate) fn replace_automation(
        &self,
        app: &AppHandle,
        settings: Value,
        misc: Value,
    ) -> Result<(), &'static str> {
        let mut lock = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        let state = &mut *lock;
        let options = ChatOptions::from_saved(&settings, &misc);
        let a = &mut state.automation;
        if options != a.options || settings != a.settings {
            if options.reply_enabled != a.options.reply_enabled
                || options.reply_text != a.options.reply_text
                || options.reply_on_away != a.options.reply_on_away
            {
                self.configure_messages(None);
            }
            a.options = options;
            a.settings = settings;
            a.reset_work();
            a.observe(&state.snapshot, Instant::now(), epoch_millis());
            state.publish_room(app);
            self.refresh_soon();
        }
        Ok(())
    }

    pub(crate) fn watch_friends(&self, app: &AppHandle, enable: bool) -> Result<(), &'static str> {
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        let a = &mut state.automation;
        if a.watch != enable {
            a.watch = enable;
            if !enable {
                a.friends = Value::Null;
            }
            a.reset_work();
            state.publish_room(app);
            self.refresh_soon();
        }
        Ok(())
    }

    pub(crate) fn schedule_friends(
        &self,
        app: &AppHandle,
        selection: Vec<String>,
    ) -> Result<(), &'static str> {
        let mut state = self.state.lock().map_err(|_| "客户端状态不可用。")?;
        let a = &mut state.automation;
        if !selection.is_empty()
            && (!a.watch
                || !a.can_schedule
                || selection.len() > 100
                || selection.iter().enumerate().any(|(i, id)| {
                    selection[..i].contains(id)
                        || !a
                            .friends
                            .as_array()
                            .is_some_and(|rows| rows.iter().any(|r| r["puuid"] == *id))
                }))
        {
            return Err("请在可邀请好友的大乱斗房间内重新选择。");
        }
        a.selected = selection;
        a.reset_work();
        state.publish_room(app);
        self.refresh_soon();
        Ok(())
    }
    fn configure_messages(&self, owner: Option<&ChatOwner>) -> bool {
        let Ok(watch) = self.ready_event_watch.lock() else {
            return false;
        };
        let Some(watch) = watch.as_ref() else {
            return false;
        };
        let player = owner
            .filter(|o| o.instance == watch.instance)
            .map(|o| o.player.as_str());
        let Ok(mut rounds) = watch.rounds.lock() else {
            return false;
        };
        rounds.listen_for_replies(player)
    }

    fn take_messages(&self, owner: &ChatOwner) -> Vec<IncomingMessage> {
        self.ready_event_watch
            .lock()
            .ok()
            .and_then(|watch| {
                let watch = watch.as_ref().filter(|w| w.instance == owner.instance)?;
                let mut rounds = watch.rounds.lock().ok()?;
                Some(rounds.take_messages(&owner.player))
            })
            .unwrap_or_default()
    }

    pub(super) fn schedule_automation(
        &self,
        app: &AppHandle,
        client: &Arc<LocalClient>,
        generation: u64,
    ) {
        let Ok(guard) = Arc::clone(&self.automation_writer).try_lock_owned() else {
            return;
        };
        let work = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            if state.generation != generation {
                return;
            }
            let a = &mut state.automation;
            let messages =
                self.configure_messages(a.owner.as_ref().filter(|_| {
                    a.options.reply_enabled && !a.options.reply_text.trim().is_empty()
                }));
            let visible = a.watch && crate::desktop::main_visible(app);
            let Some(work) = a.plan(Instant::now(), messages, visible) else {
                return;
            };
            if work.owner.instance != client.instance {
                return;
            }
            work
        };
        let app = app.clone();
        let client = Arc::clone(client);
        tauri::async_runtime::spawn(async move {
            let _guard = guard;
            let runtime = app.state::<ClientRuntime>();
            if runtime
                .process_automation(&app, &client, generation, &work)
                .await
                .is_err()
            {
                // No request body, friend identity, or private message in diagnostic output.
                #[cfg(test)]
                eprintln!("automation read or action failed during {}", work.phase);
            }
        });
    }

    async fn process_automation(
        &self,
        app: &AppHandle,
        client: &LocalClient,
        generation: u64,
        work: &Work,
    ) -> Result<(), LcuError> {
        let target = client.target()?;
        let http = &self.transport;
        let target_ref = &target;
        let optional = |enabled, endpoint| async move {
            if enabled {
                http.automation_read(target_ref, endpoint)
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            }
        };
        let (friends, invites, presence, conversations) = join4(
            optional(work.friends, AutomationRead::Friends),
            optional(work.invites, AutomationRead::Invitations),
            optional(work.need_presence, AutomationRead::Presence),
            optional(work.side, AutomationRead::Conversations),
        )
        .await;
        let (lobby, search, flow, draft) = join4(
            async {
                if work.room || work.invites {
                    http.read_aux_lobby(&target).await
                } else {
                    Ok(None)
                }
            },
            async {
                if work.rematch {
                    http.read_aux_matchmaking(&target).await.ok().flatten()
                } else {
                    None
                }
            },
            async {
                if work.side || work.rejoin.is_some() {
                    http.read_gameflow_session(&target).await.ok().flatten()
                } else {
                    None
                }
            },
            async {
                if work.side {
                    http.read_champ_select(&target).await.ok()
                } else {
                    None
                }
            },
        )
        .await;
        let (current, phase) = join(
            http.read_current_summoner(&target),
            http.read_phase(&target),
        )
        .await;
        if !current?.is_some_and(|s| s.puuid == work.owner.player)
            || phase?.as_deref() != Some(work.phase.as_str())
        {
            return Ok(());
        }
        let live = || {
            self.state
                .lock()
                .is_ok_and(|s| work.current(&s, generation))
        };
        let mut messages = Vec::<ChatSend>::new();
        let mut effects = Vec::new();
        let mut cancel = false;
        let mut reconnect = false;
        {
            let Ok(mut lock) = self.state.lock() else {
                return Ok(());
            };
            let state = &mut *lock;
            if !work.current(state, generation) {
                return Ok(());
            }
            let a = &mut state.automation;
            if a.watch {
                if let Some(list) = friends.as_ref().filter(|v| v.is_array()) {
                    a.friends = friend_display(list);
                }
            }
            if work.room || work.invites {
                let owned = lobby.as_ref().ok().and_then(|l| l.as_ref()).filter(|l| {
                    let local = &l["localMember"];
                    local["puuid"].as_str() == Some(&work.owner.player)
                        && work
                            .owner
                            .summoner_id
                            .is_none_or(|id| local["summonerId"].as_u64() == Some(id))
                });
                // Scheduling is local. Check permission and capacity at send time.
                a.can_schedule = work.phase == "Lobby"
                    && owned.is_some_and(|l| {
                        valid_lobby(l)
                            && l["partyId"]
                                .as_str()
                                .is_some_and(|id| !id.trim().is_empty())
                    });
                if work.rematch {
                    if let Some((room, search)) = owned.zip(search.as_ref()) {
                        cancel = a.search.due(&a.settings, room, search, &work.owner.player);
                    }
                } else if owned.is_some() || matches!(lobby, Ok(None)) && work.phase == "None" {
                    effects = a.lobby.update(
                        &work.phase,
                        owned,
                        invites.as_ref(),
                        friends.as_ref(),
                        presence.as_ref().and_then(|me| me["availability"].as_str()),
                        &a.settings,
                        &mut a.selected,
                    );
                }
            }
            if let Some(flow) = flow.as_ref() {
                if let Some(id) = work.rejoin {
                    if a.rejoin.map(|r| r.0) == Some(id)
                        && flow.phase == "Reconnect"
                        && post_game::queue_identity(Some(flow)).aram_mode().is_some()
                        && flow.game_data.as_ref().and_then(|d| d.game_id) == Some(id)
                    {
                        a.rejoin = None;
                        a.rejoined = Some(id);
                        reconnect = true;
                    }
                }
                if let Some((draft, conversations)) = draft.as_ref().zip(conversations.as_ref()) {
                    let region = state
                        .snapshot
                        .active
                        .as_ref()
                        .and_then(|c| c.shard.as_ref())
                        .map(|s| s.region.as_str());
                    if let Some(send) = a.chat.team_side(
                        &work.owner,
                        &a.options,
                        flow,
                        draft,
                        conversations,
                        region,
                    ) {
                        a.announced = flow.game_data.as_ref().and_then(|g| g.game_id);
                        messages.push(send);
                    }
                }
            }
            if work.reply {
                if let Some(me) = presence {
                    for event in self.take_messages(&work.owner) {
                        if let Some(send) =
                            a.chat.private_reply(&work.owner, &a.options, &me, &event)
                        {
                            messages.push(send);
                        }
                    }
                }
            }
            state.publish_room(app);
        }

        if cancel {
            // Serialize against the Mini's manual cancel/accept and sample the search again.
            let _writer = self.room_writes.lock().await;
            let Some(fresh) = http.read_aux_matchmaking(&target).await? else {
                return Ok(());
            };
            if http.read_phase(&target).await?.as_deref() != Some("Matchmaking") {
                return Ok(());
            }
            let Some(room) = lobby.as_ref().ok().and_then(|l| l.as_ref()) else {
                return Ok(());
            };
            {
                let Ok(mut state) = self.state.lock() else {
                    return Ok(());
                };
                if !work.current(&state, generation) {
                    return Ok(());
                }
                let a = &mut state.automation;
                if !a.search.due(&a.settings, room, &fresh, &work.owner.player) {
                    return Ok(());
                }
                a.search.cancelled = true;
            }
            http.apply_room_action(&target, RoomAction::CancelMatchmaking)
                .await?;
            self.refresh_soon();
        }
        if reconnect && live() {
            http.automate(&target, AutomationWrite::Reconnect).await?;
        }
        for effect in &effects {
            let _writer = self.room_writes.lock().await;
            if !live() {
                return Ok(());
            }
            let action = match effect {
                LobbyEffect::Accept(id) => AutomationWrite::Respond(id, true),
                LobbyEffect::Decline(id) => AutomationWrite::Respond(id, false),
                LobbyEffect::Promote(id) => AutomationWrite::Promote(*id),
                LobbyEffect::Invite(id) => AutomationWrite::Invite(*id),
            };
            http.automate(&target, action).await?;
            self.refresh_soon();
        }
        for msg in messages {
            if !live() {
                break;
            }
            http.automate(
                &target,
                AutomationWrite::Message {
                    conversation: &msg.conversation_id,
                    body: &msg.body,
                    local: msg.message_type == "celebration",
                },
            )
            .await?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_visible_lobbies_or_scheduled_invites_need_the_roster() {
        let mut a = Automation {
            owner: Some(ChatOwner {
                instance: ClientInstance {
                    pid: 1,
                    created_at: 1,
                },
                player: "me".into(),
                summoner_id: None,
            }),
            watch: true,
            phase: "InProgress".into(),
            ..Default::default()
        };
        let now = Instant::now();
        assert!(a.plan(now, false, true).is_none());
        a.phase = "Lobby".into();
        assert!(a.plan(now, false, false).is_none());
        assert!(a.plan(now, false, true).unwrap().friends);
        a.selected.push("friend".into());
        assert!(
            a.plan(now + Duration::from_secs(2), false, false)
                .unwrap()
                .friends
        );
    }

    #[test]
    fn penalty_belongs_to_one_search_and_incomplete_or_new_search_cannot_cancel() {
        let opts = json!({"autoMatchmakingRematchStrategy":"estimated-duration"});
        let mut clock = SearchClock::default();
        let lobby = json!({"partyId":"l1","gameConfig":{"queueId":450,"isCustom":false},"localMember":{"puuid":"me","isLeader":true}});
        let mut search = json!({"searchState":"Searching","isCurrentlyInQueue":true,"estimatedQueueTime":30,"lowPriorityData":{"penaltyTime":15},"timeInQueue":1});
        assert!(!clock.due(&opts, &lobby, &search, "me"));
        search["timeInQueue"] = json!(30);
        search["lowPriorityData"]["penaltyTime"] = json!(0);
        assert!(!clock.due(&opts, &lobby, &search, "me"));
        search["timeInQueue"] = json!(45);
        assert!(clock.due(&opts, &lobby, &search, "me"));
        clock.cancelled = true;
        assert!(!clock.due(&opts, &lobby, &search, "me"));
        search["timeInQueue"] = json!(2);
        let fixed = json!({"autoMatchmakingRematchStrategy":"fixed-duration","autoMatchmakingRematchFixedDuration":2});
        assert!(clock.due(&fixed, &lobby, &search, "me"));
        assert!(!clock.due(&fixed, &lobby, &search, "different"));
        search["readyCheck"] = json!({"state":"InProgress"});
        assert!(!clock.due(&fixed, &lobby, &search, "me"));
    }
}
