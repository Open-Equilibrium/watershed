use std::io;
use std::path::{Path, PathBuf};

mod publication;

use crate::files::{Step, entries, there, unless_missing};
use crate::installation::{Held, Installation, LOCK, STATE};
pub(crate) use publication::{Checked, could_not_install};

const PROGRAMS: [&str; 2] = ["liq", "meta"];
const LAUNCHER: &str = "launcher";
const NEW_LAUNCHER: &str = "launcher.new";
const NEXT_PROGRAM: &str = ".program";
const TEMPORARY: [&str; 3] = [NEXT_PROGRAM, "state.next", "launcher.next"];

#[derive(PartialEq)]
pub struct TaskPrograms {
    launcher: Vec<u8>,
    selected: Vec<u8>,
}

impl Installation {
    pub fn task_programs(&self) -> Result<TaskPrograms, String> {
        let versions = self.versions();
        let launcher = self.launcher();
        let liq = self.beside_launcher("liq");
        let refused = || {
            format!(
                "The installation in {} that the login task starts is incomplete, so nothing was \
                 stopped. Delete the task Meta-Harness in Task Scheduler, then install again.",
                self.prefix().display()
            )
        };
        if !is_free(&versions.join(NEW_LAUNCHER))? {
            return Err(refused());
        }
        let state = self.state()?.ok_or_else(refused)?;
        let executable = |path: &Path| {
            read_program(path)?
                .filter(|_| crate::is_program(path))
                .ok_or_else(|| format!("{} cannot run.", path.display()))
        };
        let launcher = executable(&launcher)?;
        if executable(&liq)? != launcher
            || read_program(&versions.join(LAUNCHER))?.as_ref() != Some(&launcher)
        {
            return Err(refused());
        }
        Ok(TaskPrograms {
            launcher,
            selected: executable(&self.program(&state.current, "meta")?)?,
        })
    }
}

impl Held {
    pub fn check_removal(&self) -> Result<(), String> {
        self.installation.settled()?;
        for name in PROGRAMS {
            self.owns(&self.installation.beside_launcher(name))?;
        }
        Ok(())
    }

    fn owns(&self, path: &Path) -> Result<bool, String> {
        let Some(program) = read_program(path)? else {
            return is_free(path);
        };
        for noted in [LAUNCHER, NEW_LAUNCHER] {
            let noted = self.installation.versions().join(noted);
            if read_program(&noted)?.is_some_and(|ours| ours == program) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn discard_empty_prefix(self) {
        if let Ok(installation) = self.release_lock() {
            let _ = Step::RemoveFolder(&installation.versions()).take();
            let _ = Step::RemoveFolder(installation.prefix()).take();
        }
    }

    fn release_lock(self) -> Result<crate::Installation, String> {
        let path = self.installation.versions().join(LOCK);
        if cfg!(windows) {
            drop(self.lock);
            let _ = remove(&path);
        } else {
            remove(&path)?;
        }
        Ok(self.installation)
    }

    pub fn remove(self) -> Result<Vec<PathBuf>, String> {
        let versions = self.installation.versions();
        let mut stay = Vec::new();
        let mut remove_ours = |name| {
            let program = self.installation.beside_launcher(name);
            if self.owns(&program)? {
                return remove(&program);
            }
            stay.push(program);
            Ok(())
        };
        let current = self.installation.settled()?.current;
        let folders = self
            .placed(true)
            .map_err(|e| could_not_remove(&versions, &e))?;
        let retire = |folder: &Path| {
            self.retire(folder)
                .map_err(|e| could_not_remove(folder, &e))
        };
        remove_ours("liq")?;
        let mut selected = None;
        for folder in folders {
            if folder.file_name() == Some(current.as_ref()) {
                selected = Some(folder);
            } else {
                retire(&folder)?;
            }
        }
        remove(&versions.join(STATE))?;
        if let Some(folder) = selected {
            Step::Commit(&versions)
                .take()
                .map_err(|e| could_not_remove(&versions, &e))?;
            retire(&folder)?;
        }
        remove_ours("meta")?;
        for file in TEMPORARY.into_iter().chain([NEW_LAUNCHER, LAUNCHER]) {
            remove(&versions.join(file))?;
        }
        let installation = self.release_lock()?;
        for entry in entries(&versions).unwrap_or_default() {
            stay.push(entry.path());
        }
        let prefix = installation.prefix();
        for folder in [&versions, &prefix.join("bin"), prefix] {
            let _ = Step::RemoveFolder(folder).take();
        }
        Ok(stay)
    }
}

fn read_program(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let read = || match there(path)? {
        Some(there) if there.is_file() => std::fs::read(path).map(Some),
        _ => Ok(None),
    };
    read().map_err(|e| {
        format!(
            "Could not read {}: {e}. Nothing was changed.",
            path.display()
        )
    })
}

fn is_free(path: &Path) -> Result<bool, String> {
    let there = there(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    Ok(there.is_none())
}

fn remove(file: &Path) -> Result<(), String> {
    unless_missing(Step::RemoveFile(file).take()).map_err(|e| could_not_remove(file, &e))
}

fn could_not_remove(path: &Path, error: &io::Error) -> String {
    format!("Could not remove {}: {error}", path.display())
}
