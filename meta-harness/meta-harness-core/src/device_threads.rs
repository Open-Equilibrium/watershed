use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::util::lock;

const FILE: &str = "device-threads.json";
const MOST_HERE: usize = 1000;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pairing {
    pub client: String,
    pub since_ms: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Calls {
    Device(Pairing),
    Refused,
    Moved,
    Here,
}

#[derive(Serialize, Deserialize, Default)]
struct Kept {
    meta: PathBuf,
    threads: BTreeMap<String, Calls>,
}

impl Kept {
    fn leaves_here(&self) -> bool {
        self.threads.values().any(|calls| *calls != Calls::Here)
    }
}

pub(crate) struct DeviceThreads {
    file: PathBuf,
    meta: PathBuf,
    starting: Mutex<HashSet<String>>,
}

impl DeviceThreads {
    pub(crate) fn new(home: &Path, meta: PathBuf) -> Self {
        Self {
            file: home.join(FILE),
            meta,
            starting: Mutex::default(),
        }
    }

    pub(crate) fn renew(&self) -> Result<(), String> {
        let _alone = lock(&self.starting);
        match self.read()? {
            Some(kept) if kept.meta != self.meta => self.write(kept),
            _ => Ok(()),
        }
    }

    fn read(&self) -> Result<Option<Kept>, String> {
        let unusable = |e: String| format!("Could not read {}: {e}", self.file.display());
        match std::fs::read(&self.file) {
            Ok(text) => serde_json::from_slice(&text)
                .map(Some)
                .map_err(|e| unusable(e.to_string())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(unusable(error.to_string())),
        }
    }

    fn write(&self, mut kept: Kept) -> Result<(), String> {
        kept.meta.clone_from(&self.meta);
        let text = serde_json::to_string(&kept).map_err(|e| e.to_string())?;
        crate::store::write_private(&self.file, &text)
    }

    pub(crate) fn calls(&self, thread: &str) -> Result<Option<Calls>, String> {
        let _alone = lock(&self.starting);
        Ok(match self.read()? {
            Some(kept) if kept.leaves_here() => kept.threads.get(thread).cloned(),
            _ => Some(Calls::Here),
        })
    }

    pub(crate) fn begin(
        &self,
        thread: &str,
        device: Option<Pairing>,
    ) -> Result<Option<Starting<'_>>, String> {
        let Some(device) = device else {
            return Ok(None);
        };
        let mut starting = lock(&self.starting);
        if starting.contains(thread) {
            return Err("This thread is being started already.".to_owned());
        }
        let mut kept = self.read()?.unwrap_or_default();
        let tied = Calls::Device(device);
        let earlier = kept.threads.insert(thread.to_owned(), tied.clone());
        if !matches!(&earlier, None | Some(Calls::Here)) && earlier.as_ref() != Some(&tied) {
            return Err("Another device started this thread.".to_owned());
        }
        self.write(kept)?;
        starting.insert(thread.to_owned());
        Ok(Some(Starting {
            threads: self,
            thread: thread.to_owned(),
            earlier,
        }))
    }

    pub(crate) fn branch(
        &self,
        from: &str,
        thread: &str,
        device: Option<Pairing>,
    ) -> Result<(), String> {
        let _alone = lock(&self.starting);
        let mut kept = self.read()?.unwrap_or_default();
        let tied = device.map(Calls::Device);
        if tied.is_none() || kept.threads.get(from) != tied.as_ref() {
            return Ok(());
        }
        kept.threads
            .extend(tied.map(|tied| (thread.to_owned(), tied)));
        self.write(kept)
    }

    pub(crate) fn settle(&self, thread: &str, calls: Calls) -> Result<Calls, String> {
        let _alone = lock(&self.starting);
        let mut kept = self.read()?.unwrap_or_default();
        if let Some(known) = kept.threads.get(thread) {
            return Ok(known.clone());
        }
        let here = |calls: &Calls| *calls == Calls::Here;
        if here(&calls) && kept.threads.values().filter(|calls| here(calls)).count() >= MOST_HERE {
            kept.threads.retain(|_, calls| !here(calls));
        }
        kept.threads.insert(thread.to_owned(), calls.clone());
        self.write(kept)?;
        Ok(calls)
    }

    pub(crate) fn refuse(&self, thread: &str) -> Result<(), String> {
        self.put(thread, Calls::Refused)
    }

    pub(crate) fn moved(&self, thread: &str) -> Result<(), String> {
        match self.calls(thread)? {
            Some(Calls::Device(_) | Calls::Refused) => self.put(thread, Calls::Moved),
            _ => Ok(()),
        }
    }

    fn put(&self, thread: &str, calls: Calls) -> Result<(), String> {
        let _alone = lock(&self.starting);
        let mut kept = self.read()?.unwrap_or_default();
        kept.threads.insert(thread.to_owned(), calls);
        self.write(kept)
    }
}

pub(crate) struct Starting<'a> {
    threads: &'a DeviceThreads,
    thread: String,
    earlier: Option<Calls>,
}

impl Starting<'_> {
    pub(crate) fn undo(mut self) -> Result<(), String> {
        let _alone = lock(&self.threads.starting);
        let mut kept = self.threads.read()?.unwrap_or_default();
        match self.earlier.take() {
            Some(earlier) => kept.threads.insert(self.thread.clone(), earlier),
            None => kept.threads.remove(&self.thread),
        };
        self.threads.write(kept)
    }
}

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        lock(&self.threads.starting).remove(&self.thread);
    }
}
