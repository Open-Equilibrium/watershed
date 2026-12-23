use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppErrorKind {
    Build,
    Run,
    Limit,
    Worker,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppError {
    kind: AppErrorKind,
    message: String,
}

impl AppError {
    pub fn new(kind: AppErrorKind, message: impl Into<String>) -> Self {
        let message = message.into();
        Self { kind, message }
    }

    pub fn kind(&self) -> AppErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AppError {}

#[cfg(feature = "worker")]
pub(crate) fn build(message: impl Into<String>) -> AppError {
    AppError::new(AppErrorKind::Build, message)
}

pub(crate) fn run(message: impl Into<String>) -> AppError {
    AppError::new(AppErrorKind::Run, message)
}

pub(crate) fn limit(message: impl Into<String>) -> AppError {
    AppError::new(AppErrorKind::Limit, message)
}

pub(crate) fn worker(message: impl Into<String>) -> AppError {
    AppError::new(AppErrorKind::Worker, message)
}

pub(crate) fn too_big(max: usize) -> AppError {
    limit(format!("a message exceeds the limit of {max} bytes"))
}
