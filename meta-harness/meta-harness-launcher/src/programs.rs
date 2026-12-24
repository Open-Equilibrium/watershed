use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::files::{
    BUNDLE_INFO, Step, create_folders, entries, remove_tree, there, unless_missing, write_durably,
};
use crate::installation::{Held, LOCK, STATE};

const PROGRAMS: [&str; 2] = ["liq", "meta"];
const LAUNCHER: &str = "launcher";
const NEW_LAUNCHER: &str = "launcher.new";
const NEXT_PROGRAM: &str = ".program";
const TRIES: u32 = 60;
const WAIT: Duration = Duration::from_millis(500);

impl Held {
    pub(crate) fn check_programs(&self) -> Result<(), String> {
        for program in PROGRAMS.map(|name| self.installation.beside_launcher(name)) {
            if !self.owns(&program)? {
                return Err(format!(
                    "Meta-Harness did not install {}, so nothing was changed. Move it elsewhere \
                     or pass another --prefix.",
                    program.display()
                ));
            }
        }
        Ok(())
    }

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

    pub(crate) fn place_programs(&self, launcher: &Path) -> Result<(), String> {
        let new = self.installation.versions().join(NEW_LAUNCHER);
        if read_program(&new)?.is_some() {
            self.renew_programs(&new)?;
        }
        std::fs::read(launcher)
            .and_then(|bytes| write_durably(&new, &bytes))
            .map_err(|e| could_not_install(&new, &e))?;
        self.renew_programs(&new)
    }

    fn renew_programs(&self, new: &Path) -> Result<(), String> {
        for name in PROGRAMS {
            let program = self.installation.beside_launcher(name);
            self.renew(new, &program)
                .map_err(|e| could_not_install(&program, &e))?;
        }
        let versions = self.installation.versions();
        Step::Rename {
            from: new,
            to: &versions.join(LAUNCHER),
        }
        .take()
        .and_then(|()| Step::Commit(&versions).take())
        .map_err(|e| could_not_install(new, &e))
    }

    fn renew(&self, noted: &Path, program: &Path) -> io::Result<()> {
        if runs_for_all(program) && std::fs::read(program)? == std::fs::read(noted)? {
            return Ok(());
        }
        let folder = program.parent().unwrap_or(program);
        create_folders(folder)?;
        let next = self.installation.versions().join(NEXT_PROGRAM);
        Step::Copy {
            from: noted,
            to: &next,
        }
        .take()?;
        make_program(&next)?;
        Step::Flush(&next).take()?;
        let mut tries = 1;
        while let Err(error) = (Step::Rename {
            from: &next,
            to: program,
        })
        .take()
        {
            if tries == TRIES || !is_in_use(&error) {
                return Err(error);
            }
            tries += 1;
            std::thread::sleep(WAIT);
        }
        Step::Flush(folder).take()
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
        remove_ours("liq")?;
        remove(&versions.join(STATE))?;
        for folder in self.placed().map_err(|e| could_not_remove(&versions, &e))? {
            remove_tree(&folder, BUNDLE_INFO).map_err(|e| could_not_remove(&folder, &e))?;
        }
        remove_ours("meta")?;
        for file in [
            NEXT_PROGRAM,
            "state.next",
            "launcher.next",
            NEW_LAUNCHER,
            LAUNCHER,
        ] {
            remove(&versions.join(file))?;
        }
        if cfg!(windows) {
            drop(self.lock);
            let _ = remove(&versions.join(LOCK));
        } else {
            remove(&versions.join(LOCK))?;
        }
        for entry in entries(&versions).unwrap_or_default() {
            stay.push(entry.path());
        }
        let prefix = self.installation.prefix();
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

fn is_in_use(error: &io::Error) -> bool {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    let code = error.raw_os_error();
    cfg!(windows) && matches!(code, Some(ACCESS_DENIED | SHARING_VIOLATION))
}

fn could_not_install(path: &Path, error: &io::Error) -> String {
    let held = if cfg!(windows) {
        " Close every program that uses it and install again."
    } else {
        ""
    };
    format!("Could not install {}: {error}.{held}", path.display())
}

fn could_not_remove(path: &Path, error: &io::Error) -> String {
    format!("Could not remove {}: {error}", path.display())
}

#[cfg(unix)]
fn runs_for_all(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.symlink_metadata()
        .is_ok_and(|there| there.is_file() && there.permissions().mode() & 0o111 == 0o111)
}

#[cfg(not(unix))]
fn runs_for_all(path: &Path) -> bool {
    path.is_file()
}

#[cfg(unix)]
fn make_program(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_program(_path: &Path) -> io::Result<()> {
    Ok(())
}
