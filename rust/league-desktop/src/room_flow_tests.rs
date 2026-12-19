use super::*;
use serde_json::json;

#[test]
fn restored_strategy_values_reject_invalid_actions_and_durations() {
    assert!(!valid_gameflow_setting("autoMatchmakingRematchFixedDuration", &json!(-1)));
    assert!(!valid_gameflow_setting("autoMatchmakingRematchStrategy", &json!("always")));
    assert!(!valid_gameflow_setting("invitationHandlingStrategies", &json!({"<DEFAULT>":"join"})));
    for mode in ["fixed-duration", "estimated-duration", "never"] {
        assert!(valid_gameflow_setting("autoMatchmakingRematchStrategy", &json!(mode)));
    }
    assert!(valid_gameflow_setting("invitationHandlingStrategies", &json!({"<DEFAULT>":"ignore","KIWI":"accept"})));
}

fn snapshot(
    phase: AuxPhase,
    queue: u64,
    local: &str,
    lobby: &Value,
    search: Option<&Value>,
) -> RoomSample {
    let config = json!({"queueId": queue});
    let mut lobby = lobby.clone();
    lobby["gameConfig"] = config;
    RoomSample::new(
        ClientInstance {
            pid: 44,
            created_at: 1234,
        },
        phase,
        local,
        Some(&lobby),
        search,
        true,
    )
}

fn party() -> Value {
    json!({"partyId":"test-party", "canStartActivity":true,
        "members":[{"puuid":"tester","isLeader":true}],
        "invitations":[]})
}

#[test]
fn search_status_honors_the_actual_leader_penalty_pending_invite_and_party_size_in_order() {
    let options = RoomOptions {
        search: true,
        minimum_members: 2,
        ..Default::default()
    };
    let mut lobby = party();
    lobby["invitations"] = json!([{"state":"Pending"}]);
    let penalty = json!({"errors":[{"penaltyTimeRemaining":0},{"penaltyTimeRemaining":4.25}]});
    let status = |lobby: &Value, search: Option<&Value>| {
        snapshot(AuxPhase::Lobby, 450, "tester", lobby, search).status(&options)
    };
    lobby["members"][0]["isLeader"] = json!(false);
    assert_eq!(status(&lobby, Some(&penalty)), "not-the-leader");
    lobby["members"][0]["isLeader"] = json!(true);
    assert_eq!(status(&lobby, Some(&penalty)), "waiting-for-penalty-time");
    assert_eq!(status(&lobby, None), "waiting-for-invitees");
    lobby["invitations"][0]["state"] = json!("Accepted");
    assert_eq!(status(&lobby, None), "insufficient-members");
    lobby["members"]
        .as_array_mut()
        .unwrap()
        .push(json!({"puuid":"friend","isLeader":false}));
    assert_eq!(status(&lobby, None), "can-start-activity");
    lobby["canStartActivity"] = json!(false);
    assert_eq!(status(&lobby, None), "cannot-start-activity");
}

#[test]
fn cancellation_survives_unchanged_polls_and_rearms_for_new_lobby_or_ready_check() {
    let mut room = RoomFlow::default();
    room.options.search = true;
    room.options.accept = true;
    room.options.search_delay = Duration::from_secs(5);
    room.options.accept_delay = Duration::from_secs(2);
    let now = Instant::now();
    let lobby = party();
    let room_sample = snapshot(AuxPhase::Lobby, 450, "tester", &lobby, None);
    assert_eq!(room.observe(Some(&room_sample), now, 1000), None);
    assert_eq!(room.fields()["willSearchMatchAt"], 6000);
    room.cancel(RoomAction::StartMatchmaking);
    assert_eq!(
        room.observe(Some(&room_sample), now + Duration::from_secs(8), 9000),
        None
    );
    let ready = snapshot(
        AuxPhase::ReadyCheck,
        450,
        "tester",
        &lobby,
        Some(&json!({"readyCheck":{"playerResponse":"None"}})),
    );
    assert_eq!(room.observe(Some(&ready), now, 1000), None);
    assert_eq!(room.fields()["willAcceptAt"], 3000);
    assert_eq!(
        room.observe(Some(&ready), now + Duration::from_secs(2), 3000),
        Some(RoomAction::AcceptReadyCheck)
    );
    room.cancel(RoomAction::AcceptReadyCheck);
    assert_eq!(
        room.observe(Some(&ready), now + Duration::from_secs(3), 4000),
        None
    );
    room.observe(Some(&room_sample), now, 1000);
    assert_eq!(
        room.observe(Some(&room_sample), now + Duration::from_secs(5), 6000),
        Some(RoomAction::StartMatchmaking)
    );
}

