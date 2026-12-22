use meta_harness_core::{
    BrowserDownload, BrowserViewItem, BrowserViewport, ServerBrowserTab, ServerBrowserTabState,
    TerminalEvent, visible_name,
};

use super::{Mirror, from_mirror, mirrors};
use crate::api::browser::{
    BridgeBrowserDownload, BridgeBrowserViewItem, BridgeBrowserViewKind, BridgeBrowserViewport,
    BridgeBrowserViewportKind, BridgeServerBrowserTab, BridgeServerBrowserTabState,
};
use crate::api::terminal::{BridgeTerminalEvent, BridgeTerminalKind};

from_mirror! {
    TerminalEvent => BridgeTerminalEvent,
}

type Failure = (i64, String);

mirrors! {
    (tab: ServerBrowserTab) -> BridgeServerBrowserTab {
        tab, url, title,
        failure_code: failure(&tab.state).map(|failure| failure.0),
        failure: failure(&tab.state).map(|failure| failure.1),
        download: download(&tab.state), opener,
        state, can_go_back, can_go_forward, agent, reveal, reveal_force, hidden, viewport,
        color_scheme, zoom_factor,
    }
}

fn failure(state: &ServerBrowserTabState) -> Option<Failure> {
    match state {
        ServerBrowserTabState::Failed {
            code, description, ..
        } => Some((*code, description.clone())),
        _ => None,
    }
}

fn download(state: &ServerBrowserTabState) -> Option<BridgeBrowserDownload> {
    match state {
        ServerBrowserTabState::Failed {
            download: Some(BrowserDownload { id, name }),
            ..
        } => Some(BridgeBrowserDownload {
            id: id.clone(),
            name: visible_name(name),
        }),
        _ => None,
    }
}

impl Mirror<BridgeServerBrowserTabState> for ServerBrowserTabState {
    fn mirror(self) -> BridgeServerBrowserTabState {
        match self {
            Self::Idle => BridgeServerBrowserTabState::Idle,
            Self::Loading => BridgeServerBrowserTabState::Loading,
            Self::Ready => BridgeServerBrowserTabState::Ready,
            Self::Failed { .. } => BridgeServerBrowserTabState::Failed,
        }
    }
}

impl Mirror<BridgeBrowserViewport> for BrowserViewport {
    fn mirror(self) -> BridgeBrowserViewport {
        let (kind, width, height, preset) = match self {
            Self::Fill => (BridgeBrowserViewportKind::Fill, 0, 0, None),
            Self::Freeform { width, height } => {
                (BridgeBrowserViewportKind::Freeform, width, height, None)
            }
            Self::Preset {
                width,
                height,
                preset,
            } => (
                BridgeBrowserViewportKind::Preset,
                width,
                height,
                Some(preset),
            ),
        };
        BridgeBrowserViewport {
            kind,
            width: width.mirror(),
            height: height.mirror(),
            preset,
        }
    }
}

impl BridgeBrowserViewport {
    pub(crate) fn to_core(&self) -> Result<BrowserViewport, String> {
        let side = |value: i64| {
            u16::try_from(value).map_err(|_| "A browser viewport size is out of range.".to_owned())
        };
        Ok(match self.kind {
            BridgeBrowserViewportKind::Fill => BrowserViewport::Fill,
            BridgeBrowserViewportKind::Freeform => BrowserViewport::Freeform {
                width: side(self.width)?,
                height: side(self.height)?,
            },
            BridgeBrowserViewportKind::Preset => BrowserViewport::Preset {
                width: side(self.width)?,
                height: side(self.height)?,
                preset: self
                    .preset
                    .clone()
                    .ok_or("A preset viewport names no preset.")?,
            },
        })
    }
}

pub(crate) fn view_item(item: BrowserViewItem) -> Result<BridgeBrowserViewItem, String> {
    let empty = |kind| BridgeBrowserViewItem {
        kind,
        frame: Vec::new(),
        message: String::new(),
        code: 0,
    };
    Ok(match item {
        BrowserViewItem::Frame(data) => BridgeBrowserViewItem {
            frame: BrowserViewItem::frame_bytes(&data)?,
            ..empty(BridgeBrowserViewKind::Frame)
        },
        BrowserViewItem::Message(mut message) => {
            if let Some(serde_json::Value::String(name)) = message.get_mut("fileName") {
                *name = visible_name(name);
            }
            BridgeBrowserViewItem {
                message: message.to_string(),
                ..empty(BridgeBrowserViewKind::Message)
            }
        }
        BrowserViewItem::Closed { code, reason } => BridgeBrowserViewItem {
            message: reason,
            code: i64::from(code),
            ..empty(BridgeBrowserViewKind::Closed)
        },
    })
}

impl Mirror<BridgeTerminalEvent> for TerminalEvent {
    fn mirror(self) -> BridgeTerminalEvent {
        match self {
            Self::Snapshot {
                status,
                history,
                history_sequence_state,
                cols,
                rows,
            } => BridgeTerminalEvent {
                status,
                text: history,
                history_sequence_state: history_sequence_state.mirror(),
                cols: cols.mirror(),
                rows: rows.mirror(),
                ..BridgeTerminalEvent::of(BridgeTerminalKind::Snapshot)
            },
            Self::Output { data } => BridgeTerminalEvent {
                text: data,
                ..BridgeTerminalEvent::of(BridgeTerminalKind::Output)
            },
            Self::Exited { exit_code } => BridgeTerminalEvent {
                exit_code,
                ..BridgeTerminalEvent::of(BridgeTerminalKind::Exited)
            },
            Self::Closed => BridgeTerminalEvent::of(BridgeTerminalKind::Closed),
            Self::Error { message } => BridgeTerminalEvent {
                text: message,
                ..BridgeTerminalEvent::of(BridgeTerminalKind::Error)
            },
            Self::Cleared => BridgeTerminalEvent::of(BridgeTerminalKind::Cleared),
            Self::Activity {
                cols,
                rows,
                has_running_subprocess,
            } => BridgeTerminalEvent {
                cols: cols.mirror(),
                rows: rows.mirror(),
                has_running_subprocess,
                ..BridgeTerminalEvent::of(BridgeTerminalKind::Activity)
            },
        }
    }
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
