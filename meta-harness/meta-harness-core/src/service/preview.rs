use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
const DRAIN: Duration = Duration::from_secs(30);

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

pub(super) async fn pump(socket: Socket, mut admitted: Admitted, items: Credited) {
    let (mut sink, mut stream) = socket.split();
    let write = async {
        while let Some(sent) = admitted.bytes.recv().await {
            if sink.send(Message::Binary(sent.into())).await.is_err() {
                admitted.bytes.close();
                tokio::time::sleep(DRAIN).await;
                return;
            }
        }
    };
    tokio::select! {
        _ = admitted.closed.changed() => {}
        () = write => {}
        () = read(&mut stream, &items) => {}
    }
}

async fn read(stream: &mut futures_util::stream::SplitStream<Socket>, items: &Credited) {
    loop {
        match stream.next().await {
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
    use super::*;
    use crate::api::PREVIEW_QUEUE;
    use crate::service::{Credit, Relay};
    use crate::tests::relayed;

    async fn tunnel<F: Future<Output = ()> + Send + 'static>(
        t3: impl FnOnce(tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>) -> F + Send + 'static,
    ) -> (Socket, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let host = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            t3(tokio_tungstenite::accept_async(socket).await.unwrap()).await;
        });
        let (socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
        (socket, host)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stopped_reader_holds_sixteen_chunks_until_it_credits_one_and_closing_ends_the_relay()
    {
        let (socket, host) = tunnel(async |mut socket| {
            let chunk = || Message::Binary(vec![0; CHUNK].into());
            while socket.send(chunk()).await.is_ok() {}
        })
        .await;
        let previews = Previews::default();
        previews.open("/repo", "thread", 3000).unwrap();
        let admitted = previews.admit("/repo", "thread", "c1", 3000).unwrap();
        let credit = Credit::new();
        let (items, mut unread) = Credited::new(credit.clone());
        credit.give_back();
        let _relay = Relay::start(pump(socket, admitted, items));
        assert_eq!(relayed(&mut unread).await, 16);
        credit.give_back();
        assert_eq!(relayed(&mut unread).await, 1);
        for _ in 0..PREVIEW_QUEUE + 2 {
            credit.give_back();
        }
        assert_eq!(relayed(&mut unread).await, 16);

        previews.close("/repo", "thread");

        tokio::time::timeout(Duration::from_secs(5), host)
            .await
            .expect("the relay lets go of its tunnel")
            .unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_client_still_writes_while_the_rest_of_a_large_message_waits_for_its_credit() {
        let (socket, host) = tunnel(async |mut socket| {
            let large = vec![0; PREVIEW_QUEUE * CHUNK + 1];
            socket.send(Message::Binary(large.into())).await.unwrap();
            let heard = socket.next().await.unwrap().unwrap();
            assert_eq!(heard, Message::Binary(b"next".to_vec().into()));
        })
        .await;
        let previews = Previews::default();
        previews.open("/repo", "thread", 3000).unwrap();
        let admitted = previews.admit("/repo", "thread", "c1", 3000).unwrap();
        let input = previews.input("/repo", "thread", "c1").unwrap();
        let credit = Credit::new();
        let (items, mut unread) = Credited::new(credit.clone());
        let _relay = Relay::start(pump(socket, admitted, items));
        assert_eq!(relayed(&mut unread).await, 16);

        input.send(b"next".to_vec()).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), host)
            .await
            .expect("the write waited for a credit")
            .unwrap();
        write_until_refused(&input).await;

        credit.give_back();
        assert_eq!(unread.next().await, Some(Ok(Value::from("AA=="))));
        assert_eq!(unread.next().await, None);
    }

    #[tokio::test]
    async fn a_broken_tunnel_frees_its_place_even_if_the_rest_is_never_read() {
        let (socket, host) = tunnel(async |mut socket| {
            let large = vec![0; PREVIEW_QUEUE * CHUNK + 1];
            socket.send(Message::Binary(large.into())).await.unwrap();
        })
        .await;
        let previews = Previews::default();
        previews.open("/repo", "thread", 3000).unwrap();
        let admitted = previews.admit("/repo", "thread", "c1", 3000).unwrap();
        let input = previews.input("/repo", "thread", "c1").unwrap();
        let (items, mut unread) = Credited::new(Credit::new());
        let _relay = Relay::start(pump(socket, admitted, items));
        assert_eq!(relayed(&mut unread).await, 16);
        host.await.unwrap();
        write_until_refused(&input).await;
        assert!(previews.admit("/repo", "thread", "c1", 3000).is_err());

        tokio::time::pause();
        tokio::time::sleep(DRAIN + Duration::from_secs(1)).await;
        assert!(previews.admit("/repo", "thread", "c1", 3000).is_ok());
    }

    async fn write_until_refused(input: &mpsc::Sender<Vec<u8>>) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while input.send(b"late".to_vec()).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("writes to a broken tunnel are refused");
    }
}
