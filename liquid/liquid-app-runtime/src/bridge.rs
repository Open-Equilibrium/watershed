use crate::{
    AppError, AppErrorKind, MAX_READ_BYTES_PER_CALL, MAX_READ_ROWS_PER_CALL,
    MAX_WORKER_REQUEST_BYTES, MAX_WORKER_RESPONSE_BYTES, MAX_WRITE_BYTES_PER_CALL,
    MAX_WRITES_PER_CALL,
    protocol::{self, Request, Response},
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{self, Read, Write},
};

#[derive(Default)]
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
    refusal: Option<AppError>,
}

impl Channel {
    pub(crate) fn new(input: impl Read + 'static, output: impl Write + 'static) -> Self {
        Self {
            input: Box::new(input),
            output: Box::new(output),
            usage: Usage::default(),
            refusal: None,
        }
    }

    pub(crate) fn read_request(&mut self) -> io::Result<Option<Vec<u8>>> {
        protocol::read_frame(&mut self.input, MAX_WORKER_REQUEST_BYTES)
    }

    pub(crate) fn send(&mut self, response: &Response) -> io::Result<()> {
        protocol::send(&mut self.output, response)
    }

    pub(crate) fn begin_call(&mut self) {
        self.usage = Usage::default();
        self.refusal = None;
    }

    pub(crate) fn take_refusal(&mut self) -> Option<AppError> {
        self.refusal.take()
    }

    fn ask(&mut self, text: &str) -> Result<Value, AppError> {
        let outcome = self.exchange(text);
        if let Err(error) = &outcome {
            self.refusal.get_or_insert_with(|| error.clone());
        }
        outcome
    }

    fn exchange(&mut self, text: &str) -> Result<Value, AppError> {
        let request: Value = serde_json::from_str(text).map_err(|error| {
            AppError::new(
                AppErrorKind::Worker,
                format!("malformed host request: {error}"),
            )
        })?;
        let write = matches!(
            request.get("op").and_then(Value::as_str),
            Some("insert" | "update" | "remove")
        );
        if !write && let Some(error) = self.read_limit() {
            return Err(error);
        }
        if write {
            self.usage.writes += 1;
            self.usage.write_bytes += text.len();
            if self.usage.writes > MAX_WRITES_PER_CALL {
                return Err(limit(format!(
                    "App writes more than {MAX_WRITES_PER_CALL} rows in one call"
                )));
            }
            if self.usage.write_bytes > MAX_WRITE_BYTES_PER_CALL {
                return Err(limit(format!(
                    "App writes more than {MAX_WRITE_BYTES_PER_CALL} bytes in one call"
                )));
            }
        }
        let frame = serde_json::to_vec(&Response::Ask { request }).map_err(|error| {
            AppError::new(
                AppErrorKind::Worker,
                format!("the host request does not serialize: {error}"),
            )
        })?;
        if frame.len() > MAX_WORKER_RESPONSE_BYTES {
            return Err(limit(format!(
                "request exceeds the message limit of {MAX_WORKER_RESPONSE_BYTES} bytes"
            )));
        }
        protocol::write_frame(&mut self.output, &frame).map_err(channel_error)?;
        let payload = protocol::read_frame(&mut self.input, MAX_WORKER_REQUEST_BYTES)
            .map_err(channel_error)?
            .ok_or_else(|| AppError::new(AppErrorKind::Worker, "the host closed the App call"))?;
        match serde_json::from_slice::<Request>(&payload) {
            Ok(Request::Answer { value }) => {
                if !write {
                    self.count_read(&value)?;
                }
                Ok(value)
            }
            Ok(Request::Refuse { kind, message }) => Err(AppError::new(kind, message)),
            _ => Err(AppError::new(
                AppErrorKind::Worker,
                "the host sent an unexpected answer",
            )),
        }
    }

    fn count_read(&mut self, value: &Value) -> Result<(), AppError> {
        self.usage.rows += value
            .get("rows")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        self.usage.read_bytes += value.to_string().len();
        self.read_limit().map_or(Ok(()), Err)
    }

    fn read_limit(&self) -> Option<AppError> {
        if self.usage.rows > MAX_READ_ROWS_PER_CALL {
            return Some(limit(format!(
                "App reads more than {MAX_READ_ROWS_PER_CALL} rows in one call"
            )));
        }
        if self.usage.read_bytes > MAX_READ_BYTES_PER_CALL {
            return Some(limit(format!(
                "App reads more than {MAX_READ_BYTES_PER_CALL} bytes in one call"
            )));
        }
        None
    }
}

pub(crate) fn reply(channel: &RefCell<Channel>, request: String) -> String {
    match channel.borrow_mut().ask(&request) {
        Ok(value) => json!({"ok": true, "value": value}).to_string(),
        Err(error) => json!({"ok": false, "message": error.message()}).to_string(),
    }
}

fn limit(message: String) -> AppError {
    AppError::new(AppErrorKind::Limit, message)
}

fn channel_error(error: io::Error) -> AppError {
    if error.kind() == io::ErrorKind::InvalidData {
        limit(format!(
            "the host answer exceeds the message limit of {MAX_WORKER_REQUEST_BYTES} bytes"
        ))
    } else {
        AppError::new(
            AppErrorKind::Worker,
            format!("the host channel failed: {error}"),
        )
    }
}