#[test]
fn an_answered_check_and_a_changed_party_never_consume_a_previous_timer() {
    let mut room = RoomFlow::default();
    room.options.accept = true;
    room.options.accept_delay = Duration::from_secs(8);
    let now = Instant::now();
    let mut lobby = party();
    let waiting = json!({"readyCheck":{"playerResponse":"None"}});
    let accepted = json!({"readyCheck":{"playerResponse":"Accepted"}});
    let a = snapshot(AuxPhase::ReadyCheck, 2400, "tester", &lobby, Some(&waiting));
    room.observe(Some(&a), now, 100);
    let b = snapshot(
        AuxPhase::ReadyCheck,
        2400,
        "tester",
        &lobby,
        Some(&accepted),
    );
    assert_eq!(
        room.observe(Some(&b), now + Duration::from_secs(8), 8100),
        None
    );
    assert_eq!(room.fields()["willAcceptAt"], -1);
    lobby["partyId"] = json!("second-party");
    let second = snapshot(AuxPhase::ReadyCheck, 2400, "tester", &lobby, Some(&waiting));
    assert_eq!(
        room.observe(Some(&second), now + Duration::from_secs(9), 9100),
        None
    );
    assert_eq!(room.fields()["willAcceptAt"], 17100);
    room.observe(None, now, 100);
    assert_eq!(room.fields()["willAcceptAt"], -1);
}

#[test]
fn a_manual_answer_prevents_a_second_or_conflicting_answer_in_the_same_check() {
    let mut room = RoomFlow::default();
    room.options.accept = true;
    let check = snapshot(
        AuxPhase::ReadyCheck,
        2400,
        "tester",
        &party(),
        Some(&json!({"readyCheck":{"playerResponse":"None"}})),
    );
    let now = Instant::now();
    assert_eq!(
        room.observe(Some(&check), now, 500),
        Some(RoomAction::AcceptReadyCheck)
    );
    assert!(room.current(&check, RoomAction::DeclineReadyCheck, false));
    room.mark_sent(RoomAction::DeclineReadyCheck);
    assert!(!room.current(&check, RoomAction::AcceptReadyCheck, true));
    assert!(!room.current(&check, RoomAction::AcceptReadyCheck, false));
    assert_eq!(room.observe(Some(&check), now, 500), None);
    room.manual_retry_after_error(&check, RoomAction::DeclineReadyCheck);
    assert!(room.current(&check, RoomAction::AcceptReadyCheck, false));
    assert!(!room.current(&check, RoomAction::AcceptReadyCheck, true));
}

#[test]
fn enabling_auto_accept_during_a_ready_check_applies_to_the_next_check() {
    let mut room = RoomFlow::default();
    let waiting = snapshot(
        AuxPhase::ReadyCheck,
        450,
        "tester",
        &party(),
        Some(&json!({"readyCheck":{"playerResponse":"None"}})),
    );
    let now = Instant::now();
    assert_eq!(room.observe(Some(&waiting), now, 100), None);
    room.options.accept = true;
    assert_eq!(room.observe(Some(&waiting), now, 100), None);
    let searching = snapshot(AuxPhase::Matchmaking, 450, "tester", &party(), None);
    room.observe(Some(&searching), now, 100);
    assert_eq!(
        room.observe(Some(&waiting), now, 100),
        Some(RoomAction::AcceptReadyCheck)
    );
}

