use std::future::Future;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};

pub(crate) type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

pub(crate) const TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) const PING: Duration = Duration::from_secs(30);
pub(crate) const IDLE: Duration = Duration::from_secs(90);

pub(crate) fn pings() -> tokio::time::Interval {
    tokio::time::interval_at(tokio::time::Instant::now() + PING, PING)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn echoes(text: &str, secret: &str) -> bool {
    let quoted = serde_json::Value::from(secret).to_string();
    text.contains(secret) || text.contains(&quoted[1..quoted.len() - 1])
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

pub(crate) fn prefix(text: &str, max: usize) -> &str {
    let mut used = 0;
    for (index, character) in text.char_indices() {
        used += character.len_utf16();
        if used > max {
            return &text[..index];
        }
    }
    text
}

pub(crate) fn clamp(text: &str, max: usize) -> String {
    truncated(text, max, "…")
}

pub(crate) fn without_echo(error: String, secrets: &[&str], instead: &str) -> String {
    let echoed = secrets.iter().any(|secret| {
        let quoted = serde_json::json!(secret).to_string();
        error.contains(secret) || error.contains(&quoted[1..quoted.len() - 1])
    });
    if echoed { instead.to_owned() } else { error }
}

pub(crate) const TRUNCATED: &str = "\n… truncated …";

pub(crate) fn truncated(text: &str, max: usize, marker: &str) -> String {
    if units(text) <= max {
        text.to_owned()
    } else {
        format!("{}{marker}", prefix(text, max - units(marker)))
    }
}

pub(crate) fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn rfc3339_millis(text: &str) -> Option<i64> {
    let (clock, rest) = text.split_at_checked(19)?;
    if clock.as_bytes()[10] != b'T' || clock.as_bytes()[17] >= b'6' {
        return None;
    }
    let (fraction, zone) = rest.split_at(rest.find(['Z', '+', '-'])?);
    match zone.as_bytes() {
        b"Z" => (),
        [b'+' | b'-', h, m, b':', _, _] if [*h, *m] < *b"24" => (),
        _ => return None,
    }
    let truncated;
    let text = match fraction.strip_prefix('.') {
        None if fraction.is_empty() => text,
        Some(digits) if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => {
            if digits.len() <= 9 {
                text
            } else {
                truncated = format!("{clock}.{}{zone}", &digits[..3]);
                &truncated
            }
        }
        _ => return None,
    };
    Some(text.parse::<jiff::Timestamp>().ok()?.as_millisecond())
}

pub(crate) fn json_fits(value: &impl serde::Serialize, limit: usize) -> bool {
    measured(value, limit).is_some()
}

pub fn json_size(value: &impl serde::Serialize) -> usize {
    measured(value, usize::MAX).unwrap_or(usize::MAX)
}

fn measured(value: &impl serde::Serialize, limit: usize) -> Option<usize> {
    struct SizeLimit(usize);

    impl std::io::Write for SizeLimit {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or(std::io::ErrorKind::FileTooLarge)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut left = SizeLimit(limit);
    serde_json::to_writer(&mut left, value).ok()?;
    Some(limit - left.0)
}

pub(crate) const PAUSE_MOST: Duration = Duration::from_secs(60);

pub(crate) struct Pause {
    next: Duration,
    most: Duration,
}

impl Default for Pause {
    fn default() -> Self {
        Self::up_to(PAUSE_MOST)
    }
}

impl Pause {
    pub(crate) fn up_to(most: Duration) -> Self {
        let next = Duration::from_secs(1);
        Self { next, most }
    }

    pub(crate) async fn wait(&mut self) {
        let now = self.next;
        self.next = (now * 2).min(self.most);
        tokio::time::sleep(now).await;
    }
}

pub(crate) async fn accept_each<F, Fut>(listener: TcpListener, serve: F)
where
    F: Fn(TcpStream) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((socket, _)) => {
                    let _ = socket.set_nodelay(true);
                    connections.spawn(serve(socket));
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}
