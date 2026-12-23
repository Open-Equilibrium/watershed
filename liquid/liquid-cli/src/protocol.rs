use liquid_channel::{
    Failure, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Request, Response, usage_line,
};
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::{local, relayed};

pub(super) struct Connection {
    pub writer: Box<dyn Write>,
    pub reader: Box<dyn BufRead>,
    pub unanswered: fn() -> Failure,
    pub patience: Duration,
    pub _ends: Option<relayed::Ends>,
}

pub(super) fn usage(text: &str) -> Failure {
    Failure::new("usage", format!("{text}. {}", usage_line()))
}

pub(super) fn failed(error: impl std::fmt::Display) -> Failure {
    Failure::new("failed", error.to_string())
}

fn silent(error: io::Error) -> Failure {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => failed(
            "Liquid did not answer in time. It may still be at work: look before you repeat a change, and give a check less data.",
        ),
        _ => failed(error),
    }
}

impl Connection {
    pub(super) fn answer(&mut self) -> Result<String, Failure> {
        let since = Instant::now();
        while self.reader.fill_buf().map_err(silent)?.first() == Some(&b' ') {
            if since.elapsed() >= self.patience {
                return Err(silent(io::ErrorKind::TimedOut.into()));
            }
            self.reader.consume(1);
        }
        let mut line = Vec::new();
        (&mut self.reader)
            .take(MAX_RESPONSE_BYTES as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(silent)?;
        if line.len() > MAX_RESPONSE_BYTES {
            return Err(too_large("An answer", MAX_RESPONSE_BYTES));
        }
        if !line.ends_with(b"\n") {
            return Err((self.unanswered)());
        }
        String::from_utf8(line).map_err(failed)
    }

    pub(super) fn response(&mut self) -> Result<Response, Failure> {
        serde_json::from_str(&self.answer()?).map_err(|_| failed("Liquid's answer is no JSON."))
    }
}

pub(super) fn send(request: Request) -> Result<Connection, Failure> {
    let mut line = serde_json::to_vec(&request).map_err(failed)?;
    if line.len() > MAX_REQUEST_BYTES {
        return Err(too_large("A request", MAX_REQUEST_BYTES));
    }
    line.push(b'\n');
    let mut connection = match relayed::open(&request.thread)? {
        Some(connection) => connection,
        None => local::open()?,
    };
    connection.writer.write_all(&line).map_err(failed)?;
    connection.writer.flush().map_err(failed)?;
    Ok(connection)
}

pub(super) fn copied(
    writer: &mut impl Write,
    file: File,
    disk: &Path,
    bytes: u64,
) -> Result<(), Failure> {
    let io_error = |error: io::Error| failed(format!("{}: {error}", disk.display()));
    let meta = file.metadata().map_err(io_error)?;
    if !meta.is_file()
        || meta.len() != bytes
        || io::copy(&mut file.take(bytes), writer).map_err(io_error)? != bytes
    {
        return Err(failed(format!(
            "{} changed while it was read",
            disk.display()
        )));
    }
    Ok(())
}

pub(super) fn too_large(subject: &str, limit: usize) -> Failure {
    Failure::limit(
        "too_large",
        format!("{subject} is at most {limit} bytes."),
        limit,
        None,
    )
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, repeat, sink};

    use super::*;

    #[test]
    fn an_answer_that_only_ever_goes_on_is_given_up() {
        let since = Instant::now();
        let mut connection = Connection {
            writer: Box::new(sink()),
            reader: Box::new(BufReader::new(repeat(b' '))),
            unanswered: || Failure::new("unanswered", "no answer"),
            patience: Duration::from_millis(100),
            _ends: None,
        };
        let given_up = connection.answer().unwrap_err().error;
        assert!(given_up.contains("did not answer in time"), "{given_up}");
        assert!(since.elapsed() < Duration::from_secs(5));
    }

    #[cfg(unix)]
    #[test]
    fn a_silent_liquid_is_named_as_the_cause() {
        let (ours, _theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let mut connection = Connection {
            writer: Box::new(sink()),
            reader: Box::new(BufReader::new(ours)),
            unanswered: || failed("closed"),
            patience: Duration::from_secs(60),
            _ends: None,
        };
        let error = connection.answer().unwrap_err();
        assert!(
            error.error.contains("did not answer in time"),
            "{}",
            error.error
        );
    }
}
