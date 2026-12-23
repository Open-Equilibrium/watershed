use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use super::Credited;
use crate::api::{DEVICE_WRITE, DeviceCall, DeviceCallRefusal};
use crate::hosts::random;
use crate::util::{hex, lock};

const MOST_OPEN: usize = 8;
const QUEUED: usize = 16;
const TAKEN: Duration = Duration::from_secs(10);
const CLOSED: &str = "This device call is closed.";

#[derive(Default)]
struct State {
    serial: u64,
    devices: HashMap<String, Device>,
    open: HashMap<String, Open>,
}

struct Device {
    serial: u64,
    calls: mpsc::Sender<DeviceCall>,
}

struct Open {
    client: String,
    to_device: mpsc::Sender<Vec<u8>>,
    to_program: mpsc::Sender<Vec<u8>>,
    waiting: Option<Waiting>,
}

struct Waiting {
    bytes: mpsc::Receiver<Vec<u8>>,
    taken: oneshot::Sender<()>,
}

#[derive(Default)]
pub(super) struct DeviceCalls(Arc<Mutex<State>>);

impl DeviceCalls {
    pub(super) fn listen(&self, client: &str) -> Listening {
        let (calls, announced) = mpsc::channel(MOST_OPEN);
        let mut state = lock(&self.0);
        state.serial += 1;
        let serial = state.serial;
        state
            .devices
            .insert(client.to_owned(), Device { serial, calls });
        Listening {
            state: self.0.clone(),
            client: client.to_owned(),
            serial,
            announced,
        }
    }

    pub(super) async fn call(&self, client: &str, thread: &str) -> Result<Line, DeviceCallRefusal> {
        let (line, taken) = self.announce(client, thread)?;
        match tokio::time::timeout(TAKEN, taken).await {
            Ok(Ok(())) => Ok(line),
            _ => Err(DeviceCallRefusal::Away),
        }
    }

    fn announce(
        &self,
        client: &str,
        thread: &str,
    ) -> Result<(Line, oneshot::Receiver<()>), DeviceCallRefusal> {
        let mut state = lock(&self.0);
        let device = state.devices.get(client).ok_or(DeviceCallRefusal::Away)?;
        let open = state.open.values().filter(|open| open.client == client);
        if open.count() >= MOST_OPEN {
            return Err(DeviceCallRefusal::Busy);
        }
        let connection = hex(&random::<16>());
        let announced = device.calls.try_send(DeviceCall {
            connection: connection.clone(),
            thread: thread.to_owned(),
        });
        announced.map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => DeviceCallRefusal::Busy,
            mpsc::error::TrySendError::Closed(_) => DeviceCallRefusal::Away,
        })?;
        let (to_device, for_device) = mpsc::channel(QUEUED);
        let (to_program, for_program) = mpsc::channel(QUEUED);
        let (taken, waits) = oneshot::channel();
        state.open.insert(
            connection.clone(),
            Open {
                client: client.to_owned(),
                to_device,
                to_program,
                waiting: Some(Waiting {
                    bytes: for_device,
                    taken,
                }),
            },
        );
        let line = Line {
            state: self.0.clone(),
            connection,
            bytes: for_program,
        };
        Ok((line, waits))
    }

    pub(super) fn take(&self, client: &str, connection: &str) -> Result<Line, String> {
        let mut state = lock(&self.0);
        let waiting = state
            .open
            .get_mut(connection)
            .filter(|open| open.client == client)
            .and_then(|open| open.waiting.take())
            .ok_or(CLOSED)?;
        waiting.taken.send(()).map_err(|()| CLOSED)?;
        Ok(Line {
            state: self.0.clone(),
            connection: connection.to_owned(),
            bytes: waiting.bytes,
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
    announced: mpsc::Receiver<DeviceCall>,
}

impl Listening {
    pub(super) async fn next(&mut self) -> Option<DeviceCall> {
        self.announced.recv().await
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        let current = state.devices.get(&self.client);
        if current.is_some_and(|device| device.serial == self.serial) {
            state.devices.remove(&self.client);
        }
    }
}

pub(super) struct Line {
    state: Arc<Mutex<State>>,
    connection: String,
    bytes: mpsc::Receiver<Vec<u8>>,
}

impl Line {
    pub(super) fn connection(&self) -> &str {
        &self.connection
    }

    pub(super) async fn pass(mut self, items: Credited) {
        while let Some(bytes) = self.bytes.recv().await {
            let text = base64::engine::general_purpose::STANDARD.encode(bytes);
            if items.send(Ok(Value::String(text))).await.is_err() {
                return;
            }
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        lock(&self.state).open.remove(&self.connection);
    }
}
