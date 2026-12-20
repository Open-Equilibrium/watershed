use std::future::Future;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};

pub(crate) const TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) const PING: Duration = Duration::from_secs(30);
pub(crate) const IDLE: Duration = Duration::from_secs(90);

pub(crate) fn pings() -> tokio::time::Interval {
    tokio::time::interval_at(tokio::time::Instant::now() + PING, PING)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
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
    let bytes = clock.as_bytes();
    if bytes[10] != b'T'
        || bytes[17] >= b'6'
        || !clock.is_ascii()
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let (fraction, zone) = rest.split_at(rest.find(['Z', '+', '-'])?);
    let millis = match fraction.strip_prefix('.') {
        None if fraction.is_empty() => 0,
        Some(digits) if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => digits
            .bytes()
            .chain(std::iter::repeat(b'0'))
            .take(3)
            .fold(0, |n, b| 10 * n + i64::from(b - b'0')),
        _ => return None,
    };
    let offset = match zone.as_bytes() {
        b"Z" => 0,
        [sign @ (b'+' | b'-'), a, b, b':', c, d]
            if [a, b, c, d].into_iter().all(u8::is_ascii_digit) =>
        {
            let hours = (a - b'0') * 10 + (b - b'0');
            let minutes = (c - b'0') * 10 + (d - b'0');
            if hours > 23 || minutes > 59 {
                return None;
            }
            let seconds = i64::from(hours) * 3600 + i64::from(minutes) * 60;
            if *sign == b'-' { -seconds } else { seconds }
        }
        _ => return None,
    };
    let dt = clock.parse::<jiff::civil::DateTime>().ok()?;
    let epoch = jiff::civil::date(1970, 1, 1).at(0, 0, 0, 0);
    Some(dt.duration_since(epoch).as_secs() * 1000 + millis - offset * 1000)
}

pub(crate) fn json_fits(value: &impl serde::Serialize, limit: usize) -> bool {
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
    serde_json::to_writer(SizeLimit(limit), value).is_ok()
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
                    connections.spawn(serve(socket));
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

#[cfg(test)]
pub(crate) async fn until(limit: Duration, poll: Duration, done: impl Fn() -> bool) -> bool {
    tokio::time::timeout(limit, async {
        while !done() {
            tokio::time::sleep(poll).await;
        }
    })
    .await
    .is_ok()
}
