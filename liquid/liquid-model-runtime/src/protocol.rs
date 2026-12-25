use serde::{Deserialize, Serialize};

pub const MAX_REQUEST_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 64 * 1024;
pub const MAX_LABELS: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub text: String,
    #[serde(default)]
    pub mark: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Decide {
    pub prompt: Vec<Part>,
    pub options: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Ready { labels: Vec<String> },
    Scores { scores: Vec<f32> },
    TooLong,
    NoGraphics,
    Failed { reason: String },
}
