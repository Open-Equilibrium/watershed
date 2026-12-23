use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use serde_json::Value;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};
use tokio::time::timeout;

use super::tools::{Maker, PARENTS, made_by};
use super::{Credited, Shared};
use crate::api::{DEVICE_WRITE, DeviceCall, DeviceCallRefusal};
use crate::device_threads::Calls;
use crate::hosts::{self, random};
use crate::util::{hex, lock};

const MOST_OPEN: usize = 8;
const QUEUED: usize = 16;
const LOOKED_UP: Duration = Duration::from_secs(10);
const PLACE: Duration = Duration::from_secs(10);
const TAKEN: Duration = Duration::from_secs(10);
const DRAIN: Duration = Duration::from_secs(30);
const CLOSED: &str = "This device call is closed.";

impl Shared {
    pub(super) async fn device_calls_of(&self, thread: &str) -> Result<Calls, String> {
        if let Some(known) = self.device_threads.calls(thread)? {
            return Ok(known);
        }
        timeout(LOOKED_UP, self.look_up(thread))
            .await
            .map_err(|_| "T3 did not say in time who made this thread.")?
    }

    pub(super) async fn settle_device_calls(&self, thread: &str) {
        if let Err(error) = self.device_calls_of(thread).await {
            eprintln!("meta: threads made from {thread} may be refused the Workspace: {error}");
        }
    }

    async fn look_up(&self, thread: &str) -> Result<Calls, String> {
        let threads = &self.device_threads;
        let mut from = thread.to_owned();
        for _ in 0..PARENTS {
            let maker = match made_by(&self.host.client, &from, LOOKED_UP).await? {
                Maker::Thread(maker) => maker,
                Maker::Person => return threads.settle(thread, Calls::Here),
                Maker::Unknown => return Ok(Calls::Refused),
            };
            match threads.calls(&maker)? {
                Some(Calls::Here) => return threads.settle(thread, Calls::Here),
                Some(_) => return threads.settle(thread, Calls::Refused),
                None => from = maker,
            }
        }
        Err("Too many threads lead to this one to tell where its calls go.".to_owned())
    }

    pub(super) async fn call_device(
        &self,
        thread: &str,
    ) -> Result<Result<Line, DeviceCallRefusal>, String> {
        let pairing = match self.device_calls_of(thread).await? {
            Calls::Device(pairing) => pairing,
            Calls::Here => return Ok(Err(DeviceCallRefusal::NotPassed)),
            Calls::Refused | Calls::Moved => return Ok(Err(DeviceCallRefusal::Refused)),
        };
        if hosts::pairing(&self.store.db(), &pairing.client)?.as_ref() != Some(&pairing) {
            return Ok(Err(DeviceCallRefusal::Refused));
        }
        Ok(self.device_calls.call(&pairing.client, thread).await)
    }
}

#[derive(Default)]
struct State {
    serial: u64,
    devices: HashMap<String, Device>,
    places: HashMap<String, Arc<Semaphore>>,
    open: HashMap<String, Open>,
}

struct Device {
    serial: u64,
    news: Arc<Notify>,
}

struct Open {
    serial: u64,
    client: String,
    thread: String,
    told: bool,
    to_device: mpsc::Sender<Vec<u8>>,
    to_program: mpsc::Sender<Vec<u8>>,
    waiting: Option<Waiting>,
    closed: watch::Sender<()>,
}

struct Waiting {
    bytes: mpsc::Receiver<Vec<u8>>,
    taken: oneshot::Sender<()>,
}

#[derive(Default)]
pub(super) struct DeviceCalls(Arc<Mutex<State>>);

impl DeviceCalls {
    pub(super) fn listen(&self, client: &str) -> Listening {
        let news = Arc::new(Notify::new());
        news.notify_one();
        let mut state = lock(&self.0);
        state.serial += 1;
        let serial = state.serial;
        for open in state.open.values_mut().filter(|open| open.client == client) {
            open.told = false;
        }
        let device = Device {
            serial,
            news: news.clone(),
        };
        if let Some(earlier) = state.devices.insert(client.to_owned(), device) {
            earlier.news.notify_one();
        }
        Listening {
            state: self.0.clone(),
            client: client.to_owned(),
            serial,
            news,
        }
    }

