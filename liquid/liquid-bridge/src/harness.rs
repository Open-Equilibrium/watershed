use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use liquid_core::{Actor, Applied, Error, Mutation, Origin, Request};

use crate::api::replica::{LiquidWorkspace, state_of};
use crate::api::workspace::message;
use crate::keys::Keys;
use crate::threads;

#[derive(Default)]
struct Scratch(Mutex<HashMap<String, [u8; 32]>>);

impl Keys for Scratch {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        Ok(self
            .0
            .lock()
            .map_err(|error| error.to_string())?
            .get(name)
            .copied())
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|error| error.to_string())?
            .insert(name.to_owned(), *key);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|error| error.to_string())?
            .remove(name);
        Ok(())
    }
}

pub struct Host(LiquidWorkspace);

impl Host {
    pub fn open(home: &Path, dir: &Path) -> Result<Self, String> {
        let mut workspace = LiquidWorkspace::open_at(dir, &Scratch::default(), || {
            Err(Error::App("the channel harness has no App runtime".into()))
        })?;
        workspace.serve(&liquid_channel::socket_path_in(home))?;
        Ok(Self(workspace))
    }

    pub fn remember(&self, thread: &str, profile: &str) {
        threads::remember(thread, profile);
    }

    pub fn apply(&self, mutation: Mutation) -> Result<Applied, String> {
        let mut inner = state_of(&self.0.inner)?;
        let actor = Actor::Person(inner.workspace.owner().clone());
        inner
            .workspace
            .apply(Request {
                actor,
                origin: Origin::Ui,
                mutation,
            })
            .map_err(message)
    }
}
