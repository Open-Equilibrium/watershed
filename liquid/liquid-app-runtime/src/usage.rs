use crate::{
    AppError, Host, MAX_ACTIONS_PER_CALL, MAX_READ_BYTES_PER_CALL, MAX_READ_ROWS_PER_CALL,
    MAX_VIEW_WATCHES, MAX_WRITE_BYTES_PER_CALL, MAX_WRITES_PER_CALL, error::limit,
    own_time::OwnTime,
};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Watched(BTreeMap<u64, usize>);

impl Watched {
    fn follow(&mut self, request: &Value) -> Result<(), AppError> {
        let slot = request["slot"].as_u64().unwrap_or_default();
        let others = self.0.iter().filter(|(held, _)| **held != slot);
        let (count, held) =
            others.fold((1, 0), |(count, held), (_, more)| (count + 1, held + more));
        if count > MAX_VIEW_WATCHES {
            return Err(limit(format!(
                "App follows more than {MAX_VIEW_WATCHES} queries in one view; read several rows with one query"
            )));
        }
        let bytes = request.to_string().len();
        if held + bytes > MAX_WRITE_BYTES_PER_CALL {
            return Err(limit(format!(
                "App follows queries whose arguments have more than {MAX_WRITE_BYTES_PER_CALL} bytes in one view"
            )));
        }
        self.0.insert(slot, bytes);
        Ok(())
    }
}

#[derive(Default)]
pub struct Usage {
    rows: usize,
    read_bytes: usize,
    writes: usize,
    write_bytes: usize,
    actions: usize,
}

impl Usage {
    pub fn answer(
        &mut self,
        request: &Value,
        watched: &mut Watched,
        host: &mut dyn Host,
        time: &mut OwnTime,
    ) -> Result<Value, AppError> {
        let write = matches!(request["op"].as_str(), Some("insert" | "update" | "remove"));
        if write {
            self.writes += 1;
            self.write_bytes += request.to_string().len();
        }
        let action = request["op"] == "action";
        self.actions += usize::from(action);
        self.check()?;
        if request["op"] == "watch" {
            watched.follow(request)?;
        }
        let value = if write || action {
            time.grant(|| host.request(request))?
        } else {
            host.request(request)?
        };
        if !write {
            self.rows += value["rows"].as_array().map_or(0, Vec::len);
            self.read_bytes += value.to_string().len();
            self.check()?;
        }
        Ok(value)
    }

    fn check(&self) -> Result<(), AppError> {
        if self.actions > MAX_ACTIONS_PER_CALL {
            return Err(limit(format!(
                "App starts more than {MAX_ACTIONS_PER_CALL} actions in one call; \
                 one action can change up to {MAX_WRITES_PER_CALL} rows"
            )));
        }
        let caps = [
            (self.rows, MAX_READ_ROWS_PER_CALL, "reads", "rows"),
            (self.read_bytes, MAX_READ_BYTES_PER_CALL, "reads", "bytes"),
            (self.writes, MAX_WRITES_PER_CALL, "writes", "rows"),
            (
                self.write_bytes,
                MAX_WRITE_BYTES_PER_CALL,
                "writes",
                "bytes",
            ),
        ];
        match caps.into_iter().find(|(used, cap, ..)| used > cap) {
            Some((_, cap, verb, unit)) => Err(limit(format!(
                "App {verb} more than {cap} {unit} in one call"
            ))),
            None => Ok(()),
        }
    }
}
