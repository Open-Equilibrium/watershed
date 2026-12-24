pub(crate) mod flutter;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use liquid_app_runtime::Confinement;
use liquid_core::{
    AgentGrant, AppRuntime, Applied, EntryQuery, Error, Mutation, Permission, ProposalId, Workspace,
};

use crate::api::replica::LiquidWorkspace;
use crate::keys::{KEY_NAME_FILE, Keys};
use crate::message::message;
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
    Ok(app_runtime_at(program))
}

fn app_runtime_at(program: PathBuf) -> AppRuntime {
    let confinement = if cfg!(target_os = "macos") {
        Confinement::Seatbelt
    } else {
        Confinement::UnconfinedForTests
    };
    AppRuntime {
        program,
        confinement,
    }
}

pub fn key(dir: &Path) -> Option<(String, String)> {
    let name = std::fs::read_to_string(dir.join(KEY_NAME_FILE)).ok()?;
    let key = Scratch.read(&name).ok()??;
    Some((name, key.iter().map(|byte| format!("{byte:02x}")).collect()))
}

pub const AGENT_HOST: &str = "desk";

pub struct Host {
    workspace: LiquidWorkspace,
    folder: PathBuf,
}

impl Host {
    pub fn open(home: &Path, dir: &Path) -> Result<Self, String> {
        let socket = liquid_channel::socket_path_in(home);
        let mut workspace = LiquidWorkspace::open_at(dir, &Scratch, app_runtime)
            .map_err(|unopened| unopened.text)?;
        workspace.serve(&socket)?;
        threads::set_host(AGENT_HOST.into());
        Ok(Self {
            workspace,
            folder: threads::folder_of(&socket),
        })
    }

    pub fn remember(&self, thread: &str, profile: &str) {
        threads::remember(&self.folder, thread, profile).expect("the thread is remembered");
    }

    pub fn apply(&self, mutation: Mutation) -> Result<Applied, String> {
        self.workspace.done(mutation)
    }

    pub fn grants(&self) -> Result<Vec<AgentGrant>, String> {
        self.workspace.ask(Workspace::agent_grants)
    }

    pub fn titles(&self) -> Result<Vec<String>, String> {
        let query = EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: 200,
        };
        let entries = self.workspace.ask(|core| core.entries(&query))?.entries;
        Ok(entries.into_iter().map(|entry| entry.title).collect())
    }

    pub fn decide(&self, proposal: &str, allow: bool) -> Result<Applied, String> {
        let id = ProposalId::parse(proposal).ok_or("no Proposal has that id")?;
        let decided = self.workspace.change(|core, owner| match allow {
            true => core.approve(owner, &Permission::Owner, &id),
            false => core.deny(owner, &Permission::Owner, &id),
        });
        decided.map_err(message)
    }
}
