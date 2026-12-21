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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTerminalEvent {
    pub kind: BridgeTerminalKind,
    pub text: String,
    pub status: String,
    pub history_sequence_state: Option<i64>,
    pub cols: Option<i64>,
    pub rows: Option<i64>,
    pub exit_code: Option<i64>,
    pub has_running_subprocess: bool,
}

pub(crate) fn grid(cols: i64, rows: i64) -> Result<(u16, u16), String> {
    let cell = |cells: i64| {
        u16::try_from(cells).map_err(|_| "The terminal size is out of range.".to_owned())
    };
    Ok((cell(cols)?, cell(rows)?))
}
