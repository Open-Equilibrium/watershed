use crate::{
    AppError, MAX_WORKER_REQUEST_BYTES, MAX_WORKER_RESPONSE_BYTES,
    error::worker,
    protocol::{Request, Response},
};
use confined_worker::{frame, read_frame};
use serde_json::{Value, json};
use std::io::{Read, Write};

pub(crate) struct Channel {
    input: Box<dyn Read>,
    output: Box<dyn Write>,
    failure: Option<AppError>,
}

impl Channel {
    pub(crate) fn new(input: impl Read + 'static, output: impl Write + 'static) -> Self {
        let (input, output) = (Box::new(input), Box::new(output));
        Self {
            input,
            output,
            failure: None,
        }
    }

    pub(crate) fn receive(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        Ok(read_frame(&mut self.input, MAX_WORKER_REQUEST_BYTES)?)
    }

    pub(crate) fn send(&mut self, response: &Response) -> Result<(), AppError> {
        let frame = frame(response, MAX_WORKER_RESPONSE_BYTES)
            .or_else(|error| frame(&Response::Error(error.into()), MAX_WORKER_RESPONSE_BYTES))?;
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
        self.failure = None;
    }

    pub(crate) fn failure(&mut self) -> Option<AppError> {
        self.failure.take()
    }

    pub(crate) fn reply(&mut self, request: &str) -> String {
        let reply = match self.ask(request) {
            Ok(value) => json!({"ok": true, "value": value}),
            Err(error) => {
                let reply = json!({"ok": false, "message": error.message()});
                self.failure.get_or_insert(error);
                reply
            }
        };
        reply.to_string()
    }

    fn ask(&mut self, text: &str) -> Result<Value, AppError> {
        let request: Value = serde_json::from_str(text)
            .map_err(|error| worker(format!("malformed host request: {error}")))?;
        self.write(&frame(
            &Response::Ask { request },
            MAX_WORKER_RESPONSE_BYTES,
        )?)?;
        let answer = self
            .receive()?
            .ok_or_else(|| worker("the host closed the App call"))?;
        match serde_json::from_slice(&answer) {
            Ok(Request::Answer { value }) => Ok(value),
            Ok(Request::Refuse(error)) => Err(error),
            _ => Err(worker("the host sent an unexpected answer")),
        }
    }
}
