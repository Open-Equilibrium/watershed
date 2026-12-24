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
    pub unheard: bool,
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
        let answer = self.line();
        self.unheard |= answer.is_err();
        String::from_utf8(answer?).map_err(failed)
    }

    fn line(&mut self) -> Result<Vec<u8>, Failure> {
        let since = Instant::now();
        let mut line = Vec::new();
        while !line.ends_with(b"\n") {
            let part = self.reader.fill_buf().map_err(silent)?;
            if since.elapsed() >= self.patience {
                return Err(silent(io::ErrorKind::TimedOut.into()));
            }
            if part.is_empty() {
                return Err((self.unanswered)());
            }
            let alive = match line.is_empty() {
                true => part.iter().take_while(|byte| **byte == b' ').count(),
                false => 0,
            };
            let said = &part[alive..];
            let end = said.iter().position(|byte| *byte == b'\n');
            let said = &said[..end.map_or(said.len(), |end| end + 1)];
            if line.len() + said.len() > MAX_RESPONSE_BYTES {
                return Err(too_large("An answer", MAX_RESPONSE_BYTES));
            }
            line.extend_from_slice(said);
            let read = alive + said.len();
            self.reader.consume(read);
        }
        Ok(line)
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
    let sent = connection.writer.write_all(&line);
    match sent.and_then(|()| connection.writer.flush()) {
        Ok(()) => Ok(connection),
        Err(error) => Err(connection
            .response()
            .ok()
            .and_then(|refused| refused.error)
            .unwrap_or_else(|| failed(error))),
    }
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
            unheard: false,
            _ends: None,
        };
        let given_up = connection.answer().unwrap_err().error;
        assert!(given_up.contains("did not answer in time"), "{given_up}");
        assert!(since.elapsed() < Duration::from_secs(5));
    }

    struct Late(&'static [u8]);

    impl Read for Late {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            std::thread::sleep(Duration::from_millis(60));
            self.0.read(into)
        }
    }

    fn answered_by(reader: impl Read + 'static, patience: Duration) -> Connection {
        Connection {
            writer: Box::new(sink()),
            reader: Box::new(BufReader::with_capacity(1, reader)),
            unanswered: || Failure::new("unanswered", "no answer"),
            patience,
            unheard: false,
            _ends: None,
        }
    }

    #[test]
    fn an_answer_after_the_longest_wait_is_too_late() {
        let mut connection = answered_by(Late(b" {}\n"), Duration::from_millis(90));
        let late = connection.answer().unwrap_err().error;
        assert!(late.contains("did not answer in time"), "{late}");
    }

    #[test]
    fn an_import_that_is_not_answered_is_not_waited_for_twice() {
        let patience = Duration::from_millis(100);
        let mut connection = answered_by(repeat(b' '), patience);
        let since = Instant::now();
        let error = crate::imported(&mut connection, &[]).unwrap_err();
        assert!(error.error.contains("did not answer in time"), "{error:?}");
        assert!(since.elapsed() < patience * 2, "{:?}", since.elapsed());
    }

    #[test]
    fn signs_of_life_count_nothing_toward_the_size_of_an_answer() {
        let mut line = vec![b' '; 200];
        line.resize(200 + MAX_RESPONSE_BYTES - 1, b'1');
        line.push(b'\n');
        let mut connection = answered_by(io::empty(), Duration::from_secs(60));
        connection.reader = Box::new(io::Cursor::new(line));
        assert_eq!(connection.answer().unwrap().len(), MAX_RESPONSE_BYTES);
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
            unheard: false,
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
