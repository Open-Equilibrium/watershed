use crate::{
    AppError, AppErrorKind, Confinement, DATABASE_OPEN_LIMIT_MS, DATABASE_PAGE_LIMIT_MS,
    MAX_DATABASE_ANSWER_BYTES, MAX_DATABASE_BYTES, MAX_WORKER_REQUEST_BYTES,
    error::{limit, worker},
    host::start,
};
use confined_worker::{Process, frame, frame_bytes};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(crate) const DATABASE_FLAG: &str = "--database";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseTable {
    pub name: String,
    pub rows: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseContents {
    pub tables: Vec<DatabaseTable>,
    pub separate_log: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseRows {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Refusal {
    Unreadable,
    TooManyTables,
    NoSuchTable,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct PageRequest {
    pub table: usize,
    pub page: u64,
}

pub struct DatabaseReader {
    process: Option<Process>,
}

impl DatabaseReader {
    pub fn open(
        program: &Path,
        confinement: Confinement,
        file: &[u8],
    ) -> Result<(Self, DatabaseContents), AppError> {
        if file.len() > MAX_DATABASE_BYTES {
            return Err(limit("This file is too large to preview."));
        }
        let process = start(
            program,
            confinement,
            Some(DATABASE_FLAG),
            MAX_DATABASE_ANSWER_BYTES,
        )?;
        let mut reader = Self {
            process: Some(process),
        };
        let contents = reader.ask(frame_bytes(file), DATABASE_OPEN_LIMIT_MS)?;
        Ok((reader, contents))
    }

    pub fn page(&mut self, table: usize, page: u64) -> Result<DatabaseRows, AppError> {
        let request = frame(&PageRequest { table, page }, MAX_WORKER_REQUEST_BYTES)?;
        self.ask(request, DATABASE_PAGE_LIMIT_MS)
    }

    fn ask<T: DeserializeOwned>(&mut self, request: Vec<u8>, wait_ms: u64) -> Result<T, AppError> {
        let deadline = Instant::now() + Duration::from_millis(wait_ms);
        let answered = self
            .process
            .as_ref()
            .ok_or_else(|| worker("the database reader stopped"))
            .and_then(|process| Ok(process.exchange(request, deadline)?))
            .and_then(|answer| {
                serde_json::from_slice::<Result<T, Refusal>>(&answer)
                    .map_err(|_| worker("the database reader sent an unexpected answer"))
            });
        match answered {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(refusal)) => Err(AppError::new(
                AppErrorKind::Run,
                match refusal {
                    Refusal::Unreadable => "Could not preview this file.",
                    Refusal::TooManyTables => "Database previews are limited to 100 tables.",
                    Refusal::NoSuchTable => "This table is unavailable.",
                },
            )),
            Err(error) => {
                self.process = None;
                Err(match error.kind() {
                    AppErrorKind::Limit => {
                        limit("This file took too long to preview. Close it and try again.")
                    }
                    _ => worker("Could not preview this file."),
                })
            }
        }
    }
}
