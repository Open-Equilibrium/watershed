use crate::{AppError, AppSource};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Load {
        entry: String,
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
