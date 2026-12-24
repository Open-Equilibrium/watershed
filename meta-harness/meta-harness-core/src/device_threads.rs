use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::util::lock;

const FILE: &str = "device-threads.json";
const MOST_HERE: usize = 1000;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Pairing {
    pub client: String,
    pub since_ms: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Calls {
    Device(Pairing),
    Refused,
    Here,
    Freed,
}

impl Calls {
    pub(crate) fn stay_here(&self) -> bool {
        matches!(self, Self::Here | Self::Freed)
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Kept {
    meta: PathBuf,
    #[serde(default)]
    linked: bool,
    threads: BTreeMap<String, Calls>,
    #[serde(default)]
    told: BTreeMap<String, String>,
}

impl Kept {
    fn all_here(&self) -> bool {
        !self.linked && self.threads.values().all(Calls::stay_here)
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

    pub(crate) fn linked(&self) -> Result<(), String> {
        let _alone = lock(&self.starting);
        let mut kept = self.read()?.unwrap_or_default();
        if std::mem::replace(&mut kept.linked, true) {
            return Ok(());
        }
        self.write(kept)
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
            Some(kept) if !kept.all_here() => kept.threads.get(thread).cloned(),
            _ => Some(Calls::Here),
        })
    }

    pub(crate) fn reserve(&self, thread: &str) -> Result<Starting<'_>, String> {
        if !lock(&self.starting).insert(thread.to_owned()) {
            return Err("This thread is being started already.".to_owned());
        }
        Ok(Starting {
            threads: self,
            thread: thread.to_owned(),
            tied: None,
        })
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

    pub(crate) fn free(&self, thread: &str) -> Result<(), String> {
        let _alone = lock(&self.starting);
        let mut kept = self.read()?.unwrap_or_default();
        if kept.threads.contains_key(thread) {
            return Ok(());
        }
        kept.threads.insert(thread.to_owned(), Calls::Freed);
        self.write(kept)
    }

    pub(crate) fn untold(
        &self,
        departed: &HashMap<String, String>,
    ) -> Result<HashSet<String>, String> {
        let _alone = lock(&self.starting);
        let mut kept = self.read()?.unwrap_or_default();
        let before = kept.told.len();
        kept.told
            .retain(|thread, handoff| departed.get(thread) == Some(handoff));
        let mut changed = kept.told.len() != before;
        for (thread, calls) in &mut kept.threads {
            if matches!(calls, Calls::Device(_)) && departed.contains_key(thread) {
                *calls = Calls::Refused;
                changed = true;
            }
        }
        let untold = departed.keys().filter(|thread| {
            !kept.told.contains_key(*thread) && kept.threads.get(*thread) != Some(&Calls::Refused)
        });
        let untold = untold.cloned().collect();
        if changed {
            self.write(kept)?;
        }
        Ok(untold)
    }

    pub(crate) fn told(&self, thread: &str, handoff: &str) -> Result<(), String> {
        let _alone = lock(&self.starting);
        let mut kept = self.read()?.unwrap_or_default();
        kept.told.insert(thread.to_owned(), handoff.to_owned());
        self.write(kept)
    }
}

pub(crate) struct Starting<'a> {
    threads: &'a DeviceThreads,
    thread: String,
    tied: Option<Calls>,
}

impl Starting<'_> {
    pub(crate) fn tie(&mut self, device: Option<Pairing>, exists: bool) -> Result<(), String> {
        let _alone = lock(&self.threads.starting);
        let kept = self.threads.read();
        let device = device.map(Calls::Device);
        let Some(tied) = device else {
            let known = kept.ok().flatten();
            let known = known.and_then(|kept| kept.threads.get(&self.thread).cloned());
            return match known {
                Some(Calls::Device(_)) => Err(OTHER.to_owned()),
                _ => Ok(()),
            };
        };
        let mut kept = kept?.unwrap_or_default();
        match kept.threads.get(&self.thread) {
            Some(known) if *known == tied => return Ok(()),
            None if !exists => {}
            _ => return Err(OTHER.to_owned()),
        }
        kept.threads.insert(self.thread.clone(), tied.clone());
        self.threads.write(kept)?;
        self.tied = Some(tied);
        Ok(())
    }

    pub(crate) fn undo(&mut self) -> Result<(), String> {
        let Some(tied) = self.tied.take() else {
            return Ok(());
        };
        let _alone = lock(&self.threads.starting);
        let mut kept = self.threads.read()?.unwrap_or_default();
        if kept.threads.get(&self.thread) == Some(&tied) {
            kept.threads.remove(&self.thread);
            self.threads.write(kept)?;
        }
        Ok(())
    }
}

const OTHER: &str = "This thread was started elsewhere, so its calls stay as they are.";

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        lock(&self.threads.starting).remove(&self.thread);
    }
}
