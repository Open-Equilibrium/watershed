use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::Credited;
use crate::BrowserViewItem;
use crate::t3::Socket;
use crate::util::lock;

const MAX_VIEWERS: usize = 16;
const QUEUED: usize = 16;
const INPUT_MAX: usize = 64 * 1024;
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
    "unavailable",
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
pub(super) struct Viewers(Arc<Mutex<HashMap<Key, mpsc::Sender<String>>>>);

impl Viewers {
    pub(super) fn admit(&self, root: &str, id: &str, connection: &str) -> Result<Admitted, String> {
        let key = (root.to_owned(), id.to_owned(), connection.to_owned());
        let mut viewers = lock(&self.0);
        if viewers.len() >= MAX_VIEWERS {
            return Err(format!(
                "At most {MAX_VIEWERS} server browser tabs are shown at once."
            ));
        }
        if viewers.contains_key(&key) {
            return Err("That server browser view is open already.".to_owned());
        }
        let (input, messages) = mpsc::channel(QUEUED);
        viewers.insert(key.clone(), input);
        Ok(Admitted {
            viewers: Arc::clone(&self.0),
            key,
            messages,
        })
    }

    pub(super) fn input(&self, root: &str, id: &str, connection: &str) -> Result<Input, String> {
        let key = (root.to_owned(), id.to_owned(), connection.to_owned());
        lock(&self.0)
            .get(&key)
            .map(|input| Input(input.clone()))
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
    viewers: Arc<Mutex<HashMap<Key, mpsc::Sender<String>>>>,
    key: Key,
    messages: mpsc::Receiver<String>,
}

impl Drop for Admitted {
    fn drop(&mut self) {
        lock(&self.viewers).remove(&self.key);
    }
}

pub(super) async fn pump(socket: Socket, mut admitted: Admitted, items: Credited) {
    let (mut sink, mut stream) = socket.split();
    let (acks, mut acked) = mpsc::channel(1);
    let write = async {
        loop {
            let text = tokio::select! {
                sent = admitted.messages.recv() => sent,
                ack = acked.recv() => ack.map(|()| ACK.to_owned()),
            };
            let Some(text) = text else { return };
            if sink.send(Message::Text(text.into())).await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = write => {}
        () = read(&mut stream, &items, &acks) => {}
    }
    let _ = sink.close().await;
}

async fn read(
    stream: &mut futures_util::stream::SplitStream<Socket>,
    items: &Credited,
    acks: &mpsc::Sender<()>,
) {
    loop {
        let item = match stream.next().await {
            Some(Ok(Message::Binary(data))) => {
                if !data.is_empty() {
                    let frame = base64::engine::general_purpose::STANDARD.encode(&data);
                    if items
                        .send(item(BrowserViewItem::Frame(frame)))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                if acks.send(()).await.is_err() {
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
                let _ = items
                    .send(item(BrowserViewItem::Closed { code, reason }))
                    .await;
                return;
            }
            Some(Ok(_)) => continue,
            Some(Err(_)) | None => {
                let code = u16::from(CloseCode::Abnormal);
                let closed = BrowserViewItem::Closed {
                    code,
                    reason: String::new(),
                };
                let _ = items.send(item(closed)).await;
                return;
            }
        };
        if items.send(item).await.is_err() {
            return;
        }
    }
}

fn item(item: BrowserViewItem) -> Result<Value, String> {
    serde_json::to_value(item).map_err(|e| e.to_string())
}

fn from_t3(text: &str) -> Option<Value> {
    let message: Value = serde_json::from_str(text).ok()?;
    if text.len() > MESSAGE_MAX {
        return (message["type"] == "clipboard")
            .then(|| serde_json::json!({"type": "clipboardTooLarge"}));
    }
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
    use crate::api::STREAM_QUEUE;
    use crate::service::Credit;

    #[tokio::test(flavor = "multi_thread")]
    async fn a_view_relays_frames_and_t3_messages_acks_each_frame_and_forwards_only_page_input() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let large = json!({"type": "clipboard", "text": "x".repeat(MESSAGE_MAX)});
        let host = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            for message in [
                Message::Binary(vec![1, 2, 3].into()),
                Message::Binary(Vec::new().into()),
                Message::Text(r#"{"type":"pointer","x":4,"y":5,"phase":"move"}"#.into()),
                Message::Text(r#"{"type":"evaluate"}"#.into()),
                Message::Text("not json".into()),
                Message::Text(large.to_string().into()),
                Message::Text(r#"{"type":"unavailable","message":"Installing"}"#.into()),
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
        assert!(viewers.admit("/repo", "thread", "v1").is_err());
        let (items, mut received) = Credited::new(Credit::new());
        let _relay = crate::service::Relay::start(pump(socket, admitted, items));
        let input = viewers.input("/repo", "thread", "v1").unwrap();

        let refused = input.send(&json!({"type": "evaluate"})).await.unwrap_err();
        assert!(refused.contains("no server browser input"), "{refused}");
        let large = json!({"type": "text", "text": "x".repeat(INPUT_MAX)});
        assert!(input.send(&large).await.is_err());
        input.send(&json!({"type": "takeControl"})).await.unwrap();

        let mut relayed = Vec::new();
        while let Ok(Some(item)) =
            tokio::time::timeout(Duration::from_secs(5), received.next()).await
        {
            relayed.push(serde_json::from_value::<BrowserViewItem>(item.unwrap()).unwrap());
        }
        assert_eq!(
            relayed,
            vec![
                BrowserViewItem::Frame("AQID".to_owned()),
                BrowserViewItem::Message(json!({"type":"pointer","x":4,"y":5,"phase":"move"})),
                BrowserViewItem::Message(json!({"type":"clipboardTooLarge"})),
                BrowserViewItem::Message(json!({"type":"unavailable","message":"Installing"})),
                BrowserViewItem::Closed {
                    code: 4503,
                    reason: r#"{"need":"sandbox"}"#.to_owned(),
                },
            ]
        );
        let mut heard = host.await.unwrap();
        heard.sort();
        assert_eq!(
            heard,
            vec![
                ACK.to_owned(),
                ACK.to_owned(),
                r#"{"type":"takeControl"}"#.to_owned()
            ]
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn page_input_passes_waiting_frames_and_a_dropped_relay_frees_its_view() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let host = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            for _ in 0..STREAM_QUEUE + 8 {
                socket.send(Message::Binary(vec![1].into())).await.unwrap();
            }
            loop {
                if let Some(Ok(Message::Text(text))) = socket.next().await
                    && text.as_str() != ACK
                {
                    return (text.to_string(), socket);
                }
            }
        });
        let (socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
        let viewers = Viewers::default();
        let admitted = viewers.admit("/repo", "thread", "v1").unwrap();
        let credit = Credit::new();
        let (items, mut unread) = Credited::new(credit.clone());
        credit.give_back();
        let relay = crate::service::Relay::start(pump(socket, admitted, items));
        let input = viewers.input("/repo", "thread", "v1").unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        input.send(&json!({"type": "takeControl"})).await.unwrap();
        let (heard, _socket) = tokio::time::timeout(Duration::from_secs(5), host)
            .await
            .expect("input waited behind unread frames")
            .unwrap();
        assert_eq!(heard, r#"{"type":"takeControl"}"#);
        credit.give_back();
        assert_eq!(crate::tests::relayed(&mut unread).await, 16);
        credit.give_back();
        assert_eq!(crate::tests::relayed(&mut unread).await, 1);

        let others: Vec<_> = (1..MAX_VIEWERS)
            .map(|n| viewers.admit("/repo", "other", &n.to_string()).unwrap())
            .collect();
        assert!(viewers.admit("/repo", "thread", "v2").is_err());
        drop(relay);
        tokio::time::timeout(Duration::from_secs(5), async {
            while viewers.input("/repo", "thread", "v1").is_ok() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the dropped relay releases its view");
        let _again = viewers.admit("/repo", "thread", "v1").unwrap();
        drop(others);
    }
}