    pub(super) async fn call(&self, client: &str, thread: &str) -> Result<Line, DeviceCallRefusal> {
        let places = {
            let mut state = lock(&self.0);
            if !state.devices.contains_key(client) {
                return Err(DeviceCallRefusal::Away);
            }
            let places = state.places.entry(client.to_owned());
            let places = places.or_insert_with(|| Arc::new(Semaphore::new(MOST_OPEN)));
            places.clone()
        };
        let place = match timeout(PLACE, places.acquire_owned()).await {
            Ok(Ok(place)) => place,
            _ => return Err(DeviceCallRefusal::Busy),
        };
        let (line, taken) = self.announce(client, thread, place)?;
        match timeout(TAKEN, taken).await {
            Ok(Ok(())) => Ok(line),
            Ok(Err(_)) => Err(DeviceCallRefusal::Away),
            Err(_) => Err(DeviceCallRefusal::Busy),
        }
    }

    fn announce(
        &self,
        client: &str,
        thread: &str,
        place: OwnedSemaphorePermit,
    ) -> Result<(Line, oneshot::Receiver<()>), DeviceCallRefusal> {
        let mut state = lock(&self.0);
        let device = state.devices.get(client).ok_or(DeviceCallRefusal::Away)?;
        device.news.notify_one();
        state.serial += 1;
        let serial = state.serial;
        let connection = hex(&random::<16>());
        let (closed, closing) = watch::channel(());
        let (to_device, for_device) = mpsc::channel(QUEUED);
        let (to_program, for_program) = mpsc::channel(QUEUED);
        let (taken, waits) = oneshot::channel();
        state.open.insert(
            connection.clone(),
            Open {
                serial,
                client: client.to_owned(),
                thread: thread.to_owned(),
                told: false,
                to_device,
                to_program,
                waiting: Some(Waiting {
                    bytes: for_device,
                    taken,
                }),
                closed,
            },
        );
        let line = Line {
            state: self.0.clone(),
            connection,
            bytes: for_program,
            closing,
            _place: Some(place),
        };
        Ok((line, waits))
    }

    pub(super) fn take(&self, client: &str, connection: &str) -> Result<Line, String> {
        let mut state = lock(&self.0);
        let open = state.open.get_mut(connection);
        let open = open.filter(|open| open.client == client).ok_or(CLOSED)?;
        let waiting = open.waiting.take().ok_or(CLOSED)?;
        waiting.taken.send(()).map_err(|()| CLOSED)?;
        let closing = open.closed.subscribe();
        Ok(Line {
            state: self.0.clone(),
            connection: connection.to_owned(),
            bytes: waiting.bytes,
            closing,
            _place: None,
        })
    }

    pub(super) async fn write(
        &self,
        device: Option<&str>,
        connection: &str,
        data: &str,
    ) -> Result<(), String> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|_| "The bytes of a device call are not base64.")?;
        if bytes.len() > DEVICE_WRITE {
            return Err("A write to a device call is larger than the limit.".to_owned());
        }
        let peer = match (lock(&self.0).open.get(connection), device) {
            (Some(open), None) => open.to_device.clone(),
            (Some(open), Some(client)) if open.client == client => open.to_program.clone(),
            _ => return Err(CLOSED.to_owned()),
        };
        peer.send(bytes).await.map_err(|_| CLOSED.to_owned())
    }
}

pub(super) struct Listening {
    state: Arc<Mutex<State>>,
    client: String,
    serial: u64,
    news: Arc<Notify>,
}

impl Listening {
    pub(super) async fn next(&mut self) -> Option<DeviceCall> {
        loop {
            {
                let mut state = lock(&self.state);
                let current = state.devices.get(&self.client);
                if current.is_none_or(|device| device.serial != self.serial) {
                    return None;
                }
                let untold = state.open.iter_mut().filter(|(_, open)| {
                    open.client == self.client && open.waiting.is_some() && !open.told
                });
                if let Some((connection, open)) = untold.min_by_key(|(_, open)| open.serial) {
                    open.told = true;
                    return Some(DeviceCall {
                        connection: connection.clone(),
                        thread: open.thread.clone(),
                    });
                }
            }
            self.news.notified().await;
        }
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        let current = state.devices.get(&self.client);
        if current.is_some_and(|device| device.serial == self.serial) {
            state.devices.remove(&self.client);
            state
                .open
                .retain(|_, open| open.client != self.client || open.waiting.is_none());
        }
    }
}

pub(super) struct Line {
    state: Arc<Mutex<State>>,
    connection: String,
    bytes: mpsc::Receiver<Vec<u8>>,
    closing: watch::Receiver<()>,
    _place: Option<OwnedSemaphorePermit>,
}

impl Line {
    pub(super) fn connection(&self) -> &str {
        &self.connection
    }

