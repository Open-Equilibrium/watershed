use liquid_channel::{
    Failure, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Request, Response, usage_line,
};
use std::io::{BufRead, Read, Write};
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

impl Connection {
    pub(super) fn answer(&mut self) -> Result<String, Failure> {
        let since = Instant::now();
        while self.reader.fill_buf().map_err(failed)?.first() == Some(&b' ') {
            if since.elapsed() >= self.patience {
                return Err((self.unanswered)());
            }
            self.reader.consume(1);
        }
        let mut line = Vec::new();
        (&mut self.reader)
            .take(MAX_RESPONSE_BYTES as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(failed)?;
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
    use std::io::{BufReader, repeat};

    use super::*;

    #[test]
    fn an_answer_that_only_ever_goes_on_is_given_up() {
        let since = Instant::now();
        let mut connection = Connection {
            writer: Box::new(Vec::new()),
            reader: Box::new(BufReader::new(repeat(b' '))),
            unanswered: || Failure::new("unanswered", "no answer"),
            patience: Duration::from_millis(100),
            _ends: None,
        };
        assert_eq!(connection.answer().unwrap_err().code, "unanswered");
        assert!(since.elapsed() < Duration::from_secs(5));
    }
}
