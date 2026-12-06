use crate::AppErrorKind;
#[cfg(feature = "worker")]
use crate::{AppError, MAX_WORKER_RESPONSE_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "worker")]
use std::io::Write;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Load {
        entry: String,
        files: BTreeMap<String, String>,
    },
    Call {
        export: String,
        args: Vec<Value>,
    },
    Answer {
        value: Value,
    },
    Refuse {
        kind: AppErrorKind,
        message: String,
    },
    OpenView {
        view: u64,
    },
    ViewEvent {
        view: u64,
        handler: u64,
        value: Value,
    },
    ViewPush {
        view: u64,
        slot: u64,
        value: Value,
    },
    ViewFail {
        view: u64,
        slot: u64,
        message: String,
    },
    CloseView {
        view: u64,
    },
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Loaded {
        rebuilt: usize,
        #[serde(default, skip_serializing_if = "Value::is_null")]
        declaration: Value,
    },
    Value {
        value: Value,
    },
    Rendered {
        tree: Value,
    },
    Error {
        kind: AppErrorKind,
        message: String,
    },
    Ask {
        request: Value,
    },
}

impl Response {
    #[cfg(feature = "worker")]
    pub fn error(error: AppError) -> Self {
        Self::Error {
            kind: error.kind(),
            message: error.message().to_owned(),
        }
    }
}

#[cfg(feature = "worker")]
pub fn write_frame(output: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    let len = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "message too large"))?;
    output.write_all(&len.to_be_bytes())?;
    output.write_all(payload)?;
    output.flush()
}

pub fn read_frame(input: &mut impl Read, max: usize) -> io::Result<Option<Vec<u8>>> {
    let mut header = [0; 4];
    match input.read_exact(&mut header) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let len = u32::from_be_bytes(header) as usize;
    if len > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("message of {len} bytes exceeds the limit of {max} bytes"),
        ));
    }
    let mut payload = vec![0; len];
    input.read_exact(&mut payload)?;
    Ok(Some(payload))
}

#[cfg(feature = "worker")]
pub fn send(output: &mut impl Write, response: &Response) -> io::Result<()> {
    let mut payload = serde_json::to_vec(response)?;
    if payload.len() > MAX_WORKER_RESPONSE_BYTES {
        payload = serde_json::to_vec(&Response::Error {
            kind: AppErrorKind::Limit,
            message: format!(
                "result exceeds the message limit of {MAX_WORKER_RESPONSE_BYTES} bytes"
            ),
        })?;
    }
    write_frame(output, &payload)
}
