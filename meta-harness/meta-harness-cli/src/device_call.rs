use std::path::Path;
use std::time::Duration;

use meta_harness_core::{CONNECTION_FILE, DeviceCallRefusal, DeviceLine, default_home};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

pub const COMMAND: &str = "device-call";

const IDLE: Duration = Duration::from_secs(30);
const PART: usize = 64 * 1024;
const LOST: &str = "The call to the device ended without an answer.";

pub fn run(thread: &str) -> ! {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the runtime starts");
    let ended = runtime.block_on(relay(thread, tokio::io::stdin(), tokio::io::stdout()));
    if let Err(error) = &ended {
        eprintln!("meta: {error}");
    }
    std::process::exit(i32::from(ended.is_err()))
}

async fn relay(
    thread: &str,
    program: impl AsyncRead + Unpin,
    mut out: impl AsyncWrite + Unpin,
) -> Result<(), String> {
    let (state, line) = match open(thread).await {
        Ok(Ok(line)) => (json!({"state": "open"}), Some(line)),
        Ok(Err(refusal)) => (json!({"state": refusal}), None),
        Err(error) => (json!({"state": "failed", "error": error}), None),
    };
    say(&mut out, &state).await?;
    match line {
        Some(line) => pass(line, program, out).await,
        None => Ok(()),
    }
}

async fn open(thread: &str) -> Result<Result<DeviceLine, DeviceCallRefusal>, String> {
    let home = default_home()?;
    if !Path::new(&home).join(CONNECTION_FILE).exists() {
        return Ok(Err(DeviceCallRefusal::NotPassed));
    }
    crate::connect(&home).await?.call_device(thread).await
}

async fn say(out: &mut (impl AsyncWrite + Unpin), state: &Value) -> Result<(), String> {
    let line = format!("{state}\n");
    out.write_all(line.as_bytes()).await.map_err(gone)?;
    out.flush().await.map_err(gone)
}

fn gone(error: std::io::Error) -> String {
    format!("The program that called left: {error}")
}

async fn pass(
    mut line: DeviceLine,
    mut program: impl AsyncRead + Unpin,
    mut out: impl AsyncWrite + Unpin,
) -> Result<(), String> {
    let writer = line.writer();
    let (moved, mut idle) = tokio::sync::watch::channel(());
    let asks = async {
        let mut part = vec![0; PART];
        loop {
            let read = program.read(&mut part).await.map_err(gone)?;
            if read == 0 {
                return std::future::pending().await;
            }
            if writer.write(&part[..read]).await.is_err() {
                return std::future::pending().await;
            }
            moved.send_replace(());
        }
    };
    let answers = async {
        while let Some(bytes) = line.read().await? {
            out.write_all(&bytes).await.map_err(gone)?;
            out.flush().await.map_err(gone)?;
            moved.send_replace(());
        }
        Ok(())
    };
    let silence = async { while tokio::time::timeout(IDLE, idle.changed()).await.is_ok() {} };
    tokio::select! {
        ended = asks => ended,
        ended = answers => ended,
        () = silence => Err(LOST.to_owned()),
    }
}
