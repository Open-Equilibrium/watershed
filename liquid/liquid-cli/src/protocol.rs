use liquid_channel::{
    CLIENT_WAIT, Failure, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Request, Response, usage_line,
};
use std::io::{self, BufRead, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

pub(super) fn usage(text: &str) -> Failure {
    Failure::new("usage", format!("{text}. {}", usage_line()))
}

pub(super) fn failed(error: impl std::fmt::Display) -> Failure {
    Failure::new("failed", error.to_string())
}

pub(super) fn answer(reader: &mut impl BufRead) -> Result<String, Failure> {
    let mut line = String::new();
    reader
        .take(MAX_RESPONSE_BYTES as u64 + 1)
        .read_line(&mut line)
        .map_err(failed)?;
    if line.len() > MAX_RESPONSE_BYTES {
        return Err(too_large("An answer", MAX_RESPONSE_BYTES));
    }
    Ok(line)
}

pub(super) fn read_response(reader: &mut impl BufRead) -> Result<Response, Failure> {
    serde_json::from_str(&answer(reader)?).map_err(|_| failed("Liquid's answer is no JSON."))
}

pub(super) fn send(path: &Path, request: Request) -> Result<UnixStream, Failure> {
    let mut line = serde_json::to_vec(&request).map_err(failed)?;
    if line.len() > MAX_REQUEST_BYTES {
        return Err(too_large("A request", MAX_REQUEST_BYTES));
    }
    line.push(b'\n');
    let mut stream = UnixStream::connect(path).map_err(|error| unreachable(path, &error))?;
    stream.set_read_timeout(Some(CLIENT_WAIT)).map_err(failed)?;
    stream
        .set_write_timeout(Some(CLIENT_WAIT))
        .map_err(failed)?;
    stream.write_all(&line).map_err(failed)?;
    Ok(stream)
}

pub(super) fn too_large(subject: &str, limit: usize) -> Failure {
    Failure::limit(
        "too_large",
        format!("{subject} is at most {limit} bytes."),
        limit,
        None,
    )
}

fn unreachable(path: &Path, error: &io::Error) -> Failure {
    if let Ok(reason) = std::fs::read_to_string(liquid_channel::off_path(path)) {
        return Failure::new("channel_off", reason.trim());
    }
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => Failure::new(
            "not_running",
            "Liquid is not running; open the Workspace in Liquid first.",
        ),
        io::ErrorKind::PermissionDenied => Failure::new(
            "permission_denied",
            format!("liq may not open Liquid's channel: {error}"),
        ),
        _ => failed(error),
    }
}