    pub(super) async fn pass(mut self, items: Credited) {
        while let Some(bytes) = self.bytes.recv().await {
            let text = base64::engine::general_purpose::STANDARD.encode(bytes);
            let left = async {
                while self.closing.changed().await.is_ok() {}
                tokio::time::sleep(DRAIN).await;
            };
            tokio::select! {
                sent = items.send(Ok(Value::String(text))) => if sent.is_err() {
                    return;
                },
                () = left => return,
            }
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        lock(&self.state).open.remove(&self.connection);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use futures_util::StreamExt as _;
    use tokio::time::Instant;

    use super::*;
    use crate::service::Credit;

    async fn both(calls: &DeviceCalls, listening: &mut Listening) -> (Line, Line) {
        let taking = async {
            let call = listening.next().await.unwrap();
            calls.take("phone", &call.connection).unwrap()
        };
        let (program, device) = tokio::join!(calls.call("phone", "thread"), taking);
        (program.unwrap(), device)
    }

    fn refusal(called: Result<Line, DeviceCallRefusal>) -> Option<DeviceCallRefusal> {
        called.err()
    }

    #[tokio::test(start_paused = true)]
    async fn calls_nobody_takes_are_gone_once_they_expire() {
        let calls = DeviceCalls::default();
        let mut listening = calls.listen("phone");
        let untaken = (0..MOST_OPEN).map(|_| calls.call("phone", "old"));
        for called in futures_util::future::join_all(untaken).await {
            assert_eq!(refusal(called), Some(DeviceCallRefusal::Busy));
        }
        let (_program, _device) = both(&calls, &mut listening).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_that_stops_listening_ends_its_untaken_calls_and_a_new_connection_gets_them() {
        let calls = DeviceCalls::default();
        let mut first = calls.listen("phone");
        let started = Instant::now();
        let taking = async {
            let call = first.next().await.unwrap();
            let mut second = calls.listen("phone");
            assert_eq!(first.next().await, None);
            drop(first);
            assert_eq!(second.next().await, Some(call.clone()));
            let line = calls.take("phone", &call.connection).unwrap();
            (second, line)
        };
        let (called, (mut listening, _line)) = tokio::join!(calls.call("phone", "thread"), taking);
        assert!(called.is_ok());
        let leaving = async {
            listening.next().await.unwrap();
            drop(listening);
        };
        let (called, ()) = tokio::join!(calls.call("phone", "thread"), leaving);
        assert_eq!(refusal(called), Some(DeviceCallRefusal::Away));
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_waits_its_turn_for_a_free_place_before_the_device_is_busy() {
        let calls = Arc::new(DeviceCalls::default());
        let mut listening = calls.listen("phone");
        let mut open = Vec::new();
        for _ in 0..MOST_OPEN {
            open.push(both(&calls, &mut listening).await);
        }
        let mut waiting = Vec::new();
        for thread in ["first", "second", "third"] {
            let calls = calls.clone();
            waiting.push(tokio::spawn(
                async move { calls.call("phone", thread).await },
            ));
            tokio::task::yield_now().await;
        }
        tokio::time::sleep(PLACE / 2).await;
        let mut lines = Vec::new();
        for thread in ["first", "second"] {
            drop(open.pop());
            let call = listening.next().await.unwrap();
            assert_eq!(call.thread, thread);
            lines.push(calls.take("phone", &call.connection).unwrap());
            lines.push(waiting.remove(0).await.unwrap().unwrap());
        }
        let last = waiting.remove(0).await.unwrap();
        assert_eq!(refusal(last), Some(DeviceCallRefusal::Busy));
    }

    #[tokio::test(start_paused = true)]
    async fn a_closed_call_never_waits_for_a_reader_that_stopped() {
        let calls = DeviceCalls::default();
        let mut listening = calls.listen("phone");
        let (program, device) = both(&calls, &mut listening).await;
        let connection = program.connection().to_owned();
        let (items, mut read) = Credited::new(Credit::new());
        let passing = tokio::spawn(program.pass(items));
        let sent = crate::api::PREVIEW_QUEUE + 2;
        for _ in 0..sent {
            let write = calls.write(Some("phone"), &connection, "YQ==");
            write.await.unwrap();
        }
        drop(device);
        let ended = timeout(DRAIN * 2, passing).await;
        assert!(ended.is_ok(), "the closed call still waits");
        let mut heard = 0;
        while read.next().await.is_some() {
            heard += 1;
        }
        assert_eq!(heard, crate::api::PREVIEW_QUEUE);
    }
}
