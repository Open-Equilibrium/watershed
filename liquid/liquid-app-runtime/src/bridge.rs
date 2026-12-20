use crate::{
    AppError, MAX_READ_BYTES_PER_CALL, MAX_READ_ROWS_PER_CALL, MAX_WORKER_REQUEST_BYTES,
    MAX_WORKER_RESPONSE_BYTES, MAX_WRITE_BYTES_PER_CALL, MAX_WRITES_PER_CALL,
    error::{limit, worker},
    protocol::{Request, Response, frame, read_frame},
};
use serde_json::{Value, json};
use std::io::{Read, Write};

#[derive(Clone, Copy, Default)]
struct Usage {
    rows: usize,
    read_bytes: usize,
    writes: usize,
    write_bytes: usize,
}

pub(crate) struct Channel {
    input: Box<dyn Read>,
    output: Box<dyn Write>,
    usage: Usage,
    failure: Option<AppError>,
}

impl Channel {
    pub(crate) fn new(input: impl Read + 'static, output: impl Write + 'static) -> Self {
        let (input, output) = (Box::new(input), Box::new(output));
        Self {
            input,
            output,
            usage: Usage::default(),
            failure: None,
        }
    }

    pub(crate) fn receive(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        read_frame(&mut self.input, MAX_WORKER_REQUEST_BYTES)
    }

    pub(crate) fn send(&mut self, response: &Response) -> Result<(), AppError> {
        let frame = frame(response, MAX_WORKER_RESPONSE_BYTES)
            .or_else(|error| frame(&Response::Error(error), MAX_WORKER_RESPONSE_BYTES))?;
        self.write(&frame)
    }

    fn write(&mut self, frame: &[u8]) -> Result<(), AppError> {
        let written = self
            .output
            .write_all(frame)
            .and_then(|()| self.output.flush());
        written.map_err(|error| worker(format!("the App channel failed: {error}")))
    }

    pub(crate) fn begin_call(&mut self) {
        self.usage = Usage::default();
        self.failure = None;
    }

    pub(crate) fn failure(&mut self) -> Option<AppError> {
        self.failure.take()
    }

    pub(crate) fn reply(&mut self, request: &str) -> String {
        let reply = match self.ask(request) {
            Ok(value) => json!({"ok": true, "value": value}),
            Err(error) => {
                json!({"ok": false, "message": self.failure.get_or_insert(error).message()})
            }
        };
        reply.to_string()
    }

    fn ask(&mut self, text: &str) -> Result<Value, AppError> {
        let request: Value = serde_json::from_str(text)
            .map_err(|error| worker(format!("malformed host request: {error}")))?;
        let write = matches!(request["op"].as_str(), Some("insert" | "update" | "remove"));
        if write {
            self.usage.writes += 1;
            self.usage.write_bytes += text.len();
        }
        self.within_limits()?;
        self.write(&frame(
            &Response::Ask { request },
            MAX_WORKER_RESPONSE_BYTES,
        )?)?;
        let answer = self
            .receive()?
            .ok_or_else(|| worker("the host closed the App call"))?;
        let value = match serde_json::from_slice(&answer) {
            Ok(Request::Answer { value }) => value,
            Ok(Request::Refuse(error)) => return Err(error),
            _ => return Err(worker("the host sent an unexpected answer")),
        };
        if !write {
            self.usage.rows += value["rows"].as_array().map_or(0, Vec::len);
            self.usage.read_bytes += value.to_string().len();
            self.within_limits()?;
        }
        Ok(value)
    }

    fn within_limits(&self) -> Result<(), AppError> {
        let Usage {
            rows,
            read_bytes,
            writes,
            write_bytes,
        } = self.usage;
        let caps = [
            (rows, MAX_READ_ROWS_PER_CALL, "reads", "rows"),
            (read_bytes, MAX_READ_BYTES_PER_CALL, "reads", "bytes"),
            (writes, MAX_WRITES_PER_CALL, "writes", "rows"),
            (write_bytes, MAX_WRITE_BYTES_PER_CALL, "writes", "bytes"),
        ];
        match caps.into_iter().find(|(used, cap, ..)| used > cap) {
            Some((_, cap, verb, unit)) => Err(limit(format!(
                "App {verb} more than {cap} {unit} in one call"
            ))),
            None => Ok(()),
        }
    }
}
