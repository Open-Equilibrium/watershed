use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use meta_harness_core::{
    BrowserAdjust, BrowserViewItem, BrowserViewport, ServerBrowserTab, ServerBrowserTabState, Watch,
};

use super::session::{AgentSession, RUNTIME, run};
use crate::frb_generated::StreamSink;
use crate::stream::{self, Generation, attach, attach_results, until_ended};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeServerBrowserTabState {
    Idle,
    Loading,
    Ready,
    Failed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeServerBrowserTab {
    pub tab: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub state: BridgeServerBrowserTabState,
    pub failure_code: Option<i64>,
    pub failure: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub agent: bool,
    pub reveal: Option<String>,
    pub reveal_force: bool,
    pub hidden: bool,
    pub viewport: Option<BridgeBrowserViewport>,
    pub color_scheme: Option<String>,
    pub zoom_factor: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeBrowserViewportKind {
    Fill,
    Freeform,
    Preset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBrowserViewport {
    pub kind: BridgeBrowserViewportKind,
    pub width: i64,
    pub height: i64,
    pub preset: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeBrowserViewKind {
    Frame,
    Message,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBrowserViewItem {
    pub kind: BridgeBrowserViewKind,
    pub frame: Vec<u8>,
    pub message: String,
    pub code: i64,
}

#[flutter_rust_bridge::frb(ignore)]
#[derive(Default)]
pub(crate) struct BrowserState {
    tabs: Mutex<Option<Watch<Vec<ServerBrowserTab>>>>,
    tabs_generation: Generation,
    views: Mutex<HashMap<String, Generation>>,
}

impl From<ServerBrowserTab> for BridgeServerBrowserTab {
    fn from(tab: ServerBrowserTab) -> Self {
        let (state, failure_code, failure) = match tab.state {
            ServerBrowserTabState::Idle => (BridgeServerBrowserTabState::Idle, None, None),
            ServerBrowserTabState::Loading => (BridgeServerBrowserTabState::Loading, None, None),
            ServerBrowserTabState::Ready => (BridgeServerBrowserTabState::Ready, None, None),
            ServerBrowserTabState::Failed { code, description } => (
                BridgeServerBrowserTabState::Failed,
                Some(code),
                Some(description),
            ),
        };
        Self {
            tab: tab.tab,
            url: tab.url,
            title: tab.title,
            state,
            failure_code,
            failure,
            can_go_back: tab.can_go_back,
            can_go_forward: tab.can_go_forward,
            agent: tab.agent,
            reveal: tab.reveal,
            reveal_force: tab.reveal_force,
            hidden: tab.hidden,
            viewport: tab.viewport.map(BridgeBrowserViewport::from),
            color_scheme: tab.color_scheme,
            zoom_factor: tab.zoom_factor,
        }
    }
}

impl From<BrowserViewport> for BridgeBrowserViewport {
    fn from(viewport: BrowserViewport) -> Self {
        let (kind, width, height, preset) = match viewport {
            BrowserViewport::Fill => (BridgeBrowserViewportKind::Fill, 0, 0, None),
            BrowserViewport::Freeform { width, height } => {
                (BridgeBrowserViewportKind::Freeform, width, height, None)
            }
            BrowserViewport::Preset {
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
        Self {
            kind,
            width: i64::from(width),
            height: i64::from(height),
            preset,
        }
    }
}

pub(crate) fn core_viewport(viewport: BridgeBrowserViewport) -> Result<BrowserViewport, String> {
    let side = |value: i64| {
        u16::try_from(value).map_err(|_| "A browser viewport size is out of range.".to_owned())
    };
    Ok(match viewport.kind {
        BridgeBrowserViewportKind::Fill => BrowserViewport::Fill,
        BridgeBrowserViewportKind::Freeform => BrowserViewport::Freeform {
            width: side(viewport.width)?,
            height: side(viewport.height)?,
        },
        BridgeBrowserViewportKind::Preset => BrowserViewport::Preset {
            width: side(viewport.width)?,
            height: side(viewport.height)?,
            preset: viewport
                .preset
                .ok_or_else(|| "A preset viewport names no preset.".to_owned())?,
        },
    })
}

fn tabs(list: Vec<ServerBrowserTab>) -> Vec<BridgeServerBrowserTab> {
    list.into_iter().map(BridgeServerBrowserTab::from).collect()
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
        BrowserViewItem::Message(message) => BridgeBrowserViewItem {
            message: message.to_string(),
            ..empty(BridgeBrowserViewKind::Message)
        },
        BrowserViewItem::Closed { code, reason } => BridgeBrowserViewItem {
            message: reason,
            code: i64::from(code),
            ..empty(BridgeBrowserViewKind::Closed)
        },
    })
}

fn dimension(value: i64) -> Result<u16, String> {
    u16::try_from(value.clamp(1, 7680)).map_err(|_| "A view size is out of range.".to_owned())
}

impl AgentSession {
    pub fn browser_tabs_subscribe(&self) -> Result<Vec<BridgeServerBrowserTab>, String> {
        let watch = run(self.thread.browser_tabs())?;
        let current = tabs(watch.current());
        *self
            .browser
            .tabs
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(watch);
        Ok(current)
    }

    pub fn browser_tabs_events(
        &self,
        sink: StreamSink<Vec<BridgeServerBrowserTab>>,
    ) -> Result<(), String> {
        attach(sink, |mut deliver| {
            let watch = self
                .browser
                .tabs
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
                .ok_or_else(|| "Subscribe to the browser tabs before streaming them.".to_owned())?;
            let thread = self.thread.clone();
            let mut ended = self.browser.tabs_generation.replace();
            RUNTIME.spawn(async move {
                stream::follow_watch(
                    watch,
                    &mut ended,
                    || thread.browser_tabs(),
                    |list| deliver(tabs(list)),
                )
                .await;
            });
            Ok(())
        })
    }

    pub fn browser_tabs_stop(&self) {
        self.browser.tabs_generation.stop();
        self.browser
            .tabs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    pub fn browser_open(
        &self,
        url: Option<String>,
        viewport: Option<BridgeBrowserViewport>,
    ) -> Result<BridgeServerBrowserTab, String> {
        let viewport = viewport.map(core_viewport).transpose()?;
        run(self.thread.browser_open(url.as_deref(), viewport.as_ref()))
            .map(BridgeServerBrowserTab::from)
    }

    pub fn browser_adjust(
        &self,
        tab: String,
        color_scheme: Option<String>,
        zoom_factor: Option<f64>,
        hard_reload: bool,
        clear: Option<String>,
    ) -> Result<(), String> {
        let adjust = BrowserAdjust {
            color_scheme,
            zoom_factor,
            hard_reload,
            clear,
        };
        run(self.thread.browser_adjust(&tab, &adjust))
    }

    pub fn browser_resize(
        &self,
        tab: String,
        viewport: BridgeBrowserViewport,
    ) -> Result<(), String> {
        let viewport = core_viewport(viewport)?;
        run(self.thread.browser_resize(&tab, &viewport))
    }

    pub fn browser_close(&self, tab: String) -> Result<(), String> {
        run(self.thread.browser_close(&tab))
    }

    pub fn browser_input(&self, connection: String, message: String) -> Result<(), String> {
        let message = serde_json::from_str(&message)
            .map_err(|_| "A server browser input is not JSON.".to_owned())?;
        run(self.thread.browser_input(&connection, message))
    }

    pub fn browser_view(
        &self,
        connection: String,
        tab: String,
        width: i64,
        height: i64,
        sink: StreamSink<BridgeBrowserViewItem>,
    ) -> Result<(), String> {
        let (width, height) = (dimension(width)?, dimension(height)?);
        let mut ended = self
            .browser
            .views
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(connection.clone())
            .or_default()
            .replace();
        let thread = self.thread.clone();
        attach_results(sink, move |mut deliver| {
            RUNTIME.spawn(async move {
                let mut items = match thread.browser_view(&connection, &tab, width, height).await {
                    Ok(items) => items,
                    Err(error) => {
                        deliver(Err(error));
                        return;
                    }
                };
                while let Some(Some(item)) = until_ended(&mut ended, items.recv()).await {
                    if !deliver(view_item(item)) {
                        return;
                    }
                }
            });
            Ok(())
        })
    }

    pub fn browser_view_stop(&self, connection: String) {
        if let Some(generation) = self
            .browser
            .views
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&connection)
        {
            generation.stop();
        }
    }
}
