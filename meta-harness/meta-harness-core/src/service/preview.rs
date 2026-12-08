use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use crate::api::PREVIEW_CHUNK as CHUNK;
use crate::t3::Socket;
use crate::util::lock;

const MAX_TUNNELS: usize = 32;
pub(super) const QUEUED: usize = 64;

type Key = (String, String);

#[derive(Default)]
struct State {
    previews: HashMap<Key, Preview>,
    serial: u64,
}

struct Preview {
    port: u16,
    tunnels: HashMap<String, Tunnel>,
}

struct Tunnel {
    serial: u64,
    input: mpsc::Sender<Vec<u8>>,
    _closed: watch::Sender<()>,
}

#[derive(Default)]
pub(super) struct Previews(Arc<Mutex<State>>);

impl Previews {
    pub(super) fn open(&self, root: &str, id: &str, port: u16) -> Result<(), String> {
        if port == 0 {
            return Err("Port 0 is no port to preview.".to_owned());
        }
        let key = (root.to_owned(), id.to_owned());
        lock(&self.0).previews.insert(
            key,
            Preview {
                port,
                tunnels: HashMap::new(),
            },
        );
        Ok(())
    }

    pub(super) fn close(&self, root: &str, id: &str) {
        let key = (root.to_owned(), id.to_owned());
        lock(&self.0).previews.remove(&key);
    }

    pub(super) fn input(
        &self,
        root: &str,
        id: &str,
        connection: &str,
    ) -> Result<mpsc::Sender<Vec<u8>>, String> {
        let key = (root.to_owned(), id.to_owned());
        lock(&self.0)
            .previews
            .get(&key)
            .and_then(|preview| preview.tunnels.get(connection))
            .map(|tunnel| tunnel.input.clone())
            .ok_or_else(|| "This preview connection is closed.".to_owned())
    }

    pub(super) fn admit(
        &self,
        root: &str,
        id: &str,
        connection: &str,
        port: u16,
    ) -> Result<Admitted, String> {
        let key = (root.to_owned(), id.to_owned());
        let mut state = lock(&self.0);
        let named = state
            .previews
            .get(&key)
            .ok_or_else(|| "Open a preview of a port first.".to_owned())?
            .port;
        if named != port {
            return Err(format!("This preview names port {named}, not port {port}."));
        }
        let open: usize = state.previews.values().map(|p| p.tunnels.len()).sum();
        if open >= MAX_TUNNELS {
            return Err(format!(
                "At most {MAX_TUNNELS} preview connections are open at once."
            ));
        }
        if state.previews[&key].tunnels.contains_key(connection) {
            return Err("That preview connection is open already.".to_owned());
        }
        let (input, bytes) = mpsc::channel(QUEUED);
        let (closed, watching) = watch::channel(());
        state.serial += 1;
        let serial = state.serial;
        if let Some(preview) = state.previews.get_mut(&key) {
            preview.tunnels.insert(
                connection.to_owned(),
                Tunnel {
                    serial,
                    input,
                    _closed: closed,
                },
            );
        }
        Ok(Admitted {
            previews: Arc::clone(&self.0),
            key,
            connection: connection.to_owned(),
            serial,
            bytes,
            closed: watching,
        })
    }
}

pub(super) struct Admitted {
    previews: Arc<Mutex<State>>,
    key: Key,
    connection: String,
    serial: u64,
    bytes: mpsc::Receiver<Vec<u8>>,
    closed: watch::Receiver<()>,
}

impl Drop for Admitted {
    fn drop(&mut self) {
        let mut state = lock(&self.previews);
        let Some(preview) = state.previews.get_mut(&self.key) else {
            return;
        };
        if preview
            .tunnels
            .get(&self.connection)
            .is_some_and(|tunnel| tunnel.serial == self.serial)
        {
            preview.tunnels.remove(&self.connection);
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
    loop {
        tokio::select! {
            _ = admitted.closed.changed() => break,
            sent = admitted.bytes.recv() => {
                let Some(sent) = sent else { break };
                if socket.send(Message::Binary(sent.into())).await.is_err() {
                    break;
                }
            }
            frame = socket.next() => match frame {
                Some(Ok(Message::Binary(data))) => {
                    for chunk in data.chunks(CHUNK) {
                        let text = base64::engine::general_purpose::STANDARD.encode(chunk);
                        if items.send(Ok(Value::String(text))).await.is_err() {
                            return;
                        }
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
        }
    }
}

pub(super) fn decode(data: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| "The preview's bytes are not base64.".to_owned())
}
