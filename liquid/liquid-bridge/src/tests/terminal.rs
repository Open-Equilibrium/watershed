use meta_harness_core::TerminalEvent;

use crate::api::terminal::{BridgeTerminalEvent, BridgeTerminalKind, grid};

#[test]
fn every_terminal_event_keeps_its_kind_text_size_and_exit_across_the_bridge() {
    let snapshot = BridgeTerminalEvent::from(TerminalEvent::Snapshot {
        status: "running".to_owned(),
        history: "$ ls".to_owned(),
        history_sequence_state: Some(4),
        cols: Some(120),
        rows: Some(40),
    });
    assert_eq!(snapshot.kind, BridgeTerminalKind::Snapshot);
    assert_eq!(snapshot.status, "running");
    assert_eq!(snapshot.text, "$ ls");
    assert_eq!(
        (
            snapshot.history_sequence_state,
            snapshot.cols,
            snapshot.rows
        ),
        (Some(4), Some(120), Some(40))
    );

    let output = BridgeTerminalEvent::from(TerminalEvent::Output {
        data: "hi\n".to_owned(),
    });
    assert_eq!(
        (output.kind, output.text.as_str()),
        (BridgeTerminalKind::Output, "hi\n")
    );

    let exited = BridgeTerminalEvent::from(TerminalEvent::Exited { exit_code: Some(2) });
    assert_eq!(
        (exited.kind, exited.exit_code),
        (BridgeTerminalKind::Exited, Some(2))
    );

    let error = BridgeTerminalEvent::from(TerminalEvent::Error {
        message: "boom".to_owned(),
    });
    assert_eq!(
        (error.kind, error.text.as_str()),
        (BridgeTerminalKind::Error, "boom")
    );

    let activity = BridgeTerminalEvent::from(TerminalEvent::Activity {
        cols: Some(80),
        rows: Some(24),
        has_running_subprocess: true,
    });
    assert_eq!(activity.kind, BridgeTerminalKind::Activity);
    assert_eq!((activity.cols, activity.rows), (Some(80), Some(24)));
    assert!(activity.has_running_subprocess);

    for (event, kind) in [
        (TerminalEvent::Closed, BridgeTerminalKind::Closed),
        (TerminalEvent::Cleared, BridgeTerminalKind::Cleared),
    ] {
        let bridged = BridgeTerminalEvent::from(event);
        assert_eq!(bridged.kind, kind);
        assert_eq!(
            (bridged.text, bridged.exit_code, bridged.cols),
            (String::new(), None, None)
        );
    }
}

#[test]
fn a_terminal_size_must_fit_the_cell_counts_the_terminal_takes() {
    assert_eq!(grid(80, 24), Ok((80, 24)));
    assert_eq!(
        grid(-1, 24),
        Err("The terminal size is out of range.".to_owned())
    );
    assert_eq!(
        grid(80, 70_000),
        Err("The terminal size is out of range.".to_owned())
    );
}
