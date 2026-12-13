use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use crate::BrowserViewItem;
use crate::t3::Socket;
use crate::util::lock;

const MAX_VIEWERS: usize = 16;
pub(super) const QUEUED: usize = 16;
pub(crate) const INPUT_MAX: usize = 64 * 1024;
const MESSAGE_MAX: usize = 64 * 1024;
const ACK: &str = r#"{"type":"ack"}"#;

const FROM_T3: &[&str] = &[
    "viewport",
    "control",
    "pointer",
    "probe",
    "clipboard",
    "download",
    "fileChooser",
    "fileChooserClosed",
    "selectMenu",
    "selectMenuClosed",
    "popup",
    "hostSetup",
];

const TO_T3: &[&str] = &[
    "mouse",
    "wheel",
    "key",
    "text",
    "probe",
    "navigate",
    "history",
    "reload",
    "stopLoading",
    "viewport",
    "resize",
    "selectMenu",
    "dialog",
    "takeControl",
    "releaseControl",
];

type Key = (String, String, String);

#[derive(Default)]
struct State {
    viewers: HashMap<Key, Viewer>,
    serial: u64,
}

struct Viewer {
    serial: u64,
    input: mpsc::Sender<String>,
    _closed: watch::Sender<()>,
}

#[derive(Default)]
pub(super) struct Viewers(Arc<Mutex<State>>);

impl Viewers {
    pub(super) fn admit(&self, root: &str, id: &str, connection: &str) -> Result<Admitted, String> {
        let key = (root.to_owned(), id.to_owned(), connection.to_owned());
        let mut state = lock(&self.0);
        if state.viewers.len() >= MAX_VIEWERS {
            return Err(format!(
                "At most {MAX_VIEWERS} server browser tabs are shown at once."
            ));
        }
        if state.viewers.contains_key(&key) {
            return Err("That server browser view is open already.".to_owned());
        }
        let (input, messages) = mpsc::channel(QUEUED);
        let (closed, watching) = watch::channel(());
        state.serial += 1;
        let serial = state.serial;
        state.viewers.insert(
            key.clone(),
            Viewer {
                serial,
                input,
                _closed: closed,
            },
        );
        Ok(Admitted {
            viewers: Arc::clone(&self.0),
            key,
            serial,
            messages,
            closed: watching,
        })
    }

    pub(super) fn input(&self, root: &str, id: &str, connection: &str) -> Result<Input, String> {
        let key = (root.to_owned(), id.to_owned(), connection.to_owned());
        lock(&self.0)
            .viewers
            .get(&key)
            .map(|viewer| Input(viewer.input.clone()))
            .ok_or_else(|| "This server browser view is closed.".to_owned())
    }
}

pub(super) struct Input(mpsc::Sender<String>);

impl Input {
    pub(super) async fn send(&self, message: &Value) -> Result<(), String> {
        let kind = message["type"].as_str().unwrap_or_default();
        if !TO_T3.contains(&kind) {
            return Err(format!("{kind:?} is no server browser input."));
        }
        let text = message.to_string();
        if text.len() > INPUT_MAX {
            return Err("A server browser input is larger than the limit.".to_owned());
        }
        self.0
            .send(text)
            .await
            .map_err(|_| "This server browser view is closed.".to_owned())
    }
}

pub(super) struct Admitted {
    viewers: Arc<Mutex<State>>,
    key: Key,
    serial: u64,
    messages: mpsc::Receiver<String>,
    closed: watch::Receiver<()>,
}

impl Drop for Admitted {
    fn drop(&mut self) {
        let mut state = lock(&self.viewers);
        if state
            .viewers
            .get(&self.key)
            .is_some_and(|viewer| viewer.serial == self.serial)
        {
            state.viewers.remove(&self.key);
        }
    }
}

pub(super) struct Relay(JoinHandle<()>);

