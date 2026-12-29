use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromVersion {
    Prepared,
    Ready,
    Failed {
        reason: String,
    },
    Update {
        to: String,
        home: PathBuf,
        databases: Vec<PathBuf>,
    },
    Back {
        home: PathBuf,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToVersion {
    Open,
    Refused {
        reason: String,
    },
    #[serde(other)]
    Unknown,
}
