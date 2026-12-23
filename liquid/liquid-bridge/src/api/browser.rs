use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use meta_harness_core::{
    BrowserAdjust, BrowserFile, BrowserLook, MAX_BROWSER_FILE_BYTES, ServerBrowserTab, Watch,
    visible_name,
};

use super::files::{download_name, save_download};
use super::record::download_dir;
use super::session::{AgentSession, RUNTIME, run};
use crate::frb_generated::StreamSink;
use crate::mirror::Mirror;
use crate::mirror::browser::view_item;
use crate::state::locked;
use crate::stream::{self, Generation, attach, attach_results, next_item};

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
    pub download: Option<BridgeBrowserDownload>,
    pub opener: Option<String>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBrowserDownload {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBrowserUpload {
    pub path: String,
    pub mime_type: String,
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

fn dimension(value: i64) -> Result<u16, String> {
    u16::try_from(value.clamp(1, 7680)).map_err(|_| "A view size is out of range.".to_owned())
}

pub(crate) fn uploads(chosen: &[BridgeBrowserUpload]) -> Result<Vec<BrowserFile>, String> {
    let mut left = MAX_BROWSER_FILE_BYTES;
    chosen
        .iter()
        .map(|file| {
            let path = Path::new(&file.path);
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let unread = |error: std::io::Error| format!("Could not read {name}: {error}");
            if !std::fs::metadata(path).map_err(unread)?.is_file() {
                return Err(format!("{name} is not a file."));
            }
            let mut bytes = Vec::new();
            std::fs::File::open(path)
                .and_then(|open| open.take(left as u64 + 1).read_to_end(&mut bytes))
                .map_err(unread)?;
            left = left.checked_sub(bytes.len()).ok_or_else(|| {
                format!(
                    "The files are larger than {} MB together.",
                    MAX_BROWSER_FILE_BYTES / (1024 * 1024)
                )
            })?;
            Ok(BrowserFile {
                name,
                mime_type: file.mime_type.clone(),
                bytes,
            })
        })
        .collect()
}

#[flutter_rust_bridge::frb(sync)]
pub fn browser_download_name(name: String) -> String {
    download_name(&name)
}

pub fn browser_keep_download(file: String, name: String) -> Result<String, String> {
    keep_file(&downloads()?, &file, &name)
}

fn downloads() -> Result<PathBuf, String> {
    download_dir().ok_or_else(|| "No Downloads folder was found.".to_owned())
}

pub(crate) fn keep_file(downloads: &Path, file: &str, name: &str) -> Result<String, String> {
    let received = std::fs::File::open(file)
        .map_err(|error| format!("could not read the download: {error}"))?;
    let kept = keep(downloads, name, received)
        .map_err(|error| format!("{error}. The download is still at {file}"))?;
    let _ = std::fs::remove_file(file);
    Ok(kept)
}

fn keep(downloads: &Path, name: &str, contents: impl Read) -> Result<String, String> {
    save_download(downloads, name, contents).map(|saved| visible_name(&saved.to_string_lossy()))
}

impl AgentSession {
    pub fn browser_tabs_subscribe(&self) -> Result<Vec<BridgeServerBrowserTab>, String> {
        let watch = run(self.thread.browser_tabs())?;
        let current = watch.current().mirror();
        *locked(&self.browser.tabs) = Some(watch);
        Ok(current)
    }

    pub fn browser_tabs_events(
        &self,
        sink: StreamSink<Vec<BridgeServerBrowserTab>>,
    ) -> Result<(), String> {
        attach(sink, |mut deliver| {
            let watch = locked(&self.browser.tabs)
                .take()
                .ok_or_else(|| "Subscribe to the browser tabs before streaming them.".to_owned())?;
            let thread = self.thread.clone();
            let mut ended = self.browser.tabs_generation.replace();
            RUNTIME.spawn(async move {
                stream::follow_watch(
                    watch,
                    &mut ended,
                    || thread.browser_tabs(),
                    |list| deliver(list.mirror()),
                )
                .await;
            });
            Ok(())
        })
    }

    pub fn browser_tabs_stop(&self) {
        self.browser.tabs_generation.stop();
        locked(&self.browser.tabs).take();
    }

    pub fn browser_open(
        &self,
        url: Option<String>,
        viewport: Option<BridgeBrowserViewport>,
        color_scheme: Option<String>,
        zoom_factor: Option<f64>,
    ) -> Result<BridgeServerBrowserTab, String> {
        let viewport = viewport.map(|viewport| viewport.to_core()).transpose()?;
        let look = BrowserLook {
            color_scheme,
            zoom_factor,
        };
        run(self
            .thread
            .browser_open(url.as_deref(), viewport.as_ref(), &look))
        .map(Mirror::mirror)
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
        let viewport = viewport.to_core()?;
        run(self.thread.browser_resize(&tab, &viewport))
    }

    pub fn browser_close(&self, tab: String) -> Result<(), String> {
        run(self.thread.browser_close(&tab))
    }

    pub fn browser_download_save(
        &self,
        tab: String,
        id: String,
        name: String,
    ) -> Result<String, String> {
        self.browser_download_save_in(&downloads()?, &tab, &id, &name)
    }

    pub(crate) fn browser_download_save_in(
        &self,
        downloads: &Path,
        tab: &str,
        id: &str,
        name: &str,
    ) -> Result<String, String> {
        let file = run(self.thread.browser_download(tab, id))?;
        keep(downloads, name, file.bytes.as_slice())
    }

    pub fn browser_upload(
        &self,
        tab: String,
        chooser: String,
        files: Vec<BridgeBrowserUpload>,
    ) -> Result<(), String> {
        run(self.thread.browser_upload(&tab, &chooser, uploads(&files)?))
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
        let mut ended = locked(&self.browser.views)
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
                while let Some(item) = next_item(&mut ended, items.recv()).await {
                    if !deliver(item.and_then(view_item)) {
                        return;
                    }
                }
            });
            Ok(())
        })
    }

    pub fn browser_view_stop(&self, connection: String) {
        if let Some(generation) = locked(&self.browser.views).remove(&connection) {
            generation.stop();
        }
    }
}
