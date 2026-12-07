use std::io::ErrorKind;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

use super::Thread;
use crate::api::PREVIEW_CHUNK;

const MAX_RELAYS: usize = 64;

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
        let listener = TcpListener::bind(("127.0.0.1", listen))
            .await
            .map_err(|e| format!("This computer's port {listen} is not free: {e}"))?;
        if let Err(e) = TcpListener::bind(("::1", listen)).await
            && e.kind() == ErrorKind::AddrInUse
        {
            return Err(format!(
                "This computer's port {listen} is not free on ::1: {e}"
            ));
        }
        let bound = listener
            .local_addr()
            .map_err(|e| format!("The preview listener has no address: {e}"))?
            .port();
        self.preview_open(port).await?;
        let thread = self.clone();
        let accepting = tokio::spawn(accept(thread.clone(), port, listener));
        Ok(Preview {
            port: bound,
            thread,
            accepting,
        })
    }
}

async fn accept(thread: Thread, port: u16, listener: TcpListener) {
    let mut relays = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((socket, _)) = accepted else { return };
                if relays.len() >= MAX_RELAYS {
                    continue;
                }
                let connection = format!("c{}", CONNECTIONS.fetch_add(1, Ordering::Relaxed));
                relays.spawn(relay(thread.clone(), port, connection, socket));
            }
            Some(_) = relays.join_next(), if !relays.is_empty() => {}
        }
    }
}

async fn relay(thread: Thread, port: u16, connection: String, socket: TcpStream) {
    let Ok(mut answers) = thread.preview_stream(&connection, port).await else {
        return;
    };
    let (mut reader, mut writer) = socket.into_split();
    let upstream = async {
        let mut buffer = vec![0u8; PREVIEW_CHUNK];
        loop {
            let read = reader.read(&mut buffer).await.map_err(|e| e.to_string())?;
            if read == 0 {
                return Ok::<(), String>(());
            }
            thread.preview_write(&connection, &buffer[..read]).await?;
        }
    };
    let downstream = async {
        while let Some(text) = answers.recv().await {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(text)
                .map_err(|e| e.to_string())?;
            writer.write_all(&bytes).await.map_err(|e| e.to_string())?;
        }
        Ok::<(), String>(())
    };
    tokio::select! {
        _ = upstream => {}
        _ = downstream => {}
    }
}
