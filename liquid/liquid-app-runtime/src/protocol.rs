use crate::{
    AppError, AppSource,
    error::{too_big, worker},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Load {
        entry: String,
        #[serde(default)]
        page: bool,
        #[serde(flatten)]
        app: AppSource,
    },
    Call {
        export: String,
        args: Vec<Value>,
    },
    Answer {
        value: Value,
    },
    Refuse(AppError),
    OpenView {
        view: u64,
        #[serde(default)]
        failed: Option<String>,
        #[serde(default)]
        page: bool,
    },
    Render {
        view: u64,
        method: String,
        args: Value,
    },
    Review {
        view: u64,
        files: BTreeMap<String, String>,
    },
    CloseView {
        view: u64,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Loaded {
        declaration: Value,
        notes: Vec<String>,
    },
    Value {
        value: Value,
    },
    Error(AppError),
    Ended(AppError),
    Ask {
        request: Value,
    },
}

pub fn frame(message: &impl Serialize, max: usize) -> Result<Vec<u8>, AppError> {
    let payload = serde_json::to_vec(message).expect("a protocol message serializes");
    if payload.len() > max {
        return Err(too_big(max));
    }
    Ok(frame_bytes(&payload))
}

pub fn frame_bytes(payload: &[u8]) -> Vec<u8> {
    let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
    frame.extend(payload);
    frame
}

pub fn read_frame(input: &mut impl Read, max: usize) -> Result<Option<Vec<u8>>, AppError> {
    let failed = |error: io::Error| worker(format!("the App channel failed: {error}"));
    let mut header = [0; 4];
    match input.read_exact(&mut header) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        outcome => outcome.map_err(failed)?,
    }
    let len = u32::from_be_bytes(header) as usize;
    if len > max {
        return Err(too_big(max));
    }
    let mut payload = vec![0; len];
    input.read_exact(&mut payload).map_err(failed)?;
    Ok(Some(payload))
}
