use std::io;
use std::path::Path;

use super::{
    LAUNCHER, NEW_LAUNCHER, NEXT_PROGRAM, PROGRAMS, TEMPORARY, could_not_remove, read_program,
    remove,
};
use crate::files::{Step, create_folders, rename_durably, unless_missing, write_record};
use crate::installation::{Held, Installation, STATE, State};

impl Held {
    pub(crate) fn check_programs(&self) -> Result<Checked, String> {
        let (before, state) = self.installation.settled_file()?;
        let versions = self.installation.versions();
        let checked = Checked {
            before,
            state,
            owner: read_program(&versions.join(LAUNCHER))?,
            pending: read_program(&versions.join(NEW_LAUNCHER))?,
        };
        for program in PROGRAMS.map(|name| self.installation.beside_launcher(name)) {
            if !self.owns(&program)? {
                return Err(format!(
                    "Meta-Harness did not install {}, so nothing was changed. Move it elsewhere \
                     or pass another --prefix.",
                    program.display()
                ));
            }
        }
        Ok(checked)
    }
}

pub(crate) struct Checked {
    pub(crate) before: State,
    state: Option<Vec<u8>>,
    pub(crate) owner: Option<Vec<u8>>,
    pending: Option<Vec<u8>>,
}

impl Checked {
    pub(crate) fn finish_interrupted(&self, installation: &Installation) -> Result<bool, String> {
        let interrupted = self.state.is_some() && self.pending.is_some();
        if interrupted {
            self.recover(installation)?;
        }
        Ok(interrupted)
    }

    fn recover(&self, installation: &Installation) -> Result<Option<&[u8]>, String> {
        let owner = self.owner.as_deref();
        for path in TEMPORARY.map(|name| installation.versions().join(name)) {
            if path.is_file() {
                remove(&path)?;
            }
        }
        let Some(pending) = self.pending.as_deref() else {
            return Ok(owner);
        };
        if owner.is_some() && read_program(&installation.launcher())?.as_deref() != Some(pending) {
            restore_programs(installation, owner)?;
            return Ok(owner);
        }
        renew_programs(installation, NEW_LAUNCHER, pending)?;
        own_programs(installation)?;
        Ok(Some(pending))
    }

    pub(crate) fn place_programs(
        &self,
        installation: &Installation,
        incoming: &[u8],
        selection: &State,
    ) -> Result<(), String> {
        let owner = self.recover(installation)?;
        let publish = || {
            let selection = serde_json::to_vec(selection).map_err(|e| e.to_string())?;
            write(installation, NEW_LAUNCHER, incoming)?;
            renew_programs(installation, NEW_LAUNCHER, incoming)?;
            write(installation, STATE, &selection)?;
            own_programs(installation)
        };
        publish().map_err(|error: String| match self.restore(installation, owner) {
            Ok(()) => error,
            Err(failure) => format!("{error}. Could not restore the launchers: {failure}"),
        })
    }

    fn restore(&self, installation: &Installation, owner: Option<&[u8]>) -> Result<(), String> {
        let versions = installation.versions();
        let launcher = versions.join(LAUNCHER);
        if read_program(&launcher)?.as_deref() != owner {
            let new = versions.join(NEW_LAUNCHER);
            rename_durably(&launcher, &new).map_err(|e| could_not_install(&new, &e))?;
            if let Some(owner) = owner {
                write(installation, LAUNCHER, owner)?;
            }
        }
        let state = versions.join(STATE);
        if read_program(&state)? != self.state {
            match &self.state {
                Some(state) => write(installation, STATE, state)?,
                None => remove(&state)?,
            }
        }
        restore_programs(installation, owner)
    }
}

fn write(installation: &Installation, name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = installation.versions().join(name);
    write_record(&path, bytes).map_err(|e| could_not_install(&path, &e))
}

fn own_programs(installation: &Installation) -> Result<(), String> {
    let new = installation.versions().join(NEW_LAUNCHER);
    rename_durably(&new, &new.with_file_name(LAUNCHER)).map_err(|e| could_not_install(&new, &e))
}

fn restore_programs(installation: &Installation, owner: Option<&[u8]>) -> Result<(), String> {
    let versions = installation.versions();
    if let Some(owner) = owner {
        renew_programs(installation, LAUNCHER, owner)?;
    } else {
        for name in PROGRAMS {
            remove(&installation.beside_launcher(name))?;
        }
        let bin = installation.prefix().join("bin");
        unless_missing(Step::Flush(&bin).take()).map_err(|e| could_not_remove(&bin, &e))?;
    }
    remove(&versions.join(NEW_LAUNCHER))?;
    Step::Commit(&versions)
        .take()
        .map_err(|e| could_not_install(&versions, &e))
}

fn renew_programs(installation: &Installation, noted: &str, bytes: &[u8]) -> Result<(), String> {
    let noted = installation.versions().join(noted);
    for program in PROGRAMS.map(|name| installation.beside_launcher(name)) {
        renew(&noted, &program, bytes).map_err(|e| could_not_install(&program, &e))?;
    }
    Ok(())
}

fn renew(noted: &Path, program: &Path, bytes: &[u8]) -> io::Result<()> {
    if runs_for_all(program) && std::fs::read(program)? == bytes {
        return Ok(());
    }
    let folder = program.parent().unwrap_or(program);
    create_folders(folder)?;
    let next = noted.with_file_name(NEXT_PROGRAM);
    Step::Copy {
        from: noted,
        to: &next,
    }
    .take()?;
    make_program(&next)?;
    Step::Flush(&next).take()?;
    Step::Rename {
        from: &next,
        to: program,
    }
    .take()?;
    Step::Flush(folder).take()
}

pub(crate) fn could_not_install(path: &Path, error: &io::Error) -> String {
    let held = if cfg!(windows) {
        " Close every program that uses it and install again."
    } else {
        ""
    };
    format!("Could not install {}: {error}.{held}", path.display())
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
