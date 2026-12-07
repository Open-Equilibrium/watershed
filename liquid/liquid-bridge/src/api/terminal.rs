use meta_harness_core::TerminalEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTerminalKind {
    Snapshot,
    Output,
    Exited,
    Closed,
    Error,
    Cleared,
    Activity,
}

/// One event of a thread terminal's output, as Liquid's terminal view draws it (ADR-0350).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTerminalEvent {
    pub kind: BridgeTerminalKind,
    /// The retained history of a snapshot, the data of output or the message of an error.
    pub text: String,
    /// The shell's status in a snapshot.
    pub status: String,
    pub history_sequence_state: Option<i64>,
    pub cols: Option<i64>,
    pub rows: Option<i64>,
    pub exit_code: Option<i64>,
    pub has_running_subprocess: bool,
}

impl BridgeTerminalEvent {
    fn of(kind: BridgeTerminalKind) -> Self {
        Self {
            kind,
            text: String::new(),
            status: String::new(),
            history_sequence_state: None,
            cols: None,
            rows: None,
            exit_code: None,
            has_running_subprocess: false,
        }
    }
}

impl From<TerminalEvent> for BridgeTerminalEvent {
    fn from(event: TerminalEvent) -> Self {
        match event {
            TerminalEvent::Snapshot {
                status,
                history,
                history_sequence_state,
                cols,
                rows,
            } => Self {
                status,
                text: history,
                history_sequence_state: history_sequence_state.map(i64::from),
                cols: cols.map(i64::from),
                rows: rows.map(i64::from),
                ..Self::of(BridgeTerminalKind::Snapshot)
            },
            TerminalEvent::Output { data } => Self {
                text: data,
                ..Self::of(BridgeTerminalKind::Output)
            },
            TerminalEvent::Exited { exit_code } => Self {
                exit_code,
                ..Self::of(BridgeTerminalKind::Exited)
            },
            TerminalEvent::Closed => Self::of(BridgeTerminalKind::Closed),
            TerminalEvent::Error { message } => Self {
                text: message,
                ..Self::of(BridgeTerminalKind::Error)
            },
            TerminalEvent::Cleared => Self::of(BridgeTerminalKind::Cleared),
            TerminalEvent::Activity {
                cols,
                rows,
                has_running_subprocess,
            } => Self {
                cols: cols.map(i64::from),
                rows: rows.map(i64::from),
                has_running_subprocess,
                ..Self::of(BridgeTerminalKind::Activity)
            },
        }
    }
}

/// A terminal's size in cells, checked to fit the cells T3 Code takes.
pub(crate) fn grid(cols: i64, rows: i64) -> Result<(u16, u16), String> {
    let cell = |cells: i64| {
        u16::try_from(cells).map_err(|_| "The terminal size is out of range.".to_owned())
    };
    Ok((cell(cols)?, cell(rows)?))
}
