use std::io::{ErrorKind, Result as Written, Write};

use serde::Serialize;
use serde_json::{Map, Value};

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;

pub struct Room {
    what: &'static str,
    most: usize,
    left: usize,
}

impl Room {
    pub fn of(what: &'static str, most: usize) -> Self {
        let left = most;
        Self { what, most, left }
    }

    pub fn for_content() -> Self {
        let what = "All instructions, skills, MCP servers and capability sets";
        Self::of(what, 8 * MIB)
    }

    pub fn for_liquids_skills() -> Self {
        Self::of("Liquid's own skills", 256 * KIB)
    }

    pub fn for_ids() -> Self {
        Self::of("The ids of what a Workspace sent", 512 * KIB)
    }

    pub fn for_proposal() -> Self {
        Self::of("The changes of a proposal", 8 * MIB)
    }

    pub fn take(&mut self, value: &impl Serialize) -> Result<(), String> {
        serde_json::to_writer(&mut *self, value).map_err(|_| {
            let most = match self.most {
                most if most >= MIB => format!("{} MiB", most / MIB),
                most => format!("{} KiB", most / KIB),
            };
            format!("{} hold at most {most} together.", self.what)
        })
    }

    pub fn take_server(&mut self, name: &str, server: &str) -> Result<(), String> {
        match serde_json::from_str(server) {
            Ok(Value::Object(mut fields)) => {
                fields.retain(|_, field| !is_empty(field));
                self.take(&(name, fields))
            }
            _ => self.take(&(name, server)),
        }
    }
}

fn is_empty(field: &Value) -> bool {
    match field {
        Value::Null => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => Map::is_empty(fields),
        _ => false,
    }
}

impl Write for Room {
    fn write(&mut self, bytes: &[u8]) -> Written<usize> {
        let left = self.left.checked_sub(bytes.len());
        self.left = left.ok_or(ErrorKind::FileTooLarge)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> Written<()> {
        Ok(())
    }
}
