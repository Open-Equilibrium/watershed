use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use liquid_app_runtime::Confinement;
use liquid_core::{Actor, AppRuntime, Applied, Error, Mutation, Origin, Request};

use crate::api::replica::{LiquidWorkspace, state_of};
use crate::api::workspace::message;
use crate::keys::Keys;
use crate::threads;

fn keychain() -> &'static Mutex<HashMap<String, [u8; 32]>> {
    static KEYS: OnceLock<Mutex<HashMap<String, [u8; 32]>>> = OnceLock::new();
    KEYS.get_or_init(Mutex::default)
}

#[derive(Default)]
struct Scratch;

impl Keys for Scratch {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        Ok(keychain()
            .lock()
            .map_err(|error| error.to_string())?
            .get(name)
            .copied())
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        keychain()
            .lock()
            .map_err(|error| error.to_string())?
            .insert(name.to_owned(), *key);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        keychain()
            .lock()
            .map_err(|error| error.to_string())?
            .remove(name);
        Ok(())
    }
}

fn app_runtime() -> Result<AppRuntime, Error> {
    let exe = std::env::current_exe().map_err(|error| Error::App(error.to_string()))?;
    let program = exe
        .parent()
        .and_then(Path::parent)
        .map(|target| target.join("liquid-app-worker"))
        .ok_or_else(|| Error::App("the test executable has no target folder".into()))?;
    let confinement = if cfg!(target_os = "macos") {
        Confinement::Seatbelt
    } else {
        Confinement::UnconfinedForTests
    };
    Ok(AppRuntime {
        program,
        confinement,
    })
}

pub struct Host {
    workspace: LiquidWorkspace,
    folder: PathBuf,
}

impl Host {
    pub fn open(home: &Path, dir: &Path) -> Result<Self, String> {
        let socket = liquid_channel::socket_path_in(home);
        let mut workspace = LiquidWorkspace::open_at(dir, &Scratch, app_runtime)?;
        workspace.serve(&socket)?;
        Ok(Self {
            workspace,
            folder: threads::folder_of(&socket),
        })
    }

    pub fn remember(&self, thread: &str, profile: &str) {
        threads::remember(&self.folder, thread, profile).expect("the thread is remembered");
    }

    pub fn apply(&self, mutation: Mutation) -> Result<Applied, String> {
        let mut inner = state_of(&self.workspace.inner)?;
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