#[test]
fn a_second_ready_round_in_the_same_party_gets_its_own_timer_and_one_answer() {
    let sample = snapshot(
        AuxPhase::ReadyCheck,
        2400,
        "tester",
        &party(),
        Some(&json!({"readyCheck":{"state":"InProgress","playerResponse":"None"}})),
    );
    let mut flow = RoomFlow::default();
    flow.options.accept = true;
    flow.options.accept_delay = Duration::from_secs(2);
    let start = Instant::now();
    let first = sample.clone().with_ready_round(0, None);
    let second = sample.with_ready_round(1, None);
    assert!(flow.observe(Some(&first), start, 0).is_none());
    assert!(flow
        .observe(Some(&first), start + Duration::from_secs(2), 2000)
        .is_some());
    flow.mark_sent(RoomAction::AcceptReadyCheck);
    assert!(flow
        .observe(Some(&first), start + Duration::from_secs(3), 3000)
        .is_none());
    assert!(flow
        .observe(Some(&second), start + Duration::from_secs(3), 3000)
        .is_none());
    assert!(!flow.current(&first, RoomAction::AcceptReadyCheck, true));
    assert_eq!(flow.fields()["willAcceptAt"], 5000);
    assert!(flow
        .observe(Some(&second), start + Duration::from_secs(4), 4000)
        .is_none());
    assert_eq!(
        flow.observe(Some(&second), start + Duration::from_secs(5), 5000),
        Some(RoomAction::AcceptReadyCheck)
    );
    flow.mark_sent(RoomAction::AcceptReadyCheck);
    assert!(flow
        .observe(Some(&second), start + Duration::from_secs(6), 6000)
        .is_none());
}

#[test]
fn either_manual_response_can_be_reversed_after_the_client_confirms_it() {
    let now = Instant::now();
    let mut room = RoomFlow::default();
    let lobby = party();
    let sample = |response| {
        snapshot(
            AuxPhase::ReadyCheck,
            450,
            "tester",
            &lobby,
            Some(&json!({"readyCheck":{"state":"InProgress","playerResponse":response}})),
        )
    };
    let pending = sample("None");
    room.observe(Some(&pending), now, 100);
    room.mark_sent(RoomAction::AcceptReadyCheck);
    assert!(!room.current(&pending, RoomAction::DeclineReadyCheck, false));
    let accepted = sample("Accepted");
    assert!(accepted.allows(RoomAction::DeclineReadyCheck));
    assert!(!accepted.allows(RoomAction::AcceptReadyCheck));
    assert!(room.current(&accepted, RoomAction::DeclineReadyCheck, false));
    room.mark_sent(RoomAction::DeclineReadyCheck);
    assert!(!room.current(&accepted, RoomAction::DeclineReadyCheck, false));
    let declined = sample("Declined");
    assert!(declined.allows(RoomAction::AcceptReadyCheck));
    assert!(room.current(&declined, RoomAction::AcceptReadyCheck, false));
    assert!(!room.current(&declined, RoomAction::AcceptReadyCheck, true));
}

#[test]
fn polling_detects_a_new_game_id_without_rearming_on_duplicate_reads() {
    let pending = snapshot(
        AuxPhase::ReadyCheck,
        450,
        "tester",
        &party(),
        Some(&json!({"readyCheck":{"state":"InProgress","playerResponse":"None"}})),
    );
    let first = pending.clone().with_ready_round(0, Some(78));
    let next = pending.with_ready_round(0, Some(79));
    let now = Instant::now();
    let mut flow = RoomFlow::default();
    flow.options.accept = true;
    let accept = RoomAction::AcceptReadyCheck;
    assert_eq!(flow.observe(Some(&first), now, 0), Some(accept));
    flow.mark_sent(accept);
    assert!(flow.observe(Some(&first), now, 0).is_none());
    assert_eq!(flow.observe(Some(&next), now, 0), Some(accept));
    assert!(!flow.current(&first, accept, true));
    assert!(!next.round_is_current(0, true));
    assert!(flow.current(&next, accept, true));
}

#[test]
fn a_failed_penalty_read_cannot_start_a_search_and_invitee_wait_can_be_disabled() {
    let mut lobby = party();
    lobby["invitations"] = json!([{"state":"Pending"}]);
    let options = RoomOptions {
        search: true,
        wait_for_invitees: false,
        ..Default::default()
    };
    let room = snapshot(AuxPhase::Lobby, 2400, "tester", &lobby, None);
    assert_eq!(
        room.automatic_action(&options),
        Some(RoomAction::StartMatchmaking)
    );
    let unread = RoomSample::new(
        room.instance,
        AuxPhase::Lobby,
        "tester",
        Some(&lobby),
        None,
        false,
    );
    assert_eq!(unread.automatic_action(&options), None);
    let unknown_player = snapshot(AuxPhase::Lobby, 2400, "another", &lobby, None);
    assert_eq!(unknown_player.automatic_action(&options), None);
}

