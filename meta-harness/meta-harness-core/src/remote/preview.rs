use std::io::ErrorKind;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinHandle;

use super::Thread;
use super::account::{current_account, may_connect};
use crate::api::PREVIEW_CHUNK;
use crate::util::accept_each;

const MAX_RELAYS: usize = 64;

const RELAY_IDLE: Duration = Duration::from_secs(300);

const FREE_PORT_TRIES: usize = 8;

type Claimed = (TcpListener, Option<TcpListener>);

static CONNECTIONS: AtomicU64 = AtomicU64::new(1);

pub struct Preview {
    port: u16,
    thread: Thread,
    accepting: JoinHandle<()>,
}

impl Preview {
    pub fn local_port(&self) -> u16 {
        self.port
    }

    pub async fn close(mut self) -> Result<(), String> {
        let thread = self.thread.clone();
        self.accepting.abort();
        let _ = (&mut self.accepting).await;
        thread.preview_close().await
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

impl Thread {
    pub async fn preview(&self, port: u16, listen: u16) -> Result<Preview, String> {
        self.preview_with_idle(port, listen, RELAY_IDLE).await
    }

    pub(crate) async fn preview_with_idle(
        &self,
        port: u16,
        listen: u16,
        idle: Duration,
    ) -> Result<Preview, String> {
        let (ipv4, ipv6) = claim(listen).await?;
        let bound = ipv4
            .local_addr()
            .map_err(|e| format!("The preview listener has no address: {e}"))?
            .port();
        self.preview_open(port).await?;
        let thread = self.clone();
        let accepting = tokio::spawn(accept(
            thread.clone(),
            port,
            ipv4,
            ipv6,
            current_account(),
            idle,
        ));
        Ok(Preview {
            port: bound,
            thread,
            accepting,
        })
    }
}

async fn claim(listen: u16) -> Result<Claimed, String> {
    match listen {
        0 => claim_free(free_port).await,
        port => claim_port(port).await,
    }
}

async fn free_port() -> Result<u16, String> {
    TcpListener::bind(("127.0.0.1", 0))
        .await
        .and_then(|l| l.local_addr())
        .map(|address| address.port())
        .map_err(|e| format!("This computer has no free port: {e}"))
}

pub(crate) async fn claim_free(
    offered: impl AsyncFn() -> Result<u16, String>,
) -> Result<Claimed, String> {
    let mut taken = String::new();
    for _ in 0..FREE_PORT_TRIES {
        match claim_port(offered().await?).await {
            Ok(claimed) => return Ok(claimed),
            Err(e) => taken = e,
        }
    }
    Err(taken)
}

async fn claim_port(listen: u16) -> Result<Claimed, String> {
    for address in ["0.0.0.0", "::", "::1"] {
        if let Err(e) = TcpListener::bind((address, listen)).await
            && e.kind() == ErrorKind::AddrInUse
        {
            return Err(format!(
                "This computer's port {listen} is not free on {address}: {e}"
            ));
        }
    }
    let ipv4 = TcpListener::bind(("127.0.0.1", listen))
        .await
        .map_err(|e| format!("This computer's port {listen} is not free: {e}"))?;
    match TcpListener::bind(("::1", listen)).await {
        Ok(ipv6) => Ok((ipv4, Some(ipv6))),
        Err(e) if e.kind() == ErrorKind::AddrInUse => Err(format!(
            "This computer's port {listen} is not free on ::1: {e}"
        )),
        Err(_) => Ok((ipv4, None)),
    }
}

async fn accept(
    thread: Thread,
    port: u16,
    ipv4: TcpListener,
    ipv6: Option<TcpListener>,
    account: u32,
    idle: Duration,
) {
    let slots = Arc::new(Semaphore::new(MAX_RELAYS));
    let serve = move |socket| {
        let slot = slots.clone().try_acquire_owned();
        let connection = format!("c{}", CONNECTIONS.fetch_add(1, Ordering::Relaxed));
        let thread = thread.clone();
        async move {
            if let Ok(_slot) = slot {
                relay(thread, port, connection, socket, account, idle).await;
            }
        }
    };
    let second = async {
        if let Some(ipv6) = ipv6 {
            accept_each(ipv6, &serve).await;
        }
    };
    tokio::join!(accept_each(ipv4, &serve), second);
}

async fn relay(
    thread: Thread,
    port: u16,
    connection: String,
    socket: TcpStream,
    account: u32,
    idle: Duration,
) {
    let (Ok(peer), Ok(listening)) = (socket.peer_addr(), socket.local_addr()) else {
        return;
    };
    if !may_connect(peer, listening, account).await {
        return;
    }
    let Ok(mut answers) = thread.preview_stream(&connection, port).await else {
        return;
    };
    let (mut reader, mut writer) = socket.into_split();
    let active = Notify::new();
    let upstream = async {
        let mut buffer = vec![0u8; PREVIEW_CHUNK];
        loop {
            let read = reader.read(&mut buffer).await.map_err(|e| e.to_string())?;
            if read == 0 {
                return Ok::<(), String>(());
            }
            active.notify_one();
            thread.preview_write(&connection, &buffer[..read]).await?;
        }
    };
    let downstream = async {
        while let Some(text) = answers.recv().await? {
            active.notify_one();
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(text)
                .map_err(|e| e.to_string())?;
            writer.write_all(&bytes).await.map_err(|e| e.to_string())?;
        }
        Ok::<(), String>(())
    };
    let quiet = async { while tokio::time::timeout(idle, active.notified()).await.is_ok() {} };
    tokio::select! {
        _ = upstream => {}
        _ = downstream => {}
        _ = quiet => {}
    }
}
