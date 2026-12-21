use meta_harness_core::{Change, Difference, Direction, McpServer};

use crate::api::handoff::{BridgeConfigKind, BridgeDirection, unchanged};
use crate::mirror::Mirror;

fn instruction(direction: Direction) -> Difference {
    Difference {
        direction,
        change: Change::Instruction {
            name: "AGENTS.md".into(),
            text: Some("rules".into()),
        },
    }
}

#[test]
fn each_change_carries_its_kind_name_and_direction() {
    let server = Difference {
        direction: Direction::Remove,
        change: Change::McpServer {
            name: "old".into(),
            server: None::<McpServer>,
        },
    };

    for (difference, kind, direction) in [
        (
            instruction(Direction::Add),
            BridgeConfigKind::Instruction,
            BridgeDirection::Add,
        ),
        (
            instruction(Direction::Replace),
            BridgeConfigKind::Instruction,
            BridgeDirection::Replace,
        ),
        (server, BridgeConfigKind::McpServer, BridgeDirection::Remove),
    ] {
        let change = crossed(&difference);
        assert_eq!(change.kind, kind);
        assert_eq!(change.direction, direction);
    }
    assert_eq!(crossed(&instruction(Direction::Add)).name, "AGENTS.md");
}

#[test]
fn a_change_set_that_moved_since_it_was_shown_is_refused_and_an_unchanged_one_passes() {
    let shown = vec![instruction(Direction::Add)];

    assert_eq!(unchanged(&shown, &shown.clone()), Ok(()));
    assert_eq!(unchanged(&[], &[]), Ok(()));
    assert!(
        unchanged(&shown, &[]).is_err(),
        "a change that vanished is refused"
    );
    assert!(
        unchanged(&shown, &[instruction(Direction::Replace)]).is_err(),
        "a change whose direction moved is refused"
    );
}

#[test]
fn a_handoff_state_keeps_only_the_fields_of_its_own_state() {
    use crate::api::handoff::{BridgeHandoffState, handoff_of};
    use meta_harness_core::Handoff;

    let departed = handoff_of(Handoff::Departed {
        handoff_id: "h1".into(),
        environment_id: "env".into(),
        label: "studio".into(),
        thread_id: "thread-2".into(),
    });
    assert_eq!(departed.state, BridgeHandoffState::Departed);
    assert_eq!(departed.thread_id.as_deref(), Some("thread-2"));
    assert_eq!(departed.last_error, None);
    let failed = handoff_of(Handoff::Failed {
        handoff_id: "h2".into(),
        environment_id: "env".into(),
        label: "studio".into(),
        last_error: "Add it there first".into(),
    });
    assert_eq!(failed.state, BridgeHandoffState::Failed);
    assert_eq!(failed.thread_id, None);
    assert_eq!(failed.last_error.as_deref(), Some("Add it there first"));
}

#[test]
fn a_pending_or_departing_move_keeps_its_project_and_has_no_thread_yet() {
    use crate::api::handoff::{BridgeHandoffState, handoff_of};
    use meta_harness_core::Handoff;

    let pending = handoff_of(Handoff::Pending {
        handoff_id: "h3".into(),
        environment_id: "env".into(),
        label: "studio".into(),
        project_id: Some("project-1".into()),
        accepted_at: Some("2026-12-07T10:00:00Z".into()),
    });
    assert_eq!(pending.state, BridgeHandoffState::Pending);
    assert_eq!(pending.project_id.as_deref(), Some("project-1"));
    assert_eq!(pending.accepted_at.as_deref(), Some("2026-12-07T10:00:00Z"));
    assert_eq!(pending.thread_id, None);

    let departing = handoff_of(Handoff::Departing {
        handoff_id: "h4".into(),
        environment_id: "env".into(),
        label: "studio".into(),
        project_id: None,
    });
    assert_eq!(departing.state, BridgeHandoffState::Departing);
    assert_eq!(departing.project_id, None);
    assert_eq!(departing.last_error, None);
}

fn crossed(difference: &Difference) -> crate::api::handoff::BridgeConfigChange {
    difference.mirror()
}