#[test]
fn a_cancelled_ready_timer_survives_an_empty_response_but_not_a_new_round() {
    let mut flow = RoomFlow::default();
    flow.options.accept = true;
    flow.options.accept_delay = Duration::from_secs(2);
    let now = Instant::now();
    let waiting = snapshot(
        AuxPhase::ReadyCheck, 2400, "tester", &party(),
        Some(&json!({"readyCheck":{"playerResponse":"None"}})),
    ).with_ready_round(7, None);
    let mut unknown = waiting.clone();
    unknown.ready = None;
    let accept = RoomAction::AcceptReadyCheck;
    flow.observe(Some(&waiting), now, 100);
    flow.cancel(accept);
    flow.observe(Some(&unknown), now, 200);
    flow.observe(Some(&waiting), now, 300);
    assert_eq!(flow.fields()["willAcceptAt"], -1);
    assert_eq!(flow.observe(Some(&waiting), now + Duration::from_secs(3), 3300), None);
    assert!(flow.current(&waiting, accept, false), "manual confirmation remains available");
    let next = waiting.with_ready_round(8, None);
    let later = now + Duration::from_secs(4);
    assert_eq!(flow.observe(Some(&next), later, 4300), None);
    assert_eq!(flow.observe(Some(&next), later + Duration::from_secs(2), 6300), Some(accept));
}

#[test]
fn a_sent_search_rearms_only_after_a_verified_lobby_eligibility_transition() {
    let mut flow = RoomFlow::default();
    flow.options.search = true;
    flow.options.search_delay = Duration::from_secs(2);
    let now = Instant::now();
    let active = snapshot(AuxPhase::Lobby, 2400, "tester", &party(), None);
    let start = RoomAction::StartMatchmaking;
    flow.observe(Some(&active), now, 1000);
    flow.mark_sent(start);
    let mut lobby = active.clone();
    lobby.can_start = None;
    flow.observe(Some(&lobby), now, 1000);
    flow.observe(Some(&active), now, 1000);
    assert_eq!(flow.fields()["willSearchMatchAt"], -1);
    lobby.can_start = Some(false);
    flow.observe(Some(&lobby), now, 1000);
    flow.observe(Some(&active), now, 1000);
    assert_eq!(flow.fields()["willSearchMatchAt"], 3000);
    assert_eq!(flow.observe(Some(&active), now + Duration::from_secs(2), 3000), Some(start));
    assert!(flow.current(&active, start, true));
    flow.mark_sent(start);
    assert_eq!(flow.observe(Some(&active), now + Duration::from_secs(5), 6000), None);
    flow.options.search = false;
    flow.observe(Some(&lobby), now, 6000);
    flow.observe(Some(&active), now, 7000);
    assert_eq!(flow.fields()["willSearchMatchAt"], -1);
}

#[test]
fn an_unconfirmed_poll_does_not_repeat_a_write_or_revive_a_user_cancelled_timer() {
    let mut room = RoomFlow::default();
    room.options.accept = true;
    let now = Instant::now();
    let pending = snapshot(
        AuxPhase::ReadyCheck,
        450,
        "tester",
        &party(),
        Some(&json!({"readyCheck":{"playerResponse":"None"}})),
    );
    room.observe(Some(&pending), now, 10);
    room.mark_sent(RoomAction::AcceptReadyCheck);
    room.suspend();
    assert_eq!(room.fields()["activityStartStatus"], "unavailable");
    assert_eq!(room.observe(Some(&pending), now, 10), None);
    room.observe(None, now, 10);
    room.observe(Some(&pending), now, 10);
    room.cancel(RoomAction::AcceptReadyCheck);
    room.suspend();
    assert_eq!(room.observe(Some(&pending), now, 10), None);
}