impl Relay {
    pub(super) fn start(
        socket: Socket,
        admitted: Admitted,
        items: mpsc::Sender<Result<Value, String>>,
    ) -> Self {
        Self(tokio::spawn(pump(socket, admitted, items)))
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn pump(
    mut socket: Socket,
    mut admitted: Admitted,
    items: mpsc::Sender<Result<Value, String>>,
) {
    tokio::select! {
        _ = admitted.closed.changed() => {}
        () = forward(&mut socket, &mut admitted.messages, &items) => {}
    }
    let _ = socket.close(None).await;
}

async fn forward(
    socket: &mut Socket,
    messages: &mut mpsc::Receiver<String>,
    items: &mpsc::Sender<Result<Value, String>>,
) {
    loop {
        tokio::select! {
            sent = messages.recv() => {
                let Some(sent) = sent else { return };
                if socket.send(Message::Text(sent.into())).await.is_err() {
                    return;
                }
            }
            frame = socket.next() => {
                let item = match frame {
                    Some(Ok(Message::Binary(data))) => {
                        if !data.is_empty() {
                            let frame = base64::engine::general_purpose::STANDARD.encode(&data);
                            if items.send(item(BrowserViewItem::Frame(frame))).await.is_err() {
                                return;
                            }
                        }
                        if socket.send(Message::Text(ACK.into())).await.is_err() {
                            return;
                        }
                        continue;
                    }
                    Some(Ok(Message::Text(text))) => match from_t3(&text) {
                        Some(message) => item(BrowserViewItem::Message(message)),
                        None => continue,
                    },
                    Some(Ok(Message::Close(frame))) => {
                        let (code, reason) = frame.map_or((1005, String::new()), |frame| {
                            (u16::from(frame.code), frame.reason.to_string())
                        });
                        let _ = items.send(item(BrowserViewItem::Closed { code, reason })).await;
                        return;
                    }
                    Some(Ok(_)) => continue,
                    Some(Err(_)) | None => {
                        let code = u16::from(CloseCode::Abnormal);
                        let closed = BrowserViewItem::Closed { code, reason: String::new() };
                        let _ = items.send(item(closed)).await;
                        return;
                    }
                };
                if items.send(item).await.is_err() {
                    return;
                }
            }
        }
    }
}

fn item(item: BrowserViewItem) -> Result<Value, String> {
    serde_json::to_value(item).map_err(|e| e.to_string())
}

fn from_t3(text: &str) -> Option<Value> {
    if text.len() > MESSAGE_MAX {
        return None;
    }
    let message: Value = serde_json::from_str(text).ok()?;
    FROM_T3
        .contains(&message["type"].as_str()?)
        .then_some(message)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;

    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn a_view_relays_frames_and_t3_messages_acks_each_frame_and_forwards_only_page_input() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let host = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            for message in [
                Message::Binary(vec![1, 2, 3].into()),
                Message::Binary(Vec::new().into()),
                Message::Text(r#"{"type":"pointer","x":4,"y":5,"phase":"move"}"#.into()),
                Message::Text(r#"{"type":"evaluate"}"#.into()),
                Message::Text("not json".into()),
            ] {
                socket.send(message).await.unwrap();
            }
            let mut heard = Vec::new();
            while heard.len() < 3 {
                if let Some(Ok(Message::Text(text))) = socket.next().await {
                    heard.push(text.to_string());
                }
            }
            socket
                .send(Message::Close(Some(CloseFrame {
                    code: CloseCode::from(4503),
                    reason: r#"{"need":"sandbox"}"#.into(),
                })))
                .await
                .unwrap();
            heard
        });
        let (socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
        let viewers = Viewers::default();
        let admitted = viewers.admit("/repo", "thread", "v1").unwrap();
        let (items, mut received) = mpsc::channel(QUEUED);
        let _relay = Relay::start(socket, admitted, items);
        let input = viewers.input("/repo", "thread", "v1").unwrap();

        let refused = input.send(&json!({"type": "evaluate"})).await.unwrap_err();
        assert!(refused.contains("no server browser input"), "{refused}");
        let large = json!({"type": "text", "text": "x".repeat(INPUT_MAX)});
        assert!(input.send(&large).await.is_err());
        input.send(&json!({"type": "takeControl"})).await.unwrap();

        let mut relayed = Vec::new();
        while let Ok(Some(item)) =
            tokio::time::timeout(Duration::from_secs(5), received.recv()).await
        {
            relayed.push(serde_json::from_value::<BrowserViewItem>(item.unwrap()).unwrap());
        }
        assert_eq!(
            relayed,
            vec![
                BrowserViewItem::Frame("AQID".to_owned()),
                BrowserViewItem::Message(json!({"type":"pointer","x":4,"y":5,"phase":"move"})),
                BrowserViewItem::Closed {
                    code: 4503,
                    reason: r#"{"need":"sandbox"}"#.to_owned(),
                },
            ]
        );
        assert_eq!(
            host.await.unwrap(),
            vec![
                ACK.to_owned(),
                ACK.to_owned(),
                r#"{"type":"takeControl"}"#.to_owned()
            ]
        );
    }

    #[test]
    fn a_connection_shows_one_view_and_frees_it_when_the_view_ends() {
        let viewers = Viewers::default();
        let admitted = viewers.admit("/repo", "thread", "v1").unwrap();
        assert!(viewers.admit("/repo", "thread", "v1").is_err());
        drop(admitted);
        assert!(viewers.input("/repo", "thread", "v1").is_err());
        assert!(viewers.admit("/repo", "thread", "v1").is_ok());
    }
}
