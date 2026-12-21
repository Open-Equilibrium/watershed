use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

use super::Credited;
use crate::api::PREVIEW_CHUNK as CHUNK;
use crate::t3::Socket;
use crate::util::lock;

const MAX_TUNNELS: usize = 32;
const QUEUED: usize = 64;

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

pub(super) async fn pump(mut socket: Socket, mut admitted: Admitted, items: Credited) {
    tokio::select! {
        _ = admitted.closed.changed() => {}
        () = forward(&mut socket, &mut admitted.bytes, &items) => {}
    }
}

async fn forward(socket: &mut Socket, bytes: &mut mpsc::Receiver<Vec<u8>>, items: &Credited) {
    loop {
        tokio::select! {
            sent = bytes.recv() => {
                let Some(sent) = sent else { return };
                if socket.send(Message::Binary(sent.into())).await.is_err() {
                    return;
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
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::Semaphore;

    use super::*;
    use crate::api::PREVIEW_QUEUE;

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stopped_reader_holds_sixteen_chunks_until_it_credits_one_and_closing_ends_the_relay()
    {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let host = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            while socket
                .send(Message::Binary(vec![0; CHUNK].into()))
                .await
                .is_ok()
            {}
        });
        let (socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
        let previews = Previews::default();
        previews.open("/repo", "thread", 3000).unwrap();
        let admitted = previews.admit("/repo", "thread", "c1", 3000).unwrap();
        let credit = Arc::new(Semaphore::new(PREVIEW_QUEUE));
        let (items, mut unread) = Credited::new(credit.clone());
        let _relay = crate::service::Relay::start(pump(socket, admitted, items));
        let quiet = Duration::from_millis(300);
        let mut chunks = async || {
            let mut sent = 0;
            while sent <= PREVIEW_QUEUE
                && let Ok(Some(_)) = tokio::time::timeout(quiet, unread.recv()).await
            {
                sent += 1;
            }
            sent
        };
        assert_eq!(chunks().await, 16);
        credit.add_permits(1);
        assert_eq!(chunks().await, 1);

        previews.close("/repo", "thread");

        tokio::time::timeout(Duration::from_secs(5), host)
            .await
            .expect("the relay lets go of its tunnel")
            .unwrap();
    }
}
