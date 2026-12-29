use super::GameflowSession;
use maxgamestudio_league_core::{
    aram_queue::{AramMode, QueueIdentity},
    known_puuid,
};
use serde::{Serialize, Serializer};
use serde_json::Value;

pub(crate) const NAMESPACE: &str = "aux-activity-main";
pub(crate) const RETIRED_GAME_LIMIT: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AuxSelectionExtras {
    pub(crate) pickable_champion_ids: Option<Vec<u32>>,
    pub(crate) subset_champion_ids: Option<Vec<u32>>,
    pub(crate) selected_skin_id: Option<u32>,
    pub(crate) selected_skin_champion_id: Option<u32>,
    pub(crate) skin_selector_available: bool,
    pub(crate) skin_selection_disabled: bool,
    pub(crate) skins: Vec<AuxSkin>,
}

#[derive(Default)]
pub(crate) struct AuxSelectionObservation<'a> {
    pub(crate) session: Option<&'a Value>,
    pub(crate) extras: Option<&'a AuxSelectionExtras>,
    pub(crate) current_champion: Option<u32>,
    pub(crate) player: Option<&'a str>,
    pub(crate) previous_game_mode: Option<AramMode>,
    pub(crate) accepted_ready_mode: Option<AramMode>,
    pub(crate) ready_verified: bool,
    pub(crate) ready_round: u64,
    pub(crate) retired_game_ids: [Option<u64>; RETIRED_GAME_LIMIT],
    pub(crate) presentation_only: bool,
    pub(crate) allow_unconfirmed_attachment: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuxSkin {
    pub(crate) id: u32,
    pub(crate) name: String,
    pub(crate) is_chroma: bool,
    pub(crate) preview_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LocalDraftAction {
    pub(crate) id: u64,
    #[serde(rename = "type")]
    pub(crate) action_type: String,
    pub(crate) champion_id: u32,
    pub(crate) completed: bool,
    pub(crate) is_in_progress: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuxTeamMember {
    cell_id: i64,
    is_local: bool,
    champion_id: Option<u32>,
    spells: [Option<u32>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) enum AuxPhase {
    Lobby,
    Matchmaking,
    ReadyCheck,
    ChampSelect,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) enum AuxActivity {
    #[default]
    Inactive,
    Unconfirmed,
    Active(AuxView),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuxSelectionAccess {
    Controls,
    FirstCard,
    BenchSwap,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuxView {
    pub(crate) phase: AuxPhase,
    #[serde(skip)]
    pub(crate) game_id: Option<u64>,
    #[serde(skip)]
    queue_id: Option<u64>,
    #[serde(skip)]
    pub(crate) selection_player: Option<String>,
    #[serde(serialize_with = "serialize_game_mode")]
    pub(crate) game_mode: Option<AramMode>,
    pub(crate) queue_name: Option<String>,
    pub(crate) map_name: Option<String>,
    pub(crate) mode_icon_path: Option<String>,
    pub(crate) party_size: Option<usize>,
    pub(crate) queue_seconds: Option<f64>,
    pub(crate) estimated_seconds: Option<f64>,
    pub(crate) penalty_seconds: Option<f64>,
    pub(crate) penalty_total_seconds: Option<f64>,
    pub(crate) ready_response: Option<&'static str>,
    #[serde(skip)]
    ready_verified: bool,
    pub(crate) champion_id: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    team: Vec<AuxTeamMember>,
    pub(crate) bench: Vec<u32>,
    pub(crate) bench_enabled: bool,
    pub(crate) timer_phase: Option<String>,
    pub(crate) local_player_cell_id: Option<i64>,
    pub(crate) local_actions: Vec<LocalDraftAction>,
    pub(crate) selection_actionable: bool,
    pub(crate) bench_swap_actionable: bool,
    pub(crate) first_pick_action_id: Option<u64>,
    #[serde(skip)]
    pub(crate) ready_round: u64,
    #[serde(skip)]
    pub(crate) numbered_draft_confirmed: bool,
    pub(crate) pickable_champion_ids: Option<Vec<u32>>,
    pub(crate) subset_champion_ids: Option<Vec<u32>>,
    pub(crate) allow_subset_champion_picks: bool,
    pub(crate) allow_rerolling: bool,
    pub(crate) rerolls_remaining: u32,
    pub(crate) selected_skin_id: Option<u32>,
    pub(crate) skin_selector_available: bool,
    pub(crate) skin_selection_disabled: bool,
    pub(crate) skins: Vec<AuxSkin>,
}

/// Queue evidence from a confirmed room transition or draft. Heroes and
/// actions always come from the current ChampSelect sample.
pub(crate) struct ConfirmedDraftMode {
    game_id: Option<u64>,
    ready_round: u64,
    player: String,
    pub(crate) mode: AramMode,
    pub(crate) from_accepted_ready: bool,
}

impl ConfirmedDraftMode {
    pub(crate) fn matches_available_identity(
        &self,
        player: Option<&str>,
        game_id: Option<u64>,
    ) -> bool {
        known_puuid(player).is_none_or(|player| player == self.player)
            && compatible_ids(game_id.filter(|&id| id > 0), self.game_id)
    }

    pub(crate) fn agrees_with_observation(
        &self,
        player: Option<&str>,
        flow: Option<&GameflowSession>,
        selection: Option<&Value>,
    ) -> bool {
        let flow_queue = flow.and_then(GameflowSession::queue);
        let selection_queue = selection.and_then(|draft| positive_id(&draft["queueId"]));
        let flow_queue_id = flow.and_then(GameflowSession::queue_id);
        let roster_player = selection
            .and_then(|draft| draft_player(draft, known_puuid(player)))
            .and_then(|row| row["puuid"].as_str());
        self.matches_available_identity(player, flow.and_then(game_id))
            && self.matches_available_identity(
                roster_player, selection.and_then(|draft| positive_id(&draft["gameId"])),
            )
            && [selection_queue, flow_queue_id].into_iter().flatten()
                .all(|queue| AramMode::from_queue_id(queue) == Some(self.mode))
            && QueueIdentity::from_lcu(flow_queue_id, flow_queue.and_then(|queue| queue.game_mode.as_deref()))
                != QueueIdentity::Other
    }

    pub(crate) fn mode_for_same_game(
        &self,
        player: Option<&str>,
        select: &Value,
    ) -> Option<AramMode> {
        (self.game_id.is_some() && positive_id(&select["gameId"]) == self.game_id
            && player == Some(self.player.as_str()))
            .then_some(self.mode)
    }

    pub(crate) fn mode_for_opening(&self, player: Option<&str>, ready_round: u64) -> Option<AramMode> {
        (self.from_accepted_ready
            && self.ready_round == ready_round
            && player == Some(self.player.as_str()))
        .then_some(self.mode)
    }
}

impl AuxActivity {
    #[cfg(test)]
    pub(crate) fn project(
        phase: &str,
        flow: Option<&GameflowSession>,
        lobby: Option<&Value>,
        search: Option<&Value>,
        selection: Option<&Value>,
    ) -> Self {
        Self::project_with_extras(phase, flow, lobby, search, selection, None)
    }

    #[cfg(test)]
    pub(crate) fn project_with_extras(
        phase: &str,
        flow: Option<&GameflowSession>,
        lobby: Option<&Value>,
        search: Option<&Value>,
        selection: Option<&Value>,
        extras: Option<&AuxSelectionExtras>,
    ) -> Self {
        Self::project_observed(
            phase,
            flow,
            lobby,
            search,
            AuxSelectionObservation {
                session: selection,
                extras,
                ..Default::default()
            },
        )
    }

    pub(crate) fn project_observed(
        phase: &str,
        flow: Option<&GameflowSession>,
        lobby: Option<&Value>,
        search: Option<&Value>,
        observed: AuxSelectionObservation<'_>,
    ) -> Self {
        let direct_selection = phase == "ChampSelect";
        let flow_missing = flow.is_none();
        let signed_in = known_puuid(observed.player);
        let select = observed.session.filter(|value| value.is_object());
        let select_game = select.and_then(|select| positive_id(&select["gameId"]));
        let draft_queue = select.and_then(|select| positive_id(&select["queueId"]));
        let config = lobby.and_then(|lobby| lobby.get("gameConfig"));
        let same_pick = || observed.current_champion.and_then(normalize_champion).is_some_and(|id| {
            select.and_then(|select| draft_player(select, signed_in))
                .and_then(|row| champion_id(&row["championId"])) == Some(id)
        });
        let owns_live_bench = direct_selection && signed_in.is_some() && select.is_some_and(|draft| {
            draft["benchEnabled"] == true
                && draft["isSpectating"] != true
                && draft["isCustomGame"] != true
                && live_draft(draft)
                && draft_player(draft, signed_in).and_then(|row| row["puuid"].as_str()) == signed_in
                && (observed.current_champion.is_none() || same_pick())
        });
        let opening_cards = signed_in.zip(select.and_then(opening_card_slot))
            .is_some_and(|(player, slot)| {
                let owner = known_puuid(slot["puuid"].as_str());
                // The live local cell and current-champion endpoint can agree on
                // an unpicked slot before the roster supplies its PUUID.
                owner.map_or(
                    !observed.presentation_only && (observed.accepted_ready_mode.is_some()
                        || observed.current_champion == Some(0)),
                    |owner| owner == player,
                )
            });
        let live_opening_slot = opening_cards && !observed.presentation_only
            && observed.current_champion.is_none_or(|id| id == 0)
            && select.is_some_and(|draft| draft["benchEnabled"] == true);
        let opening_live_bench = live_opening_slot
            && select.is_some_and(|draft| flow.is_none_or(|flow| opening_metadata_matches(draft, flow)));
        // Initial KIWI cards can arrive before either endpoint assigns a game ID.
        // A lagging ReadyCheck can still supply queue evidence for the opening.
        let waiting_for_first_cards = select.is_none()
            && signed_in.is_some() && observed.accepted_ready_mode.is_some();
        let opening = direct_selection && (opening_cards || waiting_for_first_cards);
        let opening_ready_handoff = opening && flow.is_some_and(|flow| {
            let ready_game = game_id(flow);
            flow.phase == "ReadyCheck" && compatible_ids(ready_game, select_game)
                && ready_game.is_none_or(|id| !observed.retired_game_ids.contains(&Some(id)))
        });
        let flow_refers_to_retired = flow.is_some_and(|flow| {
            flow_refers_to_retired_game(flow, &observed.retired_game_ids)
        });
        let replaced_retired_flow = !opening_ready_handoff
            && retired_flow_can_be_ignored(phase, flow, select, &observed);
        let replaced_identified_game = replaced_retired_flow && flow.and_then(game_id).is_some();
        // A fresh attachment may have no history of the game still reported by
        // gameflow. Show the independently verified board, without using that
        // conflicting response as permission to make changes.
        // Before the first pick both endpoints should agree on the empty
        // local slot. A missing owner is insufficient when game IDs conflict.
        let owns_empty_slot = direct_selection && live_opening_slot
            && observed.current_champion == Some(0)
            && select.and_then(opening_card_slot)
                .and_then(|slot| known_puuid(slot["puuid"].as_str())) == signed_in;
        let show_live_board_read_only = observed.allow_unconfirmed_attachment
            && !replaced_retired_flow
            && !observed.presentation_only
            && ((owns_live_bench && same_pick()) || owns_empty_slot)
            && select.is_some_and(has_selection_time)
            && draft_queue.and_then(AramMode::from_queue_id).is_some()
            && flow.is_some_and(|flow| {
                (flow.phase == "ChampSelect"
                    || (owns_empty_slot && matches!(flow.phase.as_str(),
                        "InProgress" | "WaitingForStats" | "PreEndOfGame" | "EndOfGame")))
                    && flow.queue_id() == draft_queue
                    && flow.game_data.as_ref().is_none_or(|game| game.is_custom_game != Some(true))
                    && game_id(flow).zip(select_game).is_some_and(|(flow_game, draft_game)| flow_game != draft_game)
            });
        let flow = if replaced_retired_flow || show_live_board_read_only { None } else { flow };
        // These three LCU endpoints advance independently after a ready check.
        // Promote using corroborated current draft evidence from this client.
        let promoted = matches!(phase, "" | "Matchmaking" | "ReadyCheck")
            && select.is_some_and(live_draft)
            && flow.is_some_and(|flow| {
                let flow_game = game_id(flow);
                let same_game = select_game.is_some() && select_game == flow_game;
                let same_aram_queue = draft_queue.and_then(AramMode::from_queue_id).is_some()
                    && flow.queue_id() == draft_queue;
                let confirms_live_pick = same_pick()
                    && (phase.is_empty() || (signed_in.is_some() && same_aram_queue));
                let confirms_opening = opening_cards
                    && compatible_ids(flow.queue_id(), draft_queue)
                    && (flow.queue_id().and_then(AramMode::from_queue_id).is_some()
                        || (phase.is_empty() && opening_live_bench));
                compatible_ids(select_game, flow_game)
                    && ((flow.phase == "ChampSelect" && (same_game || confirms_live_pick || confirms_opening))
                        || (flow.phase == "ReadyCheck" && same_game))
            });
        if promoted && config.is_some_and(|config| {
            config["isCustom"] == true
                || QueueIdentity::from_lcu(config["queueId"].as_u64(), config["gameMode"].as_str())
                    == QueueIdentity::Other
        }) {
            return Self::Unconfirmed;
        }
        let phase = if promoted { "ChampSelect" } else { phase };
        let mismatched_phase = flow.filter(|flow| !flow.phase.is_empty() && flow.phase != phase);
        let phase = match phase {
            "Lobby" => AuxPhase::Lobby,
            "Matchmaking" => AuxPhase::Matchmaking,
            "ReadyCheck" => AuxPhase::ReadyCheck,
            "ChampSelect" => AuxPhase::ChampSelect,
            "" if flow.is_some_and(|flow| matches!(flow.phase.as_str(), "ChampSelect" | "ReadyCheck")) => return Self::Unconfirmed,
            _ => return Self::Inactive,
        };
        let in_selection = phase == AuxPhase::ChampSelect;
        if in_selection
            && (select_game.is_some_and(|id| observed.retired_game_ids.contains(&Some(id)))
                || (flow_refers_to_retired && !replaced_retired_flow && !opening_ready_handoff))
        {
            return Self::Unconfirmed;
        }
        let config = config.filter(|_| !in_selection);
        // The phase endpoint and ChampSelect can advance before the gameflow
        // session leaves ReadyCheck. Keep its identity for bench swaps only.
        let same_ready_game = mismatched_phase.is_some_and(|ready| {
            ready.phase == "ReadyCheck"
                && select_game.is_some()
                && game_id(ready) == select_game
                && ready.queue_id().and_then(AramMode::from_queue_id).is_some()
                && QueueIdentity::from_lcu(None, ready.aux_game_mode()) != QueueIdentity::Other
                && compatible_ids(ready.queue_id(), draft_queue)
                && ready.game_data.as_ref().is_some_and(|data| data.is_custom_game == Some(false))
        });
        let flow = match mismatched_phase {
            Some(old) if opening_ready_handoff => Some(old),
            Some(old)
                if in_selection
                    && matches!(old.phase.as_str(), "None" | "Lobby" | "Matchmaking" | "ReadyCheck") =>
            {
                let same_game = select_game.is_some() && game_id(old) == select_game;
                if same_game
                    && old.game_data.as_ref().is_some_and(|data| data.is_custom_game == Some(true))
                {
                    return Self::Inactive;
                }
                if same_game {
                    let old_queue = old.queue_id();
                    if QueueIdentity::from_lcu(old_queue, old.aux_game_mode()) == QueueIdentity::Other {
                        if old_queue.is_some() {
                            return Self::Inactive;
                        }
                        if draft_queue.and_then(AramMode::from_queue_id).is_none() {
                            return Self::Unconfirmed;
                        }
                    }
                }
                // An older phase may fill in a missing queue for the same game.
                // If ChampSelect already reports its queue, use that observation.
                (same_game && draft_queue.is_none()).then_some(old)
            }
            Some(old) if direct_selection && draft_queue.and_then(AramMode::from_queue_id).is_some()
                && matches!(old.phase.as_str(), "InProgress" | "WaitingForStats" | "PreEndOfGame" | "EndOfGame")
                && game_id(old).zip(select_game).is_some_and(|(old, current)| old != current)
                && signed_in.is_some() && select.is_some_and(live_draft) && same_pick() => None,
            Some(_) => return Self::Unconfirmed,
            None => flow,
        };
        if in_selection
            && select.is_some_and(|select| {
                select["isSpectating"] == true || select["isCustomGame"] == true
            })
        {
            return Self::Inactive;
        }

        let lobby_queue = config.and_then(|config| positive_id(&config["queueId"]));
        let search_queue = search
            .filter(|_| matches!(phase, AuxPhase::Matchmaking | AuxPhase::ReadyCheck))
            .and_then(|search| positive_id(&search["queueId"]));
        if !compatible_ids(lobby_queue, search_queue) {
            return Self::Unconfirmed;
        }
        let selected_queue = if in_selection {
            draft_queue
        } else {
            lobby_queue.or(search_queue)
        };
        let flow_queue_id = flow.and_then(GameflowSession::queue_id);
        if matches!(phase, AuxPhase::Matchmaking | AuxPhase::ReadyCheck)
            && !compatible_ids(selected_queue, flow_queue_id)
        {
            return Self::Unconfirmed;
        }
        let queue = selected_queue.or(flow_queue_id);
        let config = config.filter(|_| compatible_ids(lobby_queue, queue));
        let matching_flow = flow.filter(|_| compatible_ids(flow_queue_id, queue));
        if config.is_some_and(|config| config["isCustom"] == true)
            || matching_flow
                .and_then(|flow| flow.game_data.as_ref())
                .is_some_and(|data| data.is_custom_game == Some(true))
        {
            return Self::Inactive;
        }
        let lobby_mode = config
            .and_then(|config| config["gameMode"].as_str().filter(|mode| !mode.is_empty()));
        let declared_mode = lobby_mode.or_else(|| matching_flow.and_then(GameflowSession::queue)
            .and_then(|q| q.game_mode.as_deref()).filter(|mode| !mode.is_empty()));
        // A map can be reused by several queues. It is weaker than the actual queue.
        let mode_label = if in_selection && queue.is_some() {
            declared_mode
        } else {
            declared_mode.or_else(|| matching_flow.and_then(GameflowSession::aux_game_mode))
        };
        let identity = if in_selection {
            let Some(identity) = QueueIdentity::from_draft(flow_queue_id, selected_queue, mode_label) else {
                return Self::Unconfirmed;
            };
            identity
        } else {
            QueueIdentity::from_lcu(queue, mode_label)
        };
        let same_game_mode = observed.previous_game_mode.filter(|_| {
            direct_selection && signed_in.is_some() && select_game.is_some() && queue.is_none()
                && select.is_some_and(live_draft)
        });
        let fallback_mode = same_game_mode.or(
            observed.accepted_ready_mode.filter(|_| opening && queue.is_none())
        );
        let game_mode = match identity {
            QueueIdentity::Aram(mode) => Some(mode),
            QueueIdentity::Unknown if fallback_mode.is_some() => fallback_mode,
            // Attaching in ChampSelect may miss the ready context entirely. The
            // current board is visible while the queue remains unconfirmed.
            QueueIdentity::Unknown if in_selection && opening_live_bench => None,
            _ if owns_live_bench && queue.is_none() => None,
            QueueIdentity::Other => return Self::Inactive,
            QueueIdentity::Unknown => return Self::Unconfirmed,
        };

        let mut view = AuxView {
            phase,
            game_id: matching_flow.filter(|_| phase == AuxPhase::ReadyCheck).and_then(game_id),
            queue_id: queue,
            selection_player: signed_in.filter(|_| phase == AuxPhase::ReadyCheck).map(str::to_owned),
            game_mode,
            queue_name: matching_flow
                .and_then(GameflowSession::aux_queue_name)
                .and_then(safe_label),
            map_name: matching_flow
                .and_then(GameflowSession::aux_map_name)
                .and_then(safe_label),
            mode_icon_path: matching_flow.and_then(GameflowSession::aux_mode_icon_path),
            party_size: None,
            queue_seconds: None,
            estimated_seconds: None,
            penalty_seconds: None,
            penalty_total_seconds: None,
            ready_response: None,
            ready_verified: observed.ready_verified,
            champion_id: None,
            team: Vec::new(),
            bench: Vec::new(),
            bench_enabled: false,
            timer_phase: None,
            local_player_cell_id: None,
            local_actions: Vec::new(),
            selection_actionable: false,
            bench_swap_actionable: false,
            first_pick_action_id: None,
            ready_round: observed.ready_round,
            numbered_draft_confirmed: false,
            pickable_champion_ids: None,
            subset_champion_ids: None,
            allow_subset_champion_picks: false,
            allow_rerolling: false,
            rerolls_remaining: 0,
            selected_skin_id: None,
            skin_selector_available: false,
            skin_selection_disabled: false,
            skins: Vec::new(),
        };
        if in_selection {
            let flow_game = matching_flow.and_then(game_id);
            if !compatible_ids(flow_game, select_game) {
                return Self::Unconfirmed;
            }
            // ReadyCheck lends its queue to the opening, without assigning a draft ID.
            view.game_id = if opening_ready_handoff { select_game } else { select_game.or(flow_game) };
            view.selection_player = signed_in.map(str::to_owned);
            let select = select.unwrap_or(&Value::Null);
            let cell = select["localPlayerCellId"]
                .as_i64()
                .filter(|&cell| cell >= 0);
            let player = draft_player(select, signed_in);
            let row_player = known_puuid(player.and_then(|player| player["puuid"].as_str()));
            if row_player
                .zip(signed_in)
                .is_some_and(|(roster, current)| roster != current)
            {
                return Self::Unconfirmed;
            }
            let roster_cell = player.and_then(|row| row["cellId"].as_i64()).filter(|&id| id >= 0);
            view.local_player_cell_id = roster_cell;
            let roster_pick = player.and_then(|player| champion_id(&player["championId"]));
            let current_pick = observed.current_champion.and_then(normalize_champion);
            // Opening cards and an absent roster cannot inherit an earlier champion.
            view.champion_id = if opening_cards || waiting_for_first_cards {
                roster_pick
            } else {
                current_pick.or(roster_pick)
            };
            view.timer_phase = select["timer"]["phase"]
                .as_str()
                .filter(|phase| matches!(*phase, "PLANNING" | "BAN_PICK" | "FINALIZATION" | "GAME_STARTING"))
                .map(str::to_owned);
            let queue_label_disagrees = queue.is_some() && mode_label.zip(game_mode)
                .is_some_and(|(label, mode)| label != mode.label());
            let queue_alias_confirmed = !queue_label_disagrees
                || (select_game.is_some() && select_game == flow_game && row_player == signed_in);
            let synchronized = queue_alias_confirmed && matching_flow.is_some_and(|flow| {
                flow.phase == "ChampSelect"
                    && (queue.is_some() || flow.aux_game_mode().is_some())
            });
            // A numbered live draft and the local champion can identify each other
            // while gameflow is unavailable or still reports a known retired game.
            let self_identified_draft = (flow_missing || replaced_identified_game)
                && select_game.is_some()
                && draft_queue.and_then(AramMode::from_queue_id).is_some()
                && row_player == signed_in
                && current_pick.is_some()
                && current_pick == roster_pick
                && matches!(view.timer_phase.as_deref(), Some("PLANNING" | "BAN_PICK" | "FINALIZATION"))
                && has_selection_time(select);
            view.selection_actionable = direct_selection
                && !observed.presentation_only
                && game_mode.is_some()
                && (synchronized || self_identified_draft)
                && signed_in.is_some()
                && cell.is_some()
                && cell == roster_cell
                && observed.current_champion.is_none_or(|id| normalize_champion(id) == roster_pick);
            view.numbered_draft_confirmed =
                view.selection_actionable && select_game.is_some() && select_game == flow_game;
            view.allow_subset_champion_picks = select["allowSubsetChampionPicks"] == true;
            view.allow_rerolling = select["allowRerolling"] == true;
            view.rerolls_remaining = select["rerollsRemaining"]
                .as_u64()
                .filter(|&count| count <= 99)
                .unwrap_or(0) as u32;
            if let Some((player, cell)) = player.zip(roster_cell) {
                view.local_actions = local_draft_actions(select, cell);
                view.team = draft_team(select, player, cell);
            }
            if let Some(extras) = observed.extras {
                view.pickable_champion_ids =
                    extras.pickable_champion_ids.as_deref().map(normalized_ids);
                view.subset_champion_ids =
                    extras.subset_champion_ids.as_deref().map(normalized_ids);
                view.selected_skin_id = extras.selected_skin_id;
                view.skin_selector_available = extras.skin_selector_available;
                view.skin_selection_disabled = extras.skin_selection_disabled;
                if view.champion_id.is_some()
                    && extras.selected_skin_champion_id == view.champion_id
                    && extras.skin_selector_available
                {
                    view.skins = extras
                        .skins
                        .iter()
                        .filter(|skin| skin.id > 0 && !skin.name.is_empty())
                        .take(100)
                        .cloned()
                        .collect();
                }
            }
            // The opening action belongs to the live draft even if gameflow is
            // still on ReadyCheck. Its proof does not unlock the other controls.
            let numbered_replacement_opening = replaced_identified_game && select_game.is_some()
                && observed.current_champion == Some(0);
            let confirmed_opening_queue = synchronized
                || (opening_ready_handoff && select_game.is_some() && select_game == flow_game
                    && queue_alias_confirmed && queue.and_then(AramMode::from_queue_id).is_some())
                || ((flow_missing || opening_ready_handoff || numbered_replacement_opening)
                    && row_player == signed_in && queue_alias_confirmed
                    && draft_queue.and_then(AramMode::from_queue_id).is_some())
                || ((flow_missing || opening_ready_handoff)
                    && observed.accepted_ready_mode.is_some_and(|mode| Some(mode) == game_mode));
            if direct_selection && confirmed_opening_queue
                && (opening_live_bench || (numbered_replacement_opening && live_opening_slot))
                && game_mode.is_some()
                && (row_player == signed_in || observed.current_champion == Some(0))
                && (select["isCustomGame"] == false
                    || matching_flow.and_then(|flow| flow.game_data.as_ref())
                        .is_some_and(|data| data.is_custom_game == Some(false)))
                && view.timer_phase.as_deref() == Some("BAN_PICK")
                && view.pickable_champion_ids.as_ref().zip(view.subset_champion_ids.as_ref())
                    .is_some_and(|(pickable, subset)| subset.iter().any(|id| pickable.contains(id)))
            {
                view.first_pick_action_id = roster_cell.and_then(|cell| first_local_pick_action(select, cell));
            }

            // Preserve display when LCU omits benchEnabled. Writes require true.
            if select["benchEnabled"] != false {
                for hero in select["benchChampions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|hero| champion_id(&hero["championId"]))
                {
                    if !view.bench.contains(&hero) {
                        view.bench.push(hero);
                        if view.bench.len() == 20 {
                            break;
                        }
                    }
                }
            }
            view.bench_enabled = select["benchEnabled"] == true;
            // A verified finalization bench must not grant permission for skins,
            // rerolls, dodging or automation while the full session is lagging.
            view.bench_swap_actionable = view.bench_enabled && view.champion_id.is_some()
                && (view.selection_actionable || (same_ready_game
                    && owns_live_bench && !observed.presentation_only
                    && cell.is_some() && cell == roster_cell
                    && same_pick() && game_mode.is_some()
                    && view.timer_phase.as_deref() == Some("FINALIZATION")
                    && has_selection_time(select)));
        } else {
            if config.is_some() {
                view.party_size = lobby
                    .and_then(|lobby| lobby["members"].as_array())
                    .map(Vec::len)
                    .filter(|size| (1..=20).contains(size));
            }
            if let Some(search) = search {
                if phase != AuxPhase::Lobby {
                    view.queue_seconds = bounded_seconds(&search["timeInQueue"]);
                    view.estimated_seconds = bounded_seconds(&search["estimatedQueueTime"]);
                }
                if phase == AuxPhase::Lobby {
                    view.penalty_seconds = search["errors"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|error| bounded_seconds(&error["penaltyTimeRemaining"]))
                        .max_by(f64::total_cmp);
                } else if phase == AuxPhase::Matchmaking {
                    view.penalty_seconds =
                        bounded_seconds(&search["lowPriorityData"]["penaltyTimeRemaining"]);
                    view.penalty_total_seconds =
                        bounded_seconds(&search["lowPriorityData"]["penaltyTime"]);
                }
                if phase == AuxPhase::ReadyCheck {
                    view.ready_response = match search["readyCheck"]["playerResponse"].as_str() {
                        Some("Accepted") => Some("Accepted"),
                        Some("Declined") => Some("Declined"),
                        Some("None") => Some("None"),
                        _ => None,
                    };
                }
            }
        }
        Self::Active(view)
    }

    pub(crate) fn view(&self) -> Option<&AuxView> {
        match self {
            Self::Active(view) => Some(view),
            _ => None,
        }
    }
}

impl AuxView {
    pub(crate) fn confirmed_mode(&self) -> Option<ConfirmedDraftMode> {
        if !matches!(self.phase, AuxPhase::ReadyCheck | AuxPhase::ChampSelect) {
            return None;
        }
        let mode = self.game_mode?;
        let from_accepted_ready = self.phase == AuxPhase::ReadyCheck
            && self.ready_verified && self.ready_response == Some("Accepted")
            && self.queue_id.and_then(AramMode::from_queue_id) == Some(mode);
        if self.game_id.is_none() && !from_accepted_ready {
            return None;
        }
        Some(ConfirmedDraftMode {
            game_id: self.game_id,
            ready_round: self.ready_round,
            player: self.selection_player.clone()?,
            mode,
            from_accepted_ready,
        })
    }

    pub(crate) fn allows_selection(&self, access: AuxSelectionAccess) -> bool {
        match access {
            AuxSelectionAccess::Controls => self.selection_actionable,
            AuxSelectionAccess::FirstCard => self.first_pick_action_id.is_some(),
            AuxSelectionAccess::BenchSwap => self.bench_swap_actionable,
        }
    }

    pub(crate) fn confirms_selection(&self, original: &Self, access: AuxSelectionAccess) -> bool {
        if !self.allows_selection(access)
            || !original.allows_selection(access)
            || self.game_mode != original.game_mode
            || self.selection_player != original.selection_player
            || self.local_player_cell_id != original.local_player_cell_id
            || original.queue_id.is_some_and(|id| self.queue_id != Some(id))
        {
            return false;
        }
        match access {
            AuxSelectionAccess::Controls => self.game_id == original.game_id,
            AuxSelectionAccess::BenchSwap => {
                self.game_id == original.game_id && self.ready_round == original.ready_round
                    && self.champion_id == original.champion_id
            }
            AuxSelectionAccess::FirstCard => {
                self.first_pick_action_id == original.first_pick_action_id
                    && self.ready_round == original.ready_round
                    && original.game_id.is_none_or(|id| self.game_id == Some(id))
            }
        }
    }
}

fn serialize_game_mode<S: Serializer>(
    mode: &Option<AramMode>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(mode.map(AramMode::label).unwrap_or_default())
}

fn normalized_ids(ids: &[u32]) -> Vec<u32> {
    let mut result = Vec::new();
    for &id in ids.iter().filter(|&&id| (1..100_000).contains(&id)) {
        if !result.contains(&id) {
            result.push(id);
        }
        if result.len() == 200 {
            break;
        }
    }
    result
}

fn safe_label(value: &str) -> Option<String> {
    (value.len() <= 96 && !value.chars().any(char::is_control)).then(|| value.to_owned())
}

fn draft_actions(selection: &Value) -> impl Iterator<Item = &Value> {
    selection["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .flatten()
}

pub(crate) fn first_local_pick_action(selection: &Value, cell: i64) -> Option<u64> {
    // ARAM's opening cards are simultaneous. Another player's active group
    // can precede the local unfinished pick in the live session.
    let mut local_picks = draft_actions(selection).filter(|action| {
        action["actorCellId"].as_i64() == Some(cell)
            && action["type"] == "pick"
            && action["completed"] == false
    });
    let id = local_picks.next()?["id"].as_u64()?;
    local_picks.next().is_none().then_some(id)
}

fn local_draft_actions(selection: &Value, cell: i64) -> Vec<LocalDraftAction> {
    draft_actions(selection)
        .filter(|action| action["actorCellId"].as_i64() == Some(cell))
        .filter_map(|action| {
            let id = action["id"].as_u64()?;
            let action_type = action["type"].as_str().filter(|kind| {
                !kind.is_empty() && kind.len() <= 32 && !kind.chars().any(char::is_control)
            })?;
            Some(LocalDraftAction {
                id,
                action_type: action_type.to_owned(),
                champion_id: champion_id(&action["championId"]).unwrap_or(0),
                completed: action["completed"] == true,
                is_in_progress: action["isInProgress"] == true,
            })
        })
        .take(32)
        .collect()
}

pub(crate) fn draft_team(selection: &Value, own: &Value, local_cell: i64) -> Vec<AuxTeamMember> {
    let Some(team) = selection["myTeam"].as_array().filter(|team| team.len() <= 10) else {
        return Vec::new();
    };
    let choosing_cells: Vec<_> = draft_actions(selection)
        .filter(|action| action["type"] == "pick" && action["completed"] == false)
        .filter_map(|action| action["actorCellId"].as_i64())
        .collect();
    let member = |row: &Value, cell_id, champion_id| AuxTeamMember {
        cell_id,
        is_local: cell_id == local_cell,
        champion_id,
        spells: ["spell1Id", "spell2Id"].map(|key| {
            positive_id(&row[key]).and_then(|id| u32::try_from(id).ok())
        }),
    };
    let mut members: Vec<_> = team
        .iter()
        .filter_map(|row| {
            let cell = row["cellId"].as_i64().filter(|&id| id >= 0 && id != local_cell)?;
            let champion = champion_id(&row["championId"])?;
            (!choosing_cells.contains(&cell)).then(|| member(row, cell, Some(champion)))
        })
        .collect();
    members.sort_by_key(|member| member.cell_id);
    members.dedup_by_key(|member| member.cell_id);
    members.truncate(4);
    let local = member(own, local_cell, champion_id(&own["championId"]));
    if !members.is_empty() || local.champion_id.is_some() || local.spells.iter().any(Option::is_some) {
        members.insert(0, local);
    }
    members
}

fn retired_flow_can_be_ignored(
    phase: &str,
    flow: Option<&GameflowSession>,
    select: Option<&Value>,
    observed: &AuxSelectionObservation<'_>,
) -> bool {
    let (Some(flow), Some(select), Some(player)) =
        (flow, select, known_puuid(observed.player))
    else {
        return false;
    };
    let current_game_id = positive_id(&select["gameId"]);
    let queue_id = positive_id(&select["queueId"]);
    if phase != "ChampSelect"
        || observed.retired_game_ids.iter().all(Option::is_none)
        || current_game_id.is_some_and(|id| observed.retired_game_ids.contains(&Some(id)))
        || !live_draft(select)
        || select["isCustomGame"] == true
        || select["isSpectating"] == true
    {
        return false;
    }
    let Some(own_player) = draft_player(select, Some(player)) else {
        return false;
    };
    let own_champion = champion_id(&own_player["championId"]);
    if own_player["puuid"].as_str() != Some(player)
        || observed.current_champion.and_then(normalize_champion).is_some_and(|current| Some(current) != own_champion)
    {
        return false;
    }
    if own_champion.is_none() {
        // A numbered draft may start with an unpicked local slot.
        if unpicked_draft_slot(select).is_none() {
            return false;
        }
    }

    // A replacement can expose its roster before it has a game ID. Use the
    // fresh roster and current-champion read for display, without taking the old ID.
    if current_game_id.is_none()
        && (observed.presentation_only
            || select["benchEnabled"] != true
            || observed.current_champion != Some(own_champion.unwrap_or(0))
            || queue_id.and_then(AramMode::from_queue_id).is_none()
            || !has_selection_time(select))
    {
        return false;
    }

    let old_id = game_id(flow);
    let exact_retired_id = old_id.is_some_and(|id| observed.retired_game_ids.contains(&Some(id)));
    match queue_id {
        Some(id) if AramMode::from_queue_id(id).is_some() => {}
        // Only a verified old game can be discarded without a new queue ID.
        // The owned live bench can be shown while the write gate stays closed.
        None if exact_retired_id && select["benchEnabled"] == true => {}
        _ => return false,
    }
    let old_matches_retired = if old_id.is_some() {
        exact_retired_id
    } else {
        matches!(
            flow.phase.as_str(),
            "None" | "Lobby" | "Matchmaking" | "ReadyCheck" | "InProgress"
                | "WaitingForStats" | "PreEndOfGame" | "EndOfGame" | "TerminatedInError"
        )
    };
    let old_queue_raw = flow.queue().and_then(|queue| queue.id);
    let old_queue = flow.queue_id();
    old_matches_retired
        && flow.game_data.as_ref().is_none_or(|data| data.is_custom_game != Some(true))
        && (old_queue_raw.is_none() || old_queue.is_some())
        && old_queue.is_none_or(|queue| exact_retired_id || Some(queue) == queue_id)
        && QueueIdentity::from_lcu(old_queue, flow.aux_game_mode()) != QueueIdentity::Other
}

fn flow_refers_to_retired_game(flow: &GameflowSession, retired_game_ids: &[Option<u64>]) -> bool {
    match game_id(flow) {
        Some(id) => retired_game_ids.contains(&Some(id)),
        None => retired_game_ids.iter().any(Option::is_some) && matches!(
            flow.phase.as_str(),
            "None" | "Lobby" | "Matchmaking" | "ReadyCheck" | "GameStart" | "InProgress"
                | "Reconnect" | "WaitingForStats" | "PreEndOfGame" | "EndOfGame"
                | "TerminatedInError"
        ),
    }
}

fn compatible_ids(left: Option<u64>, right: Option<u64>) -> bool {
    left.zip(right).is_none_or(|(left, right)| left == right)
}

fn live_draft(select: &Value) -> bool {
    let timer = &select["timer"];
    matches!(timer["phase"].as_str(), Some("PLANNING" | "BAN_PICK" | "FINALIZATION" | "GAME_STARTING"))
        && timer["adjustedTimeLeftInPhase"].as_u64().is_some_and(|ms| ms < 86_400_000)
        && select["myTeam"].as_array().is_some_and(|team| !team.is_empty())
}

fn has_selection_time(select: &Value) -> bool {
    let timer = &select["timer"];
    timer["isInfinite"] != true && timer["adjustedTimeLeftInPhase"].as_u64().is_some_and(|ms| ms > 0)
}

/// Opening events need their own player and compatible evidence from the current read.
pub(crate) fn opening_event_is_current(
    select: &Value,
    player: Option<&str>,
    flow: Option<&GameflowSession>,
) -> Option<bool> {
    let slot = opening_card_slot(select)?;
    let owner = known_puuid(slot["puuid"].as_str());
    Some(owner.is_some() && owner == player && flow.is_none_or(|flow| {
        matches!(flow.phase.as_str(), "" | "Matchmaking" | "ReadyCheck" | "ChampSelect")
            && opening_metadata_matches(select, flow)
    }))
}

fn opening_metadata_matches(select: &Value, flow: &GameflowSession) -> bool {
    compatible_ids(game_id(flow), positive_id(&select["gameId"]))
        && compatible_ids(flow.queue_id(), positive_id(&select["queueId"]))
        && QueueIdentity::from_lcu(flow.queue_id(), flow.aux_game_mode()) != QueueIdentity::Other
        && flow.game_data.as_ref().is_none_or(|data| data.is_custom_game != Some(true))
}

fn opening_card_slot(select: &Value) -> Option<&Value> {
    if select["allowSubsetChampionPicks"] != true
        || select["isCustomGame"] == true || select["isSpectating"] == true
    {
        return None;
    }
    unpicked_draft_slot(select)
}

fn unpicked_draft_slot(select: &Value) -> Option<&Value> {
    let timer = &select["timer"];
    if !matches!(timer["phase"].as_str(), Some("PLANNING" | "BAN_PICK"))
        || timer["isInfinite"] == true
        || !timer["adjustedTimeLeftInPhase"].as_u64().is_some_and(|ms| (1..86_400_000).contains(&ms))
    {
        return None;
    }
    let cell = select["localPlayerCellId"].as_i64().filter(|&cell| cell >= 0)?;
    let mut local = select["myTeam"].as_array()?.iter().filter(|row| row["cellId"] == cell);
    let row = local.next()?;
    (local.next().is_none() && (row["championId"].is_null() || row["championId"] == 0))
        .then_some(row)
}

fn draft_player<'a>(select: &'a Value, signed_in: Option<&str>) -> Option<&'a Value> {
    let team = select["myTeam"].as_array()?;
    let cell = select["localPlayerCellId"].as_i64().filter(|&cell| cell >= 0);
    if let Some(row) = cell.and_then(|cell| team.iter().find(|row| row["cellId"].as_i64() == Some(cell))) {
        return Some(row);
    }
    let puuid = signed_in?;
    let mut own = team.iter().filter(|row| row["puuid"].as_str() == Some(puuid));
    let first = own.next()?;
    own.next().is_none().then_some(first)
}

fn game_id(flow: &GameflowSession) -> Option<u64> {
    flow.game_data.as_ref()?.game_id.filter(|&id| id > 0)
}

fn positive_id(value: &Value) -> Option<u64> {
    value.as_u64().filter(|&id| id > 0)
}

fn champion_id(value: &Value) -> Option<u32> {
    normalize_champion(u32::try_from(value.as_u64()?).ok()?)
}

fn normalize_champion(id: u32) -> Option<u32> {
    (1..100_000).contains(&id).then_some(id)
}

fn bounded_seconds(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .filter(|value| (0.0..86_400.0).contains(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn view(activity: AuxActivity) -> Value {
        let AuxActivity::Active(view) = activity else {
            panic!("expected current ARAM activity, got {activity:?}");
        };
        json!(view)
    }

    #[test]
    fn lobby_search_and_ready_states_show_actual_values_without_a_gameflow_session() {
        let lobby = json!({
            "gameConfig": { "queueId": 450, "gameMode": "ARAM", "isCustom": false },
            "members": [{"puuid":"fixture-private-player"}, {"puuid":"fixture-private-friend"}]
        });
        let search = json!({
            "queueId": 450, "timeInQueue": 27.9, "estimatedQueueTime": 54.25,
            "readyCheck": { "playerResponse": "Accepted", "timer": 10.25 },
            "lowPriorityData": {"penaltyTimeRemaining":12.5,"penaltyTime":90.0,
                                "bustedLeaverAccessToken": "fixture-only-value"},
            "errors": [{"penaltyTimeRemaining":15.0},{"penaltyTimeRemaining":30.5}],
        });
        for (name, extra) in [
            ("Lobby", None),
            ("Matchmaking", Some(&search)),
            ("ReadyCheck", Some(&search)),
        ] {
            let data = view(AuxActivity::project(name, None, Some(&lobby), extra, None));
            assert_eq!(data["phase"], name);
            assert_eq!(data["gameMode"], "ARAM");
            assert_eq!(data["partySize"], 2);
            assert!(data.get("members").is_none());
            assert!(data.get("lowPriorityData").is_none());
            if name != "Lobby" {
                assert_eq!(data["queueSeconds"], 27.9);
                assert_eq!(data["estimatedSeconds"], 54.25);
            }
            if name == "ReadyCheck" {
                assert_eq!(data["readyResponse"], "Accepted");
            }
        }
        let lobby_view = view(AuxActivity::project(
            "Lobby",
            None,
            Some(&lobby),
            Some(&search),
            None,
        ));
        assert_eq!(lobby_view["penaltySeconds"], 30.5);
        let queue_view = view(AuxActivity::project(
            "Matchmaking",
            None,
            Some(&lobby),
            Some(&search),
            None,
        ));
        assert_eq!(queue_view["penaltySeconds"], 12.5);
        assert_eq!(queue_view["penaltyTotalSeconds"], 90.0);
    }

    #[test]
    fn keeps_real_queue_map_caption_and_only_a_checked_local_map_icon() {
        // The canonical map-12 entries for both queues use the same Riot asset.
        let badge = "lol-game-data/assets/content/src/LeagueClient/GameModeAssets/ARAM/img/game-select-icon-hover.png";
        for (id, mode, name) in [(450, "ARAM", "极地大乱斗"), (2400, "KIWI", "海克斯大乱斗")] {
            let flow: GameflowSession = serde_json::from_value(json!({
                "phase": "Lobby",
                "gameData": {"queue":{"id":id,"gameMode":mode,"name":name}},
                "map": {"gameMode":mode,"name":"嚎哭深渊",
                        "assets":{"game-select-icon-hover":badge}}
            }))
            .unwrap();
            let lobby = json!({"gameConfig":{"queueId":id,"gameMode":mode}});
            let data = view(AuxActivity::project(
                "Lobby",
                Some(&flow),
                Some(&lobby),
                None,
                None,
            ));
            assert_eq!(data["queueName"], name);
            assert_eq!(data["mapName"], "嚎哭深渊");
            assert_eq!(data["modeIconPath"], format!("/{badge}"));
        }
    }

    #[test]
    fn a_confirmed_ready_check_uses_its_number_despite_a_shared_or_stale_label() {
        for mode in ["ARAM", "CLASSIC"] {
            let flow: GameflowSession = serde_json::from_value(json!({
                "phase": "ReadyCheck",
                "gameData": {"gameId": 42, "queue": {"id": 2400, "gameMode": mode}}
            }))
            .unwrap();
            let lobby = json!({"gameConfig": {"queueId": 2400, "gameMode": mode}});
            let mut search = json!({"queueId": 2400, "readyCheck": {"playerResponse": "None"}});
            let activity = AuxActivity::project("ReadyCheck", Some(&flow), Some(&lobby), Some(&search), None);
            assert_eq!(view(activity)["gameMode"], "KIWI");
            search["queueId"] = json!(450);
            assert_eq!(
                AuxActivity::project("ReadyCheck", Some(&flow), Some(&lobby), Some(&search), None),
                AuxActivity::Unconfirmed
            );
        }
    }

    #[test]
    fn selection_shows_own_champion_and_bench_before_the_numeric_game_id_arrives() {
        let selection = json!({
            "queueId": 2400, "gameId": 0, "localPlayerCellId": 2, "isSpectating": false,
            "myTeam": [
                { "cellId": 1, "championId": 55, "puuid": "fixture-ally" },
                { "cellId": 2, "championId": 22, "puuid": "fixture-local" }
            ],
            "benchChampions": [{ "championId": 103 }, { "championId": 103 }, { "championId": 0 }],
            "timer": { "phase": "FINALIZATION", "adjustedTimeLeftInPhase": 17810 }
        });
        let data = view(AuxActivity::project(
            "ChampSelect",
            None,
            None,
            None,
            Some(&selection),
        ));
        assert_eq!(data["gameMode"], "KIWI");
        assert_eq!(data["championId"], 22);
        assert_eq!(data["bench"], json!([103]));
        assert_eq!(data["timerPhase"], "FINALIZATION");
        assert!(data.get("remainingSeconds").is_none());
        assert!(data.get("myTeam").is_none());
        assert!(data.get("gameId").is_none());
    }

    #[test]
    fn live_kiwi_selection_is_visible_while_gameflow_session_is_still_in_the_previous_phase() {
        let old_flow: GameflowSession = serde_json::from_value(json!({
            "phase": "ReadyCheck",
            "gameData": {"gameId":100,"queue":{"id":450,"gameMode":"ARAM"}}
        }))
        .unwrap();
        let mut selection = json!({
            "queueId": 2400, "gameId": 0, "isSpectating": false, "isCustomGame": false,
            "localPlayerCellId": 2,
            "myTeam": [{"cellId":2,"championId":103}],
            "benchEnabled": true, "benchChampions": [{"championId":22}],
            "timer": {"phase":"FINALIZATION","adjustedTimeLeftInPhase":20110}
        });
        for game_id in [0, 100] {
            selection["gameId"] = json!(game_id);
            let data = view(AuxActivity::project(
                "ChampSelect",
                Some(&old_flow),
                None,
                None,
                Some(&selection),
            ));
            assert_eq!(data["gameMode"], "KIWI");
            assert_eq!(data["championId"], 103);
            assert_eq!(data["bench"], json!([22]));
            assert_eq!(data["timerPhase"], "FINALIZATION");
            assert_eq!(data["selectionActionable"], false);
        }
        selection.as_object_mut().unwrap().remove("benchEnabled");
        let partial = view(AuxActivity::project(
            "ChampSelect", Some(&old_flow), None, None, Some(&selection),
        ));
        assert_eq!(partial["bench"], json!([22]));
        assert_eq!(partial["benchEnabled"], false);
    }

    #[test]
    fn confirmed_kiwi_draft_does_not_hide_the_panel_when_own_roster_or_selection_is_missing() {
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase": "ChampSelect", "map": {"gameMode":"KIWI"},
            "gameData": {"gameId":9280,"queue":{"id":2400}}
        }))
        .unwrap();
        let selection = json!({
            "localPlayerCellId":2, "myTeam": [{"cellId":1,"championId":55}],
            "benchChampions":[{"championId":22}],
            "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":20110}
        });
        for (sample, bench) in [(Some(&selection), json!([22])), (None, json!([]))] {
            let data = view(AuxActivity::project("ChampSelect", Some(&flow), None, None, sample));
            assert_eq!(data["phase"], "ChampSelect");
            assert_eq!(data["gameMode"], "KIWI");
            assert_eq!(data["championId"], Value::Null);
            assert_eq!(data["bench"], bench);
            assert_eq!(data["selectionActionable"], false);
        }
    }

    #[test]
    fn lagging_gameflow_supplies_the_mode_only_if_the_selection_confirms_its_game_id() {
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ReadyCheck","gameData":{"gameId":7812,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let mut selection = json!({"gameId":7812,"localPlayerCellId":2,
            "myTeam":[{"cellId":2,"championId":103}]});
        let data = view(AuxActivity::project("ChampSelect", Some(&flow), None, None, Some(&selection)));
        assert_eq!(data["gameMode"], "KIWI");
        assert_eq!(data["championId"], 103);
        assert_eq!(data["selectionActionable"], false);
        selection["gameId"] = json!(0);
        assert!(AuxActivity::project("ChampSelect", Some(&flow), None, None, Some(&selection)).view().is_none());
    }

    #[test]
    fn direct_current_champion_is_visible_without_a_roster_but_cannot_authorize_writes() {
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect", "gameData":{"gameId":88,"isCustomGame":false,"queue":{"id":2400}}
        })).unwrap();
        let mut selection = json!({"gameId":88,"queueId":2400,"localPlayerCellId":2,
            "benchChampions":[{"championId":22}],"myTeam":[{"cellId":1,"championId":55}]});
        let observe = |selection: &Value| {
            AuxActivity::project_observed("ChampSelect", Some(&flow), None, None,
                AuxSelectionObservation { session: Some(selection), current_champion: Some(103),
                    player: Some("local"), ..Default::default() })
        };
        let waiting = view(observe(&selection));
        assert_eq!(waiting["championId"], 103);
        assert_eq!(waiting["bench"], json!([22]));
        assert_eq!(waiting["selectionActionable"], false);
        selection["myTeam"] = json!([{"cellId":2,"puuid":"someone-else","championId":103}]);
        assert!(observe(&selection).view().is_none());
        selection["myTeam"] = json!([{"cellId":2,"puuid":"local","championId":103}]);
        let verified = observe(&selection);
        let verified = verified.view().unwrap();
        assert!(verified.selection_actionable);
        selection["gameId"] = json!(89);
        assert!(observe(&selection).view().is_none());
        selection["gameId"] = json!(88);
        selection["queueId"] = json!(420);
        assert!(observe(&selection).view().is_none());
        assert_eq!(AuxActivity::project("InProgress", Some(&flow), None, None, Some(&selection)),
            AuxActivity::Inactive);
    }

    #[test]
    fn selection_projection_exposes_only_safe_local_action_and_allowlisted_candidates() {
        let selection = json!({
            "queueId": 450, "gameId": 101, "localPlayerCellId": 2,
            "allowSubsetChampionPicks": true, "benchEnabled": true,
            "allowRerolling": true, "rerollsRemaining": 1,
            "timer": { "phase": "BAN_PICK", "adjustedTimeLeftInPhase": 5000 },
            "myTeam": [
                { "cellId": 1, "championId": 55, "puuid": "fixture-ally" },
                { "cellId": 2, "championId": 103, "puuid": "fixture-local" }
            ],
            "actions": [
                [{ "id": 40, "actorCellId": 1, "type": "pick", "championId": 55,
                    "completed": false, "isInProgress": true }],
                [{ "id": 0, "actorCellId": 2, "type": "pick", "championId": 0,
                    "completed": false, "isInProgress": true },
                 { "id": 42, "actorCellId": 2, "type": "pick", "championId": 0,
                    "completed": false, "isInProgress": false }]
            ],
            "benchChampions": [{ "championId": 103 }, { "championId": 0 }],
            "puuid": "must-not-project", "somePrivateField": "must-not-project"
        });
        let extras = AuxSelectionExtras {
            pickable_champion_ids: Some(vec![103, 57, 57, 0]),
            subset_champion_ids: Some(vec![57, 63, 0]),
            selected_skin_id: Some(1001),
            selected_skin_champion_id: Some(103),
            skin_selection_disabled: false,
            skin_selector_available: true,
            skins: vec![AuxSkin {
                id: 1001,
                name: "Synthetic skin".into(),
                is_chroma: false,
                preview_path: Some("/lol-game-data/assets/ASSETS/Characters/Ashe/Skins/Base/Images/ashe_splash_centered_0.jpg".into()),
            }],
        };
        let data = view(AuxActivity::project_with_extras(
            "ChampSelect",
            None,
            None,
            None,
            Some(&selection),
            Some(&extras),
        ));
        assert_eq!(data["timerPhase"], "BAN_PICK");
        assert_eq!(data["localPlayerCellId"], 2);
        assert_eq!(data["allowSubsetChampionPicks"], true);
        assert_eq!(data["benchEnabled"], true);
        assert_eq!(data["allowRerolling"], true);
        assert_eq!(data["rerollsRemaining"], 1);
        assert_eq!(data["pickableChampionIds"], json!([103, 57]));
        assert_eq!(data["subsetChampionIds"], json!([57, 63]));
        assert_eq!(data["localActions"].as_array().unwrap().len(), 2);
        assert_eq!(data["localActions"][0]["id"], 0);
        assert_eq!(data["localActions"][0]["type"], "pick");
        assert_eq!(data["selectedSkinId"], 1001);
        assert_eq!(data["skins"][0]["name"], "Synthetic skin");
        assert_eq!(data["skins"][0]["previewPath"], "/lol-game-data/assets/ASSETS/Characters/Ashe/Skins/Base/Images/ashe_splash_centered_0.jpg");
        assert!(data.get("puuid").is_none());
        assert!(data.get("somePrivateField").is_none());
        assert!(data.get("actions").is_none());
        assert!(data.get("myTeam").is_none());
    }

    #[test]
    fn uses_the_client_map_as_a_mode_fallback_and_rejects_a_conflicting_game_id() {
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase": "ChampSelect",
            "map": {"gameMode": "KIWI"},
            "gameData": {"gameId": 101}
        }))
        .unwrap();
        let mut selection = json!({
            "gameId": 0, "localPlayerCellId": 0,
            "myTeam": [{"cellId": 0, "championId": 103}]
        });
        let data = view(AuxActivity::project(
            "ChampSelect",
            Some(&flow),
            None,
            None,
            Some(&selection),
        ));
        assert_eq!(data["gameMode"], "KIWI");
        assert_eq!(data["championId"], 103);
        selection["gameId"] = json!(102);
        assert_eq!(
            AuxActivity::project("ChampSelect", Some(&flow), None, None, Some(&selection)),
            AuxActivity::Unconfirmed
        );
    }

    #[test]
    fn does_not_open_from_a_lobby_sample_during_a_known_phase_transition() {
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase": "InProgress",
            "gameData": {"queue": {"id": 450, "gameMode": "ARAM"}}
        }))
        .unwrap();
        let lobby = json!({"gameConfig":{"queueId": 450, "gameMode": "ARAM"}});
        assert_eq!(
            AuxActivity::project("Lobby", Some(&flow), Some(&lobby), None, None),
            AuxActivity::Unconfirmed
        );
    }

    #[test]
    fn waits_when_search_reports_a_different_queue_than_the_current_lobby() {
        let lobby = json!({"gameConfig":{"queueId": 420, "gameMode": "CLASSIC"}});
        let old_search =
            json!({"queueId":450,"timeInQueue":24.0,"readyCheck":{"playerResponse":"Accepted"}});
        for phase in ["Matchmaking", "ReadyCheck"] {
            assert_eq!(
                AuxActivity::project(phase, None, Some(&lobby), Some(&old_search), None),
                AuxActivity::Unconfirmed
            );
        }
    }

    #[test]
    fn rejects_spectators_and_non_aram_without_reusing_old_players() {
        for mode in ["CLASSIC", "ARAM", "KIWI"] {
            let ranked = json!({"gameConfig":{ "queueId": 420, "gameMode": mode }});
            assert_eq!(
                AuxActivity::project("Lobby", None, Some(&ranked), None, None),
                AuxActivity::Inactive,
                "ranked queue with a {mode} label"
            );
        }
        let spectator = json!({"queueId": 2400, "isSpectating": true, "localPlayerCellId": 0,
                               "myTeam":[{"cellId": 0, "championId": 103}]});
        assert_eq!(
            AuxActivity::project("ChampSelect", None, None, None, Some(&spectator)),
            AuxActivity::Inactive
        );
        assert_eq!(
            AuxActivity::project("ChampSelect", None, None, None, None),
            AuxActivity::Unconfirmed
        );
    }

    #[test]
    fn fresh_same_game_kiwi_draft_overtakes_a_late_phase_without_authorizing_writes() {
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":901,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let mut select = json!({
            "gameId":901,"queueId":2400,"localPlayerCellId":0,
            "myTeam":[{"cellId":1,"puuid":"ally","championId":55},
                      {"cellId":0,"puuid":"owner","championId":157}],
            "benchChampions":[{"championId":22}],
            "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":15710}
        });
        let observe = |phase, select: &Value| AuxActivity::project_observed(
            phase, Some(&flow), None, None,
            AuxSelectionObservation{session:Some(select),player:Some("owner"),
                current_champion:Some(157), ..Default::default()}
        );
        for phase in ["ReadyCheck", "Matchmaking", ""] {
            let data = view(observe(phase, &select));
            assert_eq!(data["phase"], "ChampSelect");
            assert_eq!(data["championId"], 157);
            assert_eq!(data["bench"], json!([22]));
            assert_eq!(data["timerPhase"], "FINALIZATION");
            assert_eq!(data["selectionActionable"], false);
        }
        for phase in ["Lobby", "InProgress", "PreEndOfGame", "None"] {
            assert!(observe(phase, &select).view().is_none());
        }
        select["gameId"] = json!(902);
        assert!(observe("ReadyCheck",&select).view().is_none());
    }

    #[test]
    fn ready_handoff_only_unlocks_the_verified_current_bench() {
        let ready = json!({"phase":"ReadyCheck","gameData":{"gameId":8522,"isCustomGame":false,
            "queue":{"id":2400,"gameMode":"KIWI"}}});
        let draft = json!({
            "gameId":8522,"queueId":2400,"localPlayerCellId":0,"isCustomGame":false,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":55}],
            "benchEnabled":true,"benchChampions":[{"championId":136}],
            "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":4600}
        });
        let observe = |flow: &Value, select: &Value, current, event| {
            let flow: GameflowSession = serde_json::from_value(flow.clone()).unwrap();
            AuxActivity::project_observed("ChampSelect", Some(&flow), None, None,
                AuxSelectionObservation {
                    session: Some(select), current_champion: current, player: Some("owner"),
                    presentation_only: event, retired_game_ids: [Some(8521), None], ready_round: 2,
                    ..Default::default()
                })
        };
        let result = observe(&ready, &draft, Some(55), false);
        let original = result.view().unwrap();
        let swap = AuxSelectionAccess::BenchSwap;
        assert!(original.allows_selection(swap));
        assert!(!original.allows_selection(AuxSelectionAccess::Controls));
        assert!(!original.allows_selection(AuxSelectionAccess::FirstCard));
        let mut shared = ready.clone();
        shared["gameData"]["queue"]["gameMode"] = json!("ARAM");
        assert!(observe(&shared, &draft, Some(55), false).view().unwrap().allows_selection(swap));
        let mut synchronized = ready.clone();
        synchronized["phase"] = json!("ChampSelect");
        let synced = observe(&synchronized, &draft, Some(55), false);
        let mut fresh = synced.view().unwrap().clone();
        assert!(fresh.confirms_selection(original, swap));
        fresh.ready_round += 1;
        assert!(!fresh.confirms_selection(original, swap));
        fresh.ready_round -= 1;
        fresh.champion_id = Some(22);
        assert!(!fresh.confirms_selection(original, swap));

        let blocked = |state: AuxActivity| {
            assert!(!state.view().is_some_and(|v| v.allows_selection(swap)), "{state:?}");
        };
        // A known retired flow may be discarded in favor of a verified new
        // draft. A selection that itself belongs to a retired game must fail.
        let mut stale = ready.clone();
        stale["gameData"]["gameId"] = json!(8521);
        let replacement = observe(&stale, &draft, Some(55), false);
        assert!(replacement.view().unwrap().selection_actionable);
        blocked(observe(&ready, &draft, None, false));
        blocked(observe(&ready, &draft, Some(22), false));
        blocked(observe(&ready, &draft, Some(55), true));
        for (field, value) in [
            ("/gameData/gameId", json!(0)),
            ("/gameData/gameId", json!(8523)), ("/gameData/queue/id", json!(450)),
            ("/gameData/queue/gameMode", json!("CLASSIC")),
            ("/gameData/isCustomGame", json!(true)),
        ] {
            let mut wrong = ready.clone();
            *wrong.pointer_mut(field).unwrap() = value;
            blocked(observe(&wrong, &draft, Some(55), false));
        }
        for (field, value) in [
            ("/myTeam/0/puuid", json!("someone-else")), ("/localPlayerCellId", json!(2)),
            ("/timer/phase", json!("BAN_PICK")), ("/timer/adjustedTimeLeftInPhase", json!(0)),
            ("/benchEnabled", json!(false)), ("/gameId", json!(0)), ("/gameId", json!(8521)),
            ("/isCustomGame", json!(true)),
        ] {
            let mut wrong = draft.clone();
            *wrong.pointer_mut(field).unwrap() = value;
            blocked(observe(&ready, &wrong, Some(55), false));
        }
    }

    #[test]
    fn late_ready_check_shows_the_live_kiwi_draft_before_both_game_ids_arrive() {
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":0,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let mut selection = json!({
            "gameId":913,"queueId":2400,"localPlayerCellId":0,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":77}],
            "benchEnabled":true,"benchChampions":[{"championId":268}],
            "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":1950}
        });
        let observe = |selection: &Value, champion, player| AuxActivity::project_observed(
            "ReadyCheck", Some(&flow), None, None,
            AuxSelectionObservation {
                session: Some(selection), current_champion: Some(champion), player,
                ..Default::default()
            },
        );
        let data = view(observe(&selection, 77, Some("owner")));
        assert_eq!(data["championId"], 77);
        assert_eq!(data["bench"], json!([268]));
        assert_eq!(data["timerPhase"], "FINALIZATION");
        assert_eq!(data["selectionActionable"], false);
        assert_eq!(observe(&selection, 55, Some("owner")), AuxActivity::Unconfirmed);
        assert_eq!(observe(&selection, 77, Some("different-player")), AuxActivity::Unconfirmed);
        selection["queueId"] = json!(420);
        assert_eq!(observe(&selection, 77, Some("owner")), AuxActivity::Unconfirmed);
    }

    #[test]
    fn draft_roster_supplies_own_pick_when_current_champion_or_local_cell_is_not_ready() {
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":901,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let mut select = json!({"gameId":901,"localPlayerCellId":0,
            "myTeam":[{"cellId":1,"puuid":"ally","championId":55},
                      {"cellId":0,"puuid":"owner","championId":157}]});
        let observe = |select: &Value, player| AuxActivity::project_observed("ChampSelect",
            Some(&flow), None,None, AuxSelectionObservation{session:Some(select),
                player, current_champion:Some(0), ..Default::default()});
        for cell in [json!(0), Value::Null] {
            select["localPlayerCellId"] = cell;
            let data = view(observe(&select, Some("owner")));
            assert_eq!(data["championId"], 157);
            assert_eq!(data["selectionActionable"], false);
        }
        assert!(view(observe(&select, Some("other")))["championId"].is_null());
    }

    #[test]
    fn new_verified_draft_does_not_inherit_last_games_terminal_flow_or_roster() {
        let mut old = json!({"phase":"EndOfGame","gameData":{"gameId":900,"queue":{"id":420,"gameMode":"CLASSIC"}}});
        let select = json!({"gameId":901,"queueId":2400,"localPlayerCellId":0,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":157}],
            "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":16000}});
        let sample = |flow: &Value, current| {
            let flow: GameflowSession = serde_json::from_value(flow.clone()).unwrap();
            AuxActivity::project_observed("ChampSelect", Some(&flow), None, None,
                AuxSelectionObservation{session:Some(&select), player:Some("owner"),
                    current_champion:current, ..Default::default()})
        };
        let shown = view(sample(&old, Some(157)));
        assert_eq!(shown["championId"], 157);
        assert_eq!(shown["selectionActionable"], false);
        assert!(sample(&old, Some(55)).view().is_none());
        old["gameData"]["gameId"] = json!(901);
        assert!(sample(&old, Some(157)).view().is_none());
    }

    #[test]
    fn second_verified_kiwi_draft_can_act_while_the_previous_game_is_still_reported() {
        let selection = json!({
            "gameId":8522,"queueId":2400,"localPlayerCellId":0,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":55}],
            "benchChampions":[{"championId":136}],
            "timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":5000}
        });
        let observe = |flow: Value, retired_game_id, current_champion| {
            let flow: GameflowSession = serde_json::from_value(flow).unwrap();
            AuxActivity::project_observed(
                "ChampSelect",
                Some(&flow),
                None,
                None,
                AuxSelectionObservation {
                    session: Some(&selection),
                    current_champion,
                    player: Some("owner"),
                    retired_game_ids: [retired_game_id, None],
                    ..Default::default()
                },
            )
        };
        let stale_same_phase = json!({
            "phase":"ChampSelect","gameData":{"gameId":8521,"queue":{"id":2400,"gameMode":"KIWI"}}
        });
        let stale_supported_other_queue = json!({
            "phase":"ChampSelect","gameData":{"gameId":8521,"queue":{"id":450,"gameMode":"ARAM"}}
        });
        let stale_terminal_without_id = json!({
            "phase":"EndOfGame","gameData":{"gameId":0,"queue":{"id":2400,"gameMode":"KIWI"}}
        });

        assert!(observe(stale_same_phase.clone(), Some(8520), Some(55)).view().is_none());
        assert!(!observe(stale_same_phase.clone(), Some(8521), None).view().unwrap().selection_actionable);
        for (flow, actionable) in [
            (stale_same_phase, true),
            (stale_supported_other_queue, true),
            (stale_terminal_without_id, false),
        ] {
            assert!(observe(flow.clone(), None, Some(55)).view().is_none());
            let AuxActivity::Active(projected) = observe(flow, Some(8521), Some(55)) else {
                panic!("expected fresh second-game projection");
            };
            assert_eq!(projected.game_id, Some(8522));
            assert!(!projected.numbered_draft_confirmed);
            let data = json!(projected);
            assert_eq!(data["gameMode"], "KIWI");
            assert_eq!(data["championId"], 55);
            assert_eq!(data["bench"], json!([136]));
            assert_eq!(data["selectionActionable"], actionable);
        }
        let shared_aram_label = json!({
            "phase":"ChampSelect","gameData":{"gameId":8522,"queue":{"id":2400,"gameMode":"ARAM"}}
        });
        let current = observe(shared_aram_label, Some(8521), Some(55));
        let current = current.view().unwrap();
        assert_eq!(current.game_mode, Some(AramMode::Kiwi));
        assert!(current.selection_actionable);
        assert!(current.numbered_draft_confirmed);
        let contradictory_zero_id = json!({
            "phase":"EndOfGame","gameData":{"gameId":0,"queue":{"id":450,"gameMode":"ARAM"}}
        });
        assert!(observe(contradictory_zero_id, Some(8521), Some(55)).view().is_none());

        let next_lobby: GameflowSession = serde_json::from_value(json!({
            "phase":"Lobby","gameData":{"gameId":0,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let room = AuxActivity::project_observed(
            "Lobby", Some(&next_lobby), None, None,
            AuxSelectionObservation { retired_game_ids: [Some(8521), None], ..Default::default() },
        );
        assert_eq!(room.view().map(|view| view.phase), Some(AuxPhase::Lobby));

        let flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":8521,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        for game_id in [0, 8521] {
            let mut stale_selection = selection.clone();
            stale_selection["gameId"] = json!(game_id);
            assert!(AuxActivity::project_observed(
                "ChampSelect", Some(&flow), None, None,
                AuxSelectionObservation {
                    session: Some(&stale_selection),
                    current_champion: Some(55),
                    player: Some("owner"),
                    retired_game_ids: [Some(8521), None],
                    ..Default::default()
                },
            ).view().is_none());
        }
        let mut non_aram_selection = selection.clone();
        non_aram_selection["queueId"] = json!(420);
        assert!(AuxActivity::project_observed(
            "ChampSelect", Some(&flow), None, None,
            AuxSelectionObservation {
                session: Some(&non_aram_selection),
                current_champion: Some(55),
                player: Some("owner"),
                retired_game_ids: [Some(8521), None],
                ..Default::default()
            },
        ).view().is_none());
        assert!(AuxActivity::project_observed(
            "ChampSelect", Some(&flow), None, None,
            AuxSelectionObservation {
                session: Some(&selection),
                current_champion: Some(103),
                player: Some("owner"),
                retired_game_ids: [Some(8521), None],
                ..Default::default()
            },
        ).view().is_none());
    }


    #[test]
    fn replacement_draft_shows_owned_bench_without_inheriting_the_retired_game() {
        let stale_flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":8522,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let mut draft = json!({
            "gameId":0,"queueId":2400,"localPlayerCellId":0,"isCustomGame":false,"isSpectating":false,
            "benchEnabled":true,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":54}],
            "benchChampions":[{"championId":55}],
            "timer":{"phase":"FINALIZATION","isInfinite":false,"adjustedTimeLeftInPhase":26000}
        });
        let observe = |board: &Value, player, current_champion, presentation_only| {
            AuxActivity::project_observed(
                "ChampSelect", Some(&stale_flow), None, None,
                AuxSelectionObservation {
                    session: Some(board), player, current_champion, presentation_only,
                    retired_game_ids: [Some(8522), None], ..Default::default()
                },
            )
        };
        let current = observe(&draft, Some("owner"), Some(54), false);
        let current = current.view().expect("HKSLGT_REPLACEMENT_CURRENT_BENCH");
        assert_eq!(current.phase, AuxPhase::ChampSelect);
        assert_eq!(current.game_id, None);
        assert_eq!(current.champion_id, Some(54));
        assert_eq!(current.bench, vec![55]);
        assert!(!current.selection_actionable);
        assert!(observe(&draft, Some("owner"), None, false).view().is_none());
        assert!(observe(&draft, Some("owner"), Some(103), false).view().is_none());
        assert!(observe(&draft, Some("other"), Some(54), false).view().is_none());
        assert!(observe(&draft, Some("owner"), Some(54), true).view().is_none());
        draft["queueId"] = json!(420);
        assert!(observe(&draft, Some("owner"), Some(54), false).view().is_none());
        draft["queueId"] = json!(2400);
        draft["gameId"] = json!(8522);
        assert!(observe(&draft, Some("owner"), Some(54), false).view().is_none());
        draft["gameId"] = json!(8524);
        let verified = observe(&draft, Some("owner"), Some(54), false);
        assert!(verified.view().unwrap().selection_actionable);
    }

    #[test]
    fn replacement_numbered_opening_pick_uses_the_live_draft_over_retired_gameflow() {
        let stale_flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":8521,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let mut draft = json!({
            "gameId":8522,"queueId":2400,"localPlayerCellId":0,"isCustomGame":false,"isSpectating":false,
            "benchEnabled":true,"allowSubsetChampionPicks":true,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":0}],
            "actions":[[{"id":18,"actorCellId":0,"type":"pick","completed":false}]],
            "timer":{"phase":"BAN_PICK","adjustedTimeLeftInPhase":9000}
        });
        let extras = AuxSelectionExtras {
            pickable_champion_ids: Some(vec![22, 55, 136]),
            subset_champion_ids: Some(vec![22, 55, 136]),
            ..Default::default()
        };
        let observe = |board: &Value, current_champion, presentation_only| {
            AuxActivity::project_observed(
                "ChampSelect", Some(&stale_flow), None, None,
                AuxSelectionObservation {
                    session: Some(board), extras: Some(&extras), player: Some("owner"),
                    current_champion, presentation_only, retired_game_ids: [Some(8521), None],
                    ..Default::default()
                },
            )
        };
        let current = observe(&draft, Some(0), false);
        let current = current.view().expect("expected a numbered opening board");
        assert_eq!(current.game_id, Some(8522));
        assert_eq!(current.first_pick_action_id, Some(18), "HKSLGT_REPLACEMENT_CURRENT_PICK");
        assert!(!current.selection_actionable);
        for unsupported in [
            observe(&draft, Some(22), false),
            observe(&draft, Some(0), true),
        ] {
            assert!(unsupported.view().is_none_or(|view| view.first_pick_action_id.is_none()));
        }
        draft["gameId"] = json!(0);
        let partial = observe(&draft, Some(0), false);
        let partial = partial.view().expect("the current opening cards should stay visible");
        assert_eq!(partial.game_id, None);
        assert_eq!(partial.first_pick_action_id, None);
        assert!(!partial.selection_actionable);
    }

    #[test]
    fn fresh_attachment_displays_owned_opening_cards_over_conflicting_gameflow() {
        let stale_flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":8521,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let current_flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":8522,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let draft = json!({
            "gameId":8522,"queueId":2400,"localPlayerCellId":0,"isCustomGame":false,"isSpectating":false,
            "benchEnabled":true,"allowSubsetChampionPicks":true,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":0}],
            "actions":[[{"id":18,"actorCellId":0,"type":"pick","completed":false}]],
            "timer":{"phase":"BAN_PICK","adjustedTimeLeftInPhase":9000}
        });
        let extras = AuxSelectionExtras {
            pickable_champion_ids: Some(vec![22, 55, 136]),
            subset_champion_ids: Some(vec![22, 55, 136]),
            ..Default::default()
        };
        let observe = |flow: &GameflowSession, board: &Value, current_champion, presentation_only| {
            AuxActivity::project_observed(
                "ChampSelect", Some(flow), None, None,
                AuxSelectionObservation {
                    session: Some(board), extras: Some(&extras), player: Some("owner"),
                    current_champion, presentation_only, allow_unconfirmed_attachment: true,
                    ..Default::default()
                },
            )
        };
        let opening = observe(&stale_flow, &draft, Some(0), false);
        let opening = opening.view().expect("HKSLGT_FRESH_OPENING_IDLE: expected the owned opening board");
        assert_eq!(opening.game_id, Some(8522));
        assert_eq!(opening.phase, AuxPhase::ChampSelect);
        assert!(opening.champion_id.is_none());
        assert_eq!(opening.subset_champion_ids, extras.subset_champion_ids);
        assert!(!opening.selection_actionable);
        assert_eq!(opening.first_pick_action_id, None);

        for previous_phase in ["InProgress", "WaitingForStats", "PreEndOfGame", "EndOfGame"] {
            let previous: GameflowSession = serde_json::from_value(json!({
                "phase":previous_phase,"gameData":{"gameId":8521,"queue":{"id":2400,"gameMode":"KIWI"}}
            })).unwrap();
            let arriving = observe(&previous, &draft, Some(0), false);
            let arriving = arriving.view().expect("owned opening over stale scoreboard");
            assert_eq!(arriving.game_id, Some(8522));
            assert_eq!(arriving.first_pick_action_id, None);
            assert!(!arriving.selection_actionable);
        }

        let confirmed = observe(&current_flow, &draft, Some(0), false);
        assert_eq!(confirmed.view().unwrap().first_pick_action_id, Some(18));

        let mut wrong_owner = draft.clone();
        wrong_owner["myTeam"][0]["puuid"] = json!("another-owner");
        let mut expired = draft.clone();
        expired["timer"]["adjustedTimeLeftInPhase"] = json!(0);
        for unsupported in [
            observe(&stale_flow, &wrong_owner, Some(0), false),
            observe(&stale_flow, &expired, Some(0), false),
            observe(&stale_flow, &draft, Some(103), false),
            observe(&stale_flow, &draft, None, false),
            observe(&stale_flow, &draft, Some(0), true),
        ] {
            assert!(unsupported.view().is_none());
        }
    }

    #[test]
    fn an_owned_second_draft_can_show_its_bench_while_the_queue_is_missing() {
        let stale_flow: GameflowSession = serde_json::from_value(json!({
            "phase":"ChampSelect","gameData":{"gameId":8521,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let selection = json!({
            "gameId":8522,"localPlayerCellId":0,"benchEnabled":true,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":77,"spell1Id":4,"spell2Id":32}],
            "benchChampions":[{"championId":55}],
            "timer":{"phase":"FINALIZATION","isInfinite":false,"adjustedTimeLeftInPhase":3000}
        });
        let observe = |selection: &Value, old_game| AuxActivity::project_observed(
            "ChampSelect", Some(&stale_flow), None, None,
            AuxSelectionObservation {
                session: Some(selection), current_champion: Some(77), player: Some("owner"),
                retired_game_ids: [old_game, None], ..Default::default()
            },
        );
        let data = view(observe(&selection, Some(8521)));
        assert_eq!(data["phase"], "ChampSelect");
        assert_eq!(data["championId"], 77);
        assert_eq!(data["bench"], json!([55]));
        assert_eq!(data["team"][0]["spells"], json!([4,32]));
        assert_eq!(data["selectionActionable"], false);

        assert!(observe(&selection, None).view().is_none());
        for (field, value) in [
            ("gameId", Value::Null), ("gameId", json!(8521)),
            ("queueId", json!(420)), ("benchEnabled", json!(false)),
        ] {
            let mut invalid = selection.clone();
            invalid[field] = value;
            assert!(observe(&invalid, Some(8521)).view().is_none(), "{field}");
        }
    }

    #[test]
    fn a_second_draft_displays_the_team_before_the_local_player_picks() {
        let retired_flow: GameflowSession = serde_json::from_value(json!({
            "phase":"EndOfGame","gameData":{"gameId":8521,"queue":{"id":2400,"gameMode":"KIWI"}}
        })).unwrap();
        let selection = json!({
            "gameId":8522,"queueId":2400,"localPlayerCellId":1,"allowSubsetChampionPicks":true,
            "timer":{"phase":"BAN_PICK","adjustedTimeLeftInPhase":9000},
            "myTeam":[
                {"cellId":0,"championId":55,"spell1Id":4,"spell2Id":32},
                {"cellId":1,"puuid":"owner","championId":0,"spell1Id":7,"spell2Id":6},
                {"cellId":2,"championId":0,"championPickIntent":103,"spell1Id":4},
                {"cellId":3,"championId":17,"spell1Id":14},
                {"cellId":4,"championId":22,"spell1Id":0,"spell2Id":-1}
            ],
            "actions":[[{"id":3,"type":"pick","actorCellId":3,"completed":false,"isInProgress":true}]],
            "theirTeam":[{"cellId":5,"championId":136,"spell1Id":4,"spell2Id":32}]
        });
        let observe = |selection: &Value, current_champion| AuxActivity::project_observed(
            "ChampSelect", Some(&retired_flow), None, None,
            AuxSelectionObservation {
                session: Some(selection), player: Some("owner"), current_champion,
                retired_game_ids: [Some(8521), None], ..Default::default()
            },
        );
        let data = view(observe(&selection, None));
        assert_eq!(data["phase"], "ChampSelect");
        assert!(data["championId"].is_null());
        assert_eq!(data["selectionActionable"], false);
        assert_eq!(data["team"], json!([
            {"cellId":1,"isLocal":true,"championId":null,"spells":[7,6]},
            {"cellId":0,"isLocal":false,"championId":55,"spells":[4,32]},
            {"cellId":4,"isLocal":false,"championId":22,"spells":[null,null]}
        ]));

        assert!(observe(&selection, Some(103)).view().is_none());
        for (key, value) in [("gameId", json!(8521)), ("queueId", json!(420)), (
            "timer", json!({"phase":"BAN_PICK","adjustedTimeLeftInPhase":0}),
        )] {
            let mut unconfirmed = selection.clone();
            unconfirmed[key] = value;
            assert!(observe(&unconfirmed, None).view().is_none(), "{key}");
        }
        let mut another_player = selection.clone();
        another_player["myTeam"][1]["puuid"] = json!("other");
        assert!(observe(&another_player, None).view().is_none());
    }

    #[test]
    fn a_new_connection_projects_the_live_unpicked_bench_before_queue_data() {
        let flow: GameflowSession = serde_json::from_value(json!({
            "phase": "ChampSelect", "gameData": {"gameId": 0}
        })).unwrap();
        let cards = json!({
            "gameId":0, "queueId":0, "localPlayerCellId":0,
            "benchEnabled":true, "allowSubsetChampionPicks":true,
            "timer":{"phase":"BAN_PICK", "adjustedTimeLeftInPhase":8000},
            "myTeam":[{"cellId":0, "championId":0, "spell1Id":7}]
        });
        let project = |phase, selection: &Value, flow: &GameflowSession, current, event| {
            AuxActivity::project_observed(phase, Some(flow), None, None,
                AuxSelectionObservation {
                    session: Some(selection), current_champion: current,
                    player: Some("owner"), presentation_only: event, ..Default::default()
                })
        };
        for phase in ["ChampSelect", ""] {
            let activity = project(phase, &cards, &flow, Some(0), false);
            let view = activity.view().unwrap();
            assert_eq!(view.phase, AuxPhase::ChampSelect);
            assert!(view.bench_enabled);
            assert!(view.game_mode.is_none() && !view.selection_actionable);
        }
        assert!(project("ChampSelect", &cards, &flow, Some(0), true).view().is_none());
        assert!(project("ChampSelect", &cards, &flow, Some(103), false).view().is_none());

        let mut foreign = cards.clone();
        foreign["myTeam"][0]["puuid"] = json!("another-owner");
        assert!(project("ChampSelect", &foreign, &flow, Some(0), false).view().is_none());

        let ranked: GameflowSession = serde_json::from_value(json!({
            "phase": "ReadyCheck", "gameData": {"gameId": 99, "queue": {"id": 420}}
        })).unwrap();
        assert!(project("ChampSelect", &cards, &ranked, Some(0), false).view().is_none());
    }

    #[test]
    fn only_a_verified_ready_answer_recovers_unnumbered_first_cards_with_no_queue() {
        let ready: GameflowSession = serde_json::from_value(json!({
            "phase": "ReadyCheck", "gameData": {"gameId": 0, "queue": {"id": 2400}}
        })).unwrap();
        let search = json!({"queueId": 2400, "readyCheck": {"playerResponse": "Accepted"}});
        let confirmation = |ready_verified| AuxActivity::project_observed(
            "ReadyCheck", Some(&ready), None, Some(&search),
            AuxSelectionObservation { player: Some("owner"), ready_verified, ..Default::default() },
        ).view().unwrap().confirmed_mode();
        assert!(confirmation(false).is_none());
        let mode = confirmation(true).unwrap();
        assert_eq!(mode.mode_for_opening(Some("other"), 0), None);
        assert_eq!(mode.mode_for_opening(Some("owner"), 1), None);

        let draft = json!({
            "gameId": 0, "queueId": 0, "localPlayerCellId": 0, "allowSubsetChampionPicks": true,
            "myTeam": [{"cellId": 0, "puuid": "owner", "championId": 0}],
            "timer": {"phase": "BAN_PICK", "adjustedTimeLeftInPhase": 9000}
        });
        let sample = |draft: &Value, flow: Option<&GameflowSession>, player| {
            let ready_mode = mode.agrees_with_observation(player, flow, Some(draft))
                .then(|| mode.mode_for_opening(player, 0)).flatten();
            AuxActivity::project_observed("ChampSelect", flow, None, None,
                AuxSelectionObservation {
                    session: Some(draft),
                    player,
                    accepted_ready_mode: ready_mode,
                    retired_game_ids: [Some(123), None],
                    current_champion: Some(103),
                    ..Default::default()
                })
        };
        let activity = sample(&draft, None, Some("owner"));
        let opening = activity.view().unwrap();
        assert!(opening.champion_id.is_none() && !opening.selection_actionable);
        assert_eq!(opening.game_mode, Some(AramMode::Kiwi));
        assert!(opening.confirmed_mode().is_none());
        assert!(sample(&draft, None, Some("other")).view().is_none());
        for (field, value) in [
            ("gameId", json!(123)),
            ("queueId", json!(420)),
            ("isSpectating", json!(true)),
            ("isCustomGame", json!(true)),
            ("myTeam", json!([
                {"cellId":0, "puuid":"owner", "championId":0},
                {"cellId":0, "puuid":"owner", "championId":0}
            ])),
            ("timer", json!({"phase":"BAN_PICK", "adjustedTimeLeftInPhase":0})),
        ] {
            let mut conflict = draft.clone();
            conflict[field] = value;
            assert!(sample(&conflict, None, Some("owner")).view().is_none(), "{field}");
        }
    }

    #[test]
    fn verified_ready_round_opens_only_the_current_local_cards() {
        let cards = json!({
            "gameId": 0, "queueId": 0, "localPlayerCellId": 0, "isCustomGame": false,
            "benchEnabled": true, "allowSubsetChampionPicks": true,
            "myTeam": [{"cellId": 0, "puuid": "owner", "championId": 0}],
            "timer": {"phase": "BAN_PICK", "adjustedTimeLeftInPhase": 10_000},
            "actions": [
                [{"id": 61, "actorCellId": 1, "type": "pick", "completed": false, "isInProgress": false}],
                [{"id": 0, "actorCellId": 0, "type": "pick", "completed": false, "isInProgress": true}]
            ]
        });
        let extras = AuxSelectionExtras {
            subset_champion_ids: Some(vec![22, 55, 136]),
            pickable_champion_ids: Some(vec![22, 55, 136]),
            ..Default::default()
        };
        let project = |draft: &Value, game_mode, current_champion, ready_round, presentation_only| {
            AuxActivity::project_observed(
                "ChampSelect", None, None, None,
                AuxSelectionObservation {
                    session: Some(draft), extras: Some(&extras), current_champion,
                    player: Some("owner"), accepted_ready_mode: game_mode,
                    ready_round, presentation_only, ..Default::default()
                },
            )
        };
        let mode = Some(AramMode::Kiwi);
        let current = project(&cards, mode, Some(0), 2, false);
        let current = current.view().unwrap();
        assert_eq!(current.first_pick_action_id, Some(0));
        assert!(!current.selection_actionable);
        assert!(!project(&cards, None, Some(0), 2, false).view().unwrap()
            .allows_selection(AuxSelectionAccess::FirstCard));
        let mut with_queue = cards.clone();
        with_queue["queueId"] = json!(2400);
        assert_eq!(project(&with_queue, None, Some(0), 2, false).view().unwrap()
            .first_pick_action_id, Some(0));
        for partial in [
            project(&cards, mode, Some(103), 2, false),
            project(&cards, mode, Some(0), 3, false),
            project(&cards, mode, Some(0), 2, true),
        ] {
            assert!(partial.view().is_none_or(|view| {
                !view.confirms_selection(current, AuxSelectionAccess::FirstCard)
            }));
        }
        let mut after = cards.clone();
        after["gameId"] = json!(8522);
        let numbered = project(&after, mode, Some(0), 2, false);
        assert!(numbered.view().unwrap().confirms_selection(current, AuxSelectionAccess::FirstCard));
        after["actions"][1][0]["id"] = json!(1);
        assert!(!project(&after, mode, Some(0), 2, false).view().unwrap()
            .confirms_selection(current, AuxSelectionAccess::FirstCard));
        after["actions"][1][0]["completed"] = json!(true);
        assert!(!project(&after, mode, Some(0), 2, false).view().unwrap()
            .allows_selection(AuxSelectionAccess::FirstCard));
    }

    #[test]
    fn a_queue_gap_uses_only_the_same_account_and_numbered_draft_without_copying_its_champions() {
        let ready: GameflowSession = serde_json::from_value(json!({"phase":"ReadyCheck",
            "gameData":{"gameId":901,"queue":{"id":2400,"gameMode":"KIWI"}}})).unwrap();
        let previous = AuxActivity::project_observed("ReadyCheck", Some(&ready), None, None,
            AuxSelectionObservation {player:Some("owner"), ..Default::default()});
        let previous = previous.view().unwrap().confirmed_mode().unwrap();
        let mut select = json!({"gameId":901,"localPlayerCellId":0,
            "myTeam":[{"cellId":0,"puuid":"owner","championId":157}],
            "benchChampions":[{"championId":22}],"timer":{"phase":"FINALIZATION","adjustedTimeLeftInPhase":16000}});
        let sample = |select: &Value, player| AuxActivity::project_observed("ChampSelect",
            None, None, None, AuxSelectionObservation {session:Some(select), player,
                previous_game_mode:previous.mode_for_same_game(player, select), ..Default::default()});
        let data = view(sample(&select, Some("owner")));
        assert_eq!(data["gameMode"], "KIWI");
        assert_eq!(data["timerPhase"], "FINALIZATION");
        assert_eq!(data["championId"], 157);
        assert_eq!(data["bench"], json!([22]));
        assert_eq!(data["selectionActionable"], false);
        assert!(sample(&select, Some("other")).view().is_none());
        assert!(sample(&select, None).view().is_none());
        select["queueId"] = json!(420);
        assert!(sample(&select, Some("owner")).view().is_none());
        select["queueId"] = Value::Null;
        for id in [0, 902] {
            select["gameId"] = json!(id);
            assert!(sample(&select, Some("owner")).view().is_none());
        }
    }
}
