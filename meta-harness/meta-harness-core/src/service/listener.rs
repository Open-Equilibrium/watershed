use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use super::admit::Listener;
use super::{Shared, accept, to};
use crate::api::{RemoteCall, RemoteStatus};
use crate::hosts;
use crate::util::lock;

const RETRY: Duration = Duration::from_secs(30);
const OUTPUT: u64 = 64 * 1024;

#[derive(Default)]
pub(super) struct Remote {
    port: Option<u16>,
    pub(super) listening: Vec<Listening>,
    waiting: Option<String>,
}

pub(super) struct Listening {
    address: SocketAddr,
    task: JoinHandle<()>,
    _ends: tokio::sync::watch::Sender<bool>,
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn addresses(shared: &Shared) -> Result<Vec<IpAddr>, String> {
    match &shared.remote_bind {
        Some(ips) => Ok(ips.clone()),
        None => tailscale_addresses().await,
    }
}

impl Remote {
    pub(super) fn refresh(
        &mut self,
        shared: &Arc<Shared>,
        port: u16,
        ips: Result<Vec<IpAddr>, String>,
    ) -> Result<(), String> {
        self.port = Some(port);
        let mut failure = "No Tailscale address is available.".to_owned();
        let ips = match ips {
            Ok(ips) => {
                self.listening
                    .retain(|l| l.address.port() == port && ips.contains(&l.address.ip()));
                ips
            }
            Err(error) => {
                failure = error;
                Vec::new()
            }
        };
        for ip in ips {
            let address = SocketAddr::new(ip, port);
            if self.listening.iter().any(|l| l.address == address) {
                continue;
            }
            let socket = std::net::TcpListener::bind(address)
                .and_then(|socket| socket.set_nonblocking(true).map(|()| socket))
                .and_then(TcpListener::from_std);
            match socket {
                Ok(listener) => {
                    let (ends, stopped) = tokio::sync::watch::channel(false);
                    let task =
                        tokio::spawn(accept(listener, shared.clone(), Listener::Remote, stopped));
                    self.listening.push(Listening {
                        address,
                        task,
                        _ends: ends,
                    });
                }
                Err(error) => failure = format!("Could not listen on {address}: {error}"),
            }
        }
        self.waiting = self.listening.is_empty().then_some(failure);
        self.waiting.clone().map_or(Ok(()), Err)
    }

    fn status(&self) -> Option<RemoteStatus> {
        Some(RemoteStatus {
            port: self.port?,
            addresses: self
                .listening
                .iter()
                .map(|l| format!("ws://{}", l.address))
                .collect(),
            waiting: self.waiting.clone(),
        })
    }
}

pub(super) async fn start(shared: &Arc<Shared>, port: u16) -> Result<(), String> {
    let ips = addresses(shared).await;
    lock(&shared.remote).refresh(shared, port, ips)
}

pub(super) async fn retry(shared: Arc<Shared>) {
    loop {
        tokio::time::sleep(RETRY).await;
        if lock(&shared.remote).port.is_none() {
            continue;
        }
        let ips = addresses(&shared).await;
        let _serial = shared.remote_serial.lock().await;
        let mut remote = lock(&shared.remote);
        if let Some(port) = remote.port {
            let _ = remote.refresh(&shared, port, ips);
        }
    }
}

pub(super) async fn on(shared: &Arc<Shared>, port: u16) -> Result<RemoteStatus, String> {
    if port == 0 {
        return Err("Remote access needs a port from 1 to 65535.".to_owned());
    }
    let _serial = shared.remote_serial.lock().await;
    if let Some(status) =
        status(shared).filter(|status| status.port == port && status.waiting.is_none())
    {
        return Ok(status);
    }
    let mut remote = Remote::default();
    remote.refresh(shared, port, addresses(shared).await)?;
    hosts::set_remote_port(&shared.store.db(), Some(port))?;
    let status = remote.status().expect("the port is set");
    *lock(&shared.remote) = remote;
    Ok(status)
}

pub(super) async fn off(shared: &Arc<Shared>) -> Result<(), String> {
    let _serial = shared.remote_serial.lock().await;
    hosts::set_remote_port(&shared.store.db(), None)?;
    let stopped = std::mem::take(&mut *lock(&shared.remote));
    for mut listener in stopped.listening {
        listener.task.abort();
        let _ = (&mut listener.task).await;
    }
    Ok(())
}

pub(super) fn status(shared: &Shared) -> Option<RemoteStatus> {
    lock(&shared.remote).status()
}

pub(super) async fn call(shared: &Arc<Shared>, call: RemoteCall) -> Result<Value, String> {
    match call {
        RemoteCall::On { port } => to(on(shared, port).await?),
        RemoteCall::Off => to(off(shared).await?),
        RemoteCall::Status => to(status(shared)),
    }
}

async fn tailscale_addresses() -> Result<Vec<IpAddr>, String> {
    let answer = tailscale_output(&["ip"]).await;
    let found = parse_addresses(&answer.unwrap_or_default());
    if found.is_empty() {
        return Err(
            "Remote access needs Tailscale: install Tailscale and sign in, so this computer has a \
             Tailscale address."
                .to_owned(),
        );
    }
    Ok(found)
}

#[cfg(target_os = "macos")]
const TAILSCALE: [&str; 2] = [
    "tailscale",
    "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
];

#[cfg(not(target_os = "macos"))]
const TAILSCALE: [&str; 1] = ["tailscale"];

async fn tailscale_output(args: &[&str]) -> Option<String> {
    for program in TAILSCALE {
        let mut command = tokio::process::Command::new(program);
        command.args(args);
        let what = "Tailscale could not name its addresses";
        let answer = crate::asked(command, what, "", crate::util::TIMEOUT, OUTPUT).await;
        if let Ok(addresses) = answer.and_then(crate::Answer::said) {
            return Some(addresses);
        }
    }
    None
}

pub(crate) fn parse_addresses(text: &str) -> Vec<IpAddr> {
    text.lines()
        .filter_map(|line| line.trim().parse::<IpAddr>().ok())
        .filter(in_tailscale)
        .collect()
}

pub(crate) fn in_tailscale(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            first == 100 && (64..128).contains(&second)
        }
        IpAddr::V6(ip) => {
            let [a, b, c, ..] = ip.segments();
            (a, b, c) == (0xfd7a, 0x115c, 0xa1e0)
        }
    }
}
