use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc};
use tokio::task::AbortHandle;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

use super::{SUBSCRIBE, until};
use crate::t3::Client;

pub fn frame(value: Value) -> Message {
    Message::Text(value.to_string().into())
}

pub fn ok(id: &str, value: Value) -> Message {
    frame(json!({"_tag": "Exit", "requestId": id, "exit": {"_tag": "Success", "value": value}}))
}

pub fn fail(id: &str, cause: Value) -> Message {
    frame(json!({"_tag": "Exit", "requestId": id, "exit": {"_tag": "Failure", "cause": cause}}))
}

pub fn chunk(id: &str, values: Vec<Value>) -> Message {
    frame(json!({"_tag": "Chunk", "requestId": id, "values": values}))
}

enum Out {
    Chunk(String, Vec<Value>),
    Answer(Message),
    Disconnect,
    Stop,
}

#[derive(Default)]
struct Log {
    requests: Vec<(String, Value)>,
    latest: HashMap<String, String>,
    interrupts: Vec<String>,
}

pub struct Fake {
    pub origin: String,
    log: Arc<Mutex<Log>>,
    accepted: Arc<AtomicUsize>,
    hung_up: Arc<AtomicUsize>,
    out: mpsc::UnboundedSender<Out>,
    stop: Arc<Notify>,
    clients: Mutex<Vec<Client>>,
    listeners: Listeners,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.clients.lock().unwrap().iter().for_each(Client::close);
    }
}

struct Listeners(Vec<AbortHandle>);

impl Drop for Listeners {
    fn drop(&mut self) {
        self.0.iter().for_each(AbortHandle::abort);
    }
}

type Pages = dyn Fn(String) -> BoxFuture<'static, Value> + Send + Sync;

async fn serve(mut connection: TcpStream, socket: String, page: &Pages) {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        match connection.read_u8().await {
            Ok(byte) => head.push(byte),
            Err(_) => return,
        }
    }
    let asked = String::from_utf8_lossy(&head);
    let asked = asked.split(' ').nth(1).unwrap_or_default().to_owned();
    if asked.starts_with("/ws") {
        let mut behind = TcpStream::connect(socket).await.unwrap();
        behind.write_all(&head).await.unwrap();
        let _ = tokio::io::copy_bidirectional(&mut connection, &mut behind).await;
        return;
    }
    let body = page(asked).await.to_string();
    let answer = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = connection.write_all(answer.as_bytes()).await;
    let _ = connection.shutdown().await;
}

impl Fake {
    pub async fn start_with_pages(
        answer: impl Fn(&str, &Value, &str) -> Vec<Message> + Send + 'static,
        page: impl Fn(String) -> BoxFuture<'static, Value> + Send + Sync + 'static,
    ) -> Self {
        let mut fake = Self::start(answer).await;
        let front = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let behind = fake.origin.replace("http://", "");
        fake.origin = format!("http://{}", front.local_addr().unwrap());
        let page: Arc<Pages> = Arc::new(page);
        let front = tokio::spawn(async move {
            while let Ok((connection, _)) = front.accept().await {
                let (behind, page) = (behind.clone(), page.clone());
                tokio::spawn(async move { serve(connection, behind, &*page).await });
            }
        });
        fake.listeners.0.push(front.abort_handle());
        fake
    }

