use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{
    LAUNCHER, NEW_LAUNCHER, NEXT_PROGRAM, PROGRAMS, TEMPORARY, could_not_remove, is_free,
    read_program, remove,
};
use crate::files::{Step, create_folders, rename_durably, unless_missing, write_durably};
use crate::installation::{Held, Installation, STATE, State};

const TRIES: u32 = 60;
const WAIT: Duration = Duration::from_millis(500);

impl Held {
    pub(crate) fn check_programs(&self) -> Result<Checked, String> {
        let (before, state) = self.installation.settled_file()?;
        let versions = self.installation.versions();
        let mut leftovers = Vec::new();
        for path in TEMPORARY.map(|name| versions.join(name)) {
            if let Some(bytes) = read_program(&path)? {
                leftovers.push((path, bytes));
            }
        }
        let checked = Checked {
            leftovers,
            before,
            state,
            owner: read_program(&versions.join(LAUNCHER))?,
            pending: read_program(&versions.join(NEW_LAUNCHER))?,
        };
        for program in PROGRAMS.map(|name| self.installation.beside_launcher(name)) {
            if !checked.publication(&self.installation).owns(&program)? {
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

const CHANGED: &str = "The installation changed during publication.";

pub(crate) struct Checked {
    pub(crate) before: State,
    leftovers: Vec<(PathBuf, Vec<u8>)>,
    state: Option<Vec<u8>>,
    owner: Option<Vec<u8>>,
    pending: Option<Vec<u8>>,
}

impl Checked {
    fn publication<'a>(&'a self, installation: &'a Installation) -> Publication<'a> {
        Publication {
            installation,
            state: self.state.as_deref(),
            owner: self.owner.as_deref(),
            pending: self.pending.as_deref(),
        }
    }

    pub(crate) fn verify(&self, installation: &Installation) -> Result<(), String> {
        self.publication(installation).verify()
    }

    pub(crate) fn place_programs(
        &self,
        installation: &Installation,
        launcher: &Path,
        selection: &State,
    ) -> Result<(), String> {
        let initial = self.publication(installation);
        initial.verify()?;
        for (path, bytes) in &self.leftovers {
            if !matches_record(path, Some(bytes))? {
                return Err(CHANGED.to_owned());
            }
            remove(path)?;
        }
        let before = initial.recover()?;
        let incoming = std::fs::read(launcher).map_err(|e| could_not_install(launcher, &e))?;
        let selection = serde_json::to_vec(selection).map_err(|e| e.to_string())?;
        let mut published = None;
        let Err(error) = before.publish(&incoming, &selection, &mut published) else {
            return Ok(());
        };
        if let Some(current) = published
            && let Err(failure) = current.restore(before)
        {
            return Err(format!(
                "{error}. Could not restore the launchers: {failure}"
            ));
        }
        Err(error)
    }
}

#[derive(Clone, Copy)]
struct Publication<'a> {
    installation: &'a Installation,
    state: Option<&'a [u8]>,
    owner: Option<&'a [u8]>,
    pending: Option<&'a [u8]>,
}

impl<'a> Publication<'a> {
    fn verify(&self) -> Result<(), String> {
        self.check_state()?;
        self.check_ownership()
    }

    fn check_state(&self) -> Result<(), String> {
        if !matches_record(&self.installation.versions().join(STATE), self.state)? {
            return Err(CHANGED.to_owned());
        }
        Ok(())
    }

    fn check_ownership(&self) -> Result<(), String> {
        let versions = self.installation.versions();
        if !matches_record(&versions.join(LAUNCHER), self.owner)?
            || !matches_record(&versions.join(NEW_LAUNCHER), self.pending)?
        {
            return Err(CHANGED.to_owned());
        }
        Ok(())
    }

    fn owns(&self, program: &Path) -> Result<bool, String> {
        match read_program(program)? {
            Some(bytes) => Ok([self.owner, self.pending].contains(&Some(bytes.as_slice()))),
            None => is_free(program),
        }
    }

    fn check_program(&self, program: &Path) -> Result<(), String> {
        if !self.owns(program)? {
            return Err(CHANGED.to_owned());
        }
        Ok(())
    }

    fn check_result(&self, expected: Option<&[u8]>) -> Result<(), String> {
        self.check_state()?;
        self.check_executables(expected)
    }

    fn check_executables(&self, expected: Option<&[u8]>) -> Result<(), String> {
        for name in PROGRAMS {
            let program = self.installation.beside_launcher(name);
            if !matches_record(&program, expected)? || expected.is_some() && !runs_for_all(&program)
            {
                return Err(CHANGED.to_owned());
            }
        }
        self.check_ownership()
    }

    fn recover(self) -> Result<Self, String> {
        let Some(pending) = self.pending else {
            return Ok(self);
        };
        if self.owner.is_none() || matches_record(&self.installation.launcher(), Some(pending))? {
            self.renew_programs(NEW_LAUNCHER, pending)?;
            self.finish_programs(|| {})?;
            Ok(Self {
                owner: Some(pending),
                pending: None,
                ..self
            })
        } else {
            self.restore_programs()?;
            Ok(Self {
                pending: None,
                ..self
            })
        }
    }

    fn publish(
        self,
        incoming: &'a [u8],
        selection: &'a [u8],
        published: &mut Option<Self>,
    ) -> Result<(), String> {
        let pending = Self {
            pending: Some(incoming),
            ..self
        };
        self.write(NEW_LAUNCHER, incoming, || *published = Some(pending))?;
        pending.renew_programs(NEW_LAUNCHER, incoming)?;
        let selected = Self {
            state: Some(selection),
            ..pending
        };
        pending.write(STATE, selection, || *published = Some(selected))?;
        let committed = Self {
            owner: Some(incoming),
            pending: None,
            ..selected
        };
        selected.finish_programs(|| *published = Some(committed))?;
        committed.check_result(committed.owner)
    }

    fn write(&self, name: &str, bytes: &[u8], renamed: impl FnOnce()) -> Result<(), String> {
        let path = self.installation.versions().join(name);
        if !is_free(&path.with_extension("next"))? {
            return Err(could_not_install(&path, &io::Error::other(CHANGED)));
        }
        let check = |next: &Path| {
            if !matches_record(next, Some(bytes)).map_err(io::Error::other)? {
                return Err(io::Error::other(CHANGED));
            }
            if name == STATE {
                self.check_executables(self.pending)
                    .and_then(|()| self.check_state())
            } else {
                self.verify()
            }
            .map_err(io::Error::other)
        };
        write_durably(&path, bytes, check, renamed).map_err(|e| could_not_install(&path, &e))
    }

    fn finish_programs(&self, renamed: impl FnOnce()) -> Result<(), String> {
        let versions = self.installation.versions();
        let new = versions.join(NEW_LAUNCHER);
        self.check_result(self.pending)?;
        rename_durably(&new, &versions.join(LAUNCHER), renamed)
            .map_err(|e| could_not_install(&new, &e))
    }

    fn restore(mut self, before: Self) -> Result<(), String> {
        for name in PROGRAMS {
            self.check_program(&self.installation.beside_launcher(name))?;
        }
        self.verify()?;
        let versions = self.installation.versions();
        if self.pending.is_none() {
            let old = versions.join(LAUNCHER);
            let new = versions.join(NEW_LAUNCHER);
            rename_durably(&old, &new, || {}).map_err(|e| could_not_install(&new, &e))?;
            self.pending = self.owner.take();
            if let Some(bytes) = before.owner {
                self.write(LAUNCHER, bytes, || {})?;
                self.owner = Some(bytes);
            }
        }
        if self.state != before.state {
            if let Some(bytes) = before.state {
                self.write(STATE, bytes, || {})?;
            } else {
                self.check_executables(self.pending)?;
                self.check_state()?;
                remove(&versions.join(STATE))?;
            }
            self.state = before.state;
        }
        self.restore_programs()
    }

    fn restore_programs(&self) -> Result<(), String> {
        let versions = self.installation.versions();
        if let Some(bytes) = self.owner {
            self.renew_programs(LAUNCHER, bytes)?;
        } else {
            for name in PROGRAMS {
                let program = self.installation.beside_launcher(name);
                self.verify()?;
                self.check_program(&program)?;
                remove(&program)?;
            }
            let bin = self.installation.prefix().join("bin");
            unless_missing(Step::Flush(&bin).take()).map_err(|e| could_not_remove(&bin, &e))?;
        }
        self.check_result(self.owner)?;
        remove(&versions.join(NEW_LAUNCHER))?;
        Step::Commit(&versions)
            .take()
            .map_err(|e| could_not_install(&versions, &e))
    }

    fn renew_programs(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let noted = self.installation.versions().join(name);
        for name in PROGRAMS {
            let program = self.installation.beside_launcher(name);
            self.renew(&noted, &program, bytes)
                .map_err(|e| could_not_install(&program, &e))?;
        }
        Ok(())
    }

    fn renew(&self, noted: &Path, program: &Path, bytes: &[u8]) -> io::Result<()> {
        if runs_for_all(program) && std::fs::read(program)? == bytes {
            return Ok(());
        }
        let folder = program.parent().unwrap_or(program);
        create_folders(folder)?;
        let mut next = self.installation.versions().join(NEXT_PROGRAM);
        if !is_free(&next).map_err(io::Error::other)? {
            if !noted.ends_with(LAUNCHER) {
                return Err(io::Error::other(CHANGED));
            }
            next = noted.with_extension("next");
            if !is_free(&next).map_err(io::Error::other)? {
                return Err(io::Error::other(CHANGED));
            }
        }
        Step::Copy {
            from: noted,
            to: &next,
        }
        .take()?;
        if !matches_record(&next, Some(bytes)).map_err(io::Error::other)? {
            return Err(io::Error::other(CHANGED));
        }
        make_program(&next)?;
        Step::Flush(&next).take()?;
        let mut tries = 1;
        loop {
            if !matches_record(&next, Some(bytes)).map_err(io::Error::other)?
                || !runs_for_all(&next)
            {
                return Err(io::Error::other(CHANGED));
            }
            self.verify().map_err(io::Error::other)?;
            self.check_program(program).map_err(io::Error::other)?;
            let Err(error) = (Step::Rename {
                from: &next,
                to: program,
            })
            .take() else {
                break;
            };
            if tries == TRIES || !is_in_use(&error) {
                return Err(error);
            }
            tries += 1;
            std::thread::sleep(WAIT);
        }
        Step::Flush(folder).take()
    }
}

fn matches_record(path: &Path, expected: Option<&[u8]>) -> Result<bool, String> {
    match expected {
        Some(bytes) => Ok(read_program(path)?.as_deref() == Some(bytes)),
        None => is_free(path),
    }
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
