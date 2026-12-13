use serde_json::{Value, json};
use tokio::sync::watch;

use super::Thread;
use crate::t3::{Socket, Watch};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum ServerBrowserTabState {
    Idle,
    Loading,
    Ready,
    Failed { code: i64, description: String },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct ServerBrowserTab {
    pub tab: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub state: ServerBrowserTabState,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub agent: bool,
    pub reveal: Option<String>,
    pub reveal_force: bool,
    pub hidden: bool,
    pub viewport: Option<BrowserViewport>,
    pub color_scheme: Option<String>,
    pub zoom_factor: Option<f64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "_tag", rename_all = "camelCase")]
pub enum BrowserViewport {
    Fill,
    Freeform {
        width: u16,
        height: u16,
    },
    Preset {
        width: u16,
        height: u16,
        #[serde(rename = "presetId")]
        preset: String,
    },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAdjust {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_factor: Option<f64>,
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    pub hard_reload: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clear: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BrowserViewItem {
    Frame(String),
    Message(Value),
    Closed { code: u16, reason: String },
}

impl BrowserViewItem {
    pub fn frame_bytes(data: &str) -> Result<Vec<u8>, String> {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|_| "The server browser sent a frame that is not base64.".to_owned())
    }
}

const RELIST_RETRY: std::time::Duration = std::time::Duration::from_secs(1);

fn browser_tab(snapshot: &Value) -> Option<ServerBrowserTab> {
    if snapshot["runtime"].as_str() != Some("server") {
        return None;
    }
    let status = &snapshot["navStatus"];
    let state = match status["_tag"].as_str()? {
        "Idle" => ServerBrowserTabState::Idle,
        "Loading" => ServerBrowserTabState::Loading,
        "Success" => ServerBrowserTabState::Ready,
        "LoadFailed" => ServerBrowserTabState::Failed {
            code: status["code"].as_i64().unwrap_or_default(),
            description: status["description"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        },
        _ => return None,
    };
    let text = |value: &Value| {
        value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    Some(ServerBrowserTab {
        tab: snapshot["tabId"].as_str()?.to_owned(),
        url: text(&status["url"]),
        title: text(&status["title"]),
        state,
        can_go_back: snapshot["canGoBack"].as_bool().unwrap_or_default(),
        can_go_forward: snapshot["canGoForward"].as_bool().unwrap_or_default(),
        agent: snapshot["automationOwner"].is_string(),
        reveal: text(&snapshot["revealRequest"]["id"])
            .filter(|_| snapshot["reveal"].as_bool() == Some(true)),
        reveal_force: snapshot["revealRequest"]["force"].as_bool() == Some(true),
        hidden: snapshot["reveal"].as_bool() == Some(false),
        viewport: serde_json::from_value(snapshot["viewport"].clone()).ok(),
        color_scheme: text(&snapshot["colorScheme"]),
        zoom_factor: snapshot["zoomFactor"].as_f64(),
    })
}

fn browser_tabs(list: &Value) -> Vec<ServerBrowserTab> {
    list["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(browser_tab)
        .collect()
}

impl Thread {
    pub(crate) async fn preview_tunnel(&self, port: u16) -> Result<Socket, String> {
        self.client.preview_tunnel(port).await
    }

    pub async fn browser_tabs(&self) -> Result<Watch<Vec<ServerBrowserTab>>, String> {
        let mut events = self
            .client
            .stream("subscribePreviewEvents", json!({}))
            .await?;
        let first = self.browser_list().await?;
        let (sender, latest) = watch::channel(first);
        let thread = self.clone();
        let task = tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                if event["threadId"].as_str() != Some(thread.id.as_str()) {
                    continue;
                }
                loop {
                    while events.try_recv().is_some() {}
                    match thread.browser_list().await {
                        Ok(tabs) => match sender.send(tabs) {
                            Ok(()) => break,
                            Err(_) => return,
                        },
                        Err(_) if sender.is_closed() => return,
                        Err(_) => tokio::time::sleep(RELIST_RETRY).await,
                    }
                }
            }
        });
        Ok(Watch::of(latest, task))
    }

    async fn browser_list(&self) -> Result<Vec<ServerBrowserTab>, String> {
        let list = self
            .client
            .call("preview.list", json!({"threadId": self.id}))
            .await?;
        Ok(browser_tabs(&list))
    }

    pub async fn browser_open(
        &self,
        url: Option<&str>,
        viewport: Option<&BrowserViewport>,
    ) -> Result<ServerBrowserTab, String> {
        let mut input = json!({"threadId": self.id, "runtime": "server"});
        if let Some(url) = url {
            input["url"] = json!(url);
        }
        if let Some(viewport) = viewport {
            input["viewport"] = json!(viewport);
        }
        let snapshot = self.client.call("preview.open", input).await?;
        browser_tab(&snapshot).ok_or_else(|| "T3 opened no server browser tab.".to_owned())
    }

    pub async fn browser_adjust(&self, tab: &str, adjust: &BrowserAdjust) -> Result<(), String> {
        let mut input = json!(adjust);
        input["threadId"] = json!(self.id);
        input["tabId"] = json!(tab);
        self.client.call("preview.adjust", input).await.map(|_| ())
    }

    pub async fn browser_resize(
        &self,
        tab: &str,
        viewport: &BrowserViewport,
    ) -> Result<(), String> {
        self.client
            .call(
                "preview.resize",
                json!({"threadId": self.id, "tabId": tab, "viewport": viewport}),
            )
            .await
            .map(|_| ())
    }

    pub async fn browser_close(&self, tab: &str) -> Result<(), String> {
        self.client
            .call("preview.close", json!({"threadId": self.id, "tabId": tab}))
            .await
            .map(|_| ())
    }

    pub(crate) async fn browser_view(
        &self,
        tab: &str,
        width: u16,
        height: u16,
    ) -> Result<Socket, String> {
        self.client.browser_view(&self.id, tab, width, height).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_server_tabs_are_browser_tabs_with_t3s_page_state_and_agent() {
        let list = json!({"sessions": [
            {"tabId": "t1", "runtime": "server", "canGoBack": true,
             "navStatus": {"_tag": "Success", "url": "https://a.dev/", "title": "A"},
             "automationOwner": "agent-1", "reveal": true, "revealRequest": {"id": "r1", "force": true},
             "viewport": {"_tag": "preset", "width": 390, "height": 844, "presetId": "iphone-12-pro"},
             "colorScheme": "dark", "zoomFactor": 1.25},
            {"tabId": "t2", "runtime": "server",
             "navStatus": {"_tag": "LoadFailed", "url": "https://b.dev/", "title": "",
                           "code": -105, "description": "Name not resolved"},
             "reveal": false, "viewport": {"_tag": "fill"}},
            {"tabId": "t3", "runtime": "desktop", "navStatus": {"_tag": "Idle"}},
            {"tabId": "t4", "navStatus": {"_tag": "Idle"}},
        ]});
        assert_eq!(
            browser_tabs(&list),
            vec![
                ServerBrowserTab {
                    tab: "t1".to_owned(),
                    url: Some("https://a.dev/".to_owned()),
                    title: Some("A".to_owned()),
                    state: ServerBrowserTabState::Ready,
                    can_go_back: true,
                    can_go_forward: false,
                    agent: true,
                    reveal: Some("r1".to_owned()),
                    reveal_force: true,
                    hidden: false,
                    viewport: Some(BrowserViewport::Preset {
                        width: 390,
                        height: 844,
                        preset: "iphone-12-pro".to_owned(),
                    }),
                    color_scheme: Some("dark".to_owned()),
                    zoom_factor: Some(1.25),
                },
                ServerBrowserTab {
                    tab: "t2".to_owned(),
                    url: Some("https://b.dev/".to_owned()),
                    title: None,
                    state: ServerBrowserTabState::Failed {
                        code: -105,
                        description: "Name not resolved".to_owned(),
                    },
                    can_go_back: false,
                    can_go_forward: false,
                    agent: false,
                    reveal: None,
                    reveal_force: false,
                    hidden: true,
                    viewport: Some(BrowserViewport::Fill),
                    color_scheme: None,
                    zoom_factor: None,
                },
            ]
        );
    }

    #[test]
    fn an_adjustment_sends_only_what_the_person_changed_in_t3s_names() {
        let adjust = BrowserAdjust {
            zoom_factor: Some(1.5),
            hard_reload: true,
            ..BrowserAdjust::default()
        };
        assert_eq!(
            json!(adjust),
            json!({"zoomFactor": 1.5, "hardReload": true})
        );
        assert_eq!(
            json!(BrowserViewport::Freeform {
                width: 800,
                height: 600
            }),
            json!({"_tag": "freeform", "width": 800, "height": 600})
        );
    }
}