    pub async fn start(
        answer: impl Fn(&str, &Value, &str) -> Vec<Message> + Send + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let log: Arc<Mutex<Log>> = Arc::default();
        let accepted: Arc<AtomicUsize> = Arc::default();
        let hung_up: Arc<AtomicUsize> = Arc::default();
        let (out, mut outgoing) = mpsc::unbounded_channel();
        let stop = Arc::new(Notify::new());
        let (shared, counter, stop_task) = (log.clone(), accepted.clone(), stop.clone());
        let hung_up_task = hung_up.clone();
        let listening = tokio::spawn(async move {
            let mut handle_open = true;
            'connections: loop {
                let connection = tokio::select! {
                    biased;
                    _ = stop_task.notified() => break 'connections,
                    connection = listener.accept() => connection.unwrap().0,
                };
                connection.set_nodelay(true).unwrap();
                counter.fetch_add(1, Ordering::SeqCst);
                let mut socket = accept_async(connection).await.unwrap();
                loop {
                    tokio::select! {
                        incoming = socket.next() => {
                            let Some(Ok(message)) = incoming else { break };
                            let text = match message {
                                Message::Text(text) => text,
                                Message::Ping(_) | Message::Pong(_) => continue,
                                _ => break,
                            };
                            let frames = match serde_json::from_str::<Value>(&text).unwrap() {
                                Value::Array(frames) => frames,
                                frame => vec![frame],
                            };
                            for request in frames.iter().filter(|f| f["_tag"] == "Request") {
                                let id = request["id"].as_str().unwrap().to_owned();
                                let tag = request["tag"].as_str().unwrap().to_owned();
                                let payload = request["payload"].clone();
                                {
                                    let mut log = shared.lock().unwrap();
                                    log.latest.insert(tag.clone(), id.clone());
                                    log.requests.push((tag.clone(), payload.clone()));
                                }
                                for reply in answer(&tag, &payload, &id) {
                                    socket.send(reply).await.unwrap();
                                }
                            }
                            for interrupt in frames.iter().filter(|f| f["_tag"] == "Interrupt") {
                                let id = interrupt["requestId"].as_str().unwrap().to_owned();
                                shared.lock().unwrap().interrupts.push(id);
                            }
                        }
                        next = outgoing.recv(), if handle_open => match next {
                            Some(Out::Chunk(tag, values)) => {
                                let id = shared.lock().unwrap().latest[&tag].clone();
                                if !shared.lock().unwrap().interrupts.contains(&id) {
                                    socket.send(chunk(&id, values)).await.unwrap();
                                }
                            }
                            Some(Out::Answer(message)) => socket.send(message).await.unwrap(),
                            Some(Out::Disconnect) => {
                                let _ = socket.close(None).await;
                                continue 'connections;
                            }
                            Some(Out::Stop) => {
                                let _ = socket.close(None).await;
                                break 'connections;
                            }
                            None => handle_open = false,
                        },
                    }
                }
                hung_up_task.fetch_add(1, Ordering::SeqCst);
            }
            while listener.accept().await.is_ok() {}
        });
        Self {
            origin,
            log,
            accepted,
            hung_up,
            out,
            stop,
            clients: Mutex::default(),
            listeners: Listeners(vec![listening.abort_handle()]),
        }
    }

    #[cfg(test)]
    pub(crate) async fn client(&self) -> Client {
        let issue = || -> BoxFuture<'static, _> { Box::pin(async { Ok("token".to_owned()) }) };
        let client = Client::connect(&self.origin, issue, || true).await.unwrap();
        self.clients.lock().unwrap().push(client.clone());
        client
    }

    #[cfg(test)]
    pub(crate) async fn host(&self) -> crate::host::Host {
        crate::host::Host::scripted(self.client().await, crate::t3::Verified::absent())
    }

    pub fn push(&self, tag: &str, values: Vec<Value>) {
        let _ = self.out.send(Out::Chunk(tag.to_owned(), values));
    }

    pub fn send_events(&self, events: Vec<Value>) {
        self.push(SUBSCRIBE, events);
    }

    pub fn answer(&self, message: Message) {
        let _ = self.out.send(Out::Answer(message));
    }

    pub fn request_id(&self, tag: &str) -> String {
        self.log.lock().unwrap().latest[tag].clone()
    }

    pub fn interrupts(&self, id: &str) -> bool {
        self.log.lock().unwrap().interrupts.iter().any(|i| i == id)
    }

    pub async fn interrupted(&self, id: &str) {
        until(format!("an interrupt of request {id}"), || {
            self.interrupts(id)
        })
        .await;
    }

    pub fn drop_connection(&self) {
        let _ = self.out.send(Out::Disconnect);
    }

    pub fn close(&self) {
        self.stop.notify_one();
        let _ = self.out.send(Out::Stop);
    }

    pub fn connections(&self) -> usize {
        self.accepted.load(Ordering::SeqCst)
    }

    pub async fn hung_up(&self, count: usize) {
        until(format!("{count} hang-ups"), || {
            self.hung_up.load(Ordering::SeqCst) >= count
        })
        .await;
    }

    pub async fn accepted(&self, count: usize) {
        until(format!("{count} accepted connections"), || {
            self.connections() >= count
        })
        .await;
    }

    pub async fn received(&self, tag: &str, count: usize) {
        until(format!("{count} requests for {tag}"), || {
            self.payloads(tag).len() >= count
        })
        .await;
    }

    pub fn payloads(&self, tag: &str) -> Vec<Value> {
        self.log
            .lock()
            .unwrap()
            .requests
            .iter()
            .filter(|(t, _)| t == tag)
            .map(|(_, payload)| payload.clone())
            .collect()
    }
}
