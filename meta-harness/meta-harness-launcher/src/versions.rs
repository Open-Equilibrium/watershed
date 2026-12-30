use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::files::{
    BUNDLE_INFO, Step, copy_tree, entries, flush_tree, is_placed, is_program, real_place,
    remove_tree, rename_durably, there, unless_missing,
};
use crate::installation::{Held, Installation, Locked, State, program_in, version_of};
use crate::programs::{Checked, could_not_install};

const INSTALLING: &str = ".installing-";
const REMOVING: &str = "removing";

pub fn bundle_info(bundle: &Path) -> Result<(String, String), String> {
    let text = std::fs::read_to_string(bundle.join(BUNDLE_INFO)).map_err(|_| {
        "missing bundle-info; run meta install from an unpacked download".to_owned()
    })?;
    match text.lines().collect::<Vec<_>>()[..] {
        [version, target] if is_version(version) && !target.is_empty() => {
            Ok((version.to_owned(), target.to_owned()))
        }
        _ => Err("invalid bundle-info".to_owned()),
    }
}

fn is_version(version: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b".-+".contains(&byte);
    version.starts_with(|first: char| first.is_ascii_digit()) && version.bytes().all(plain)
}

fn bundled_t3(bundle: &Path) -> Result<OsString, String> {
    let unknown = || format!("Cannot identify the T3 pin in {}.", bundle.display());
    let mut pins = entries(&bundle.join("lib/meta-harness")).map_err(|_| unknown())?;
    pins.retain(|entry| entry.file_name().to_string_lossy().starts_with("t3-"));
    let [pin] = pins.as_slice() else {
        return Err(unknown());
    };
    let program = pin
        .path()
        .join(format!("t3{}", std::env::consts::EXE_SUFFIX));
    if !pin.file_type().is_ok_and(|kind| kind.is_dir())
        || !program.symlink_metadata().is_ok_and(|kind| kind.is_file())
        || !is_program(&program)
    {
        return Err(unknown());
    }
    Ok(pin.file_name())
}

pub struct Prepared<'a> {
    held: Held,
    checked: Checked,
    bundle: &'a Path,
}

impl Prepared<'_> {
    pub fn stage(&self) -> Result<(PathBuf, Locked), String> {
        let folder = self.held.place(self.bundle)?;
        let installation = &self.held.installation;
        let info = installation.versions().join(&folder).join(BUNDLE_INFO);
        let lock = File::open(info).map_err(|e| e.to_string())?;
        let lock = Locked::exclusive(lock).map_err(|e| e.to_string())?;
        let program = installation.program(&folder, "meta")?;
        Ok((program, lock))
    }

    pub fn install(&self) -> Result<PathBuf, String> {
        self.held.install_checked(self.bundle, &self.checked)
    }

    pub fn check_task_programs(&mut self) -> Result<(), String> {
        if self.checked.finish_interrupted(&self.held.installation)? {
            self.checked = self.held.check_install(self.bundle)?;
        }
        self.held.installation.check_task_programs()
    }
}

pub struct Staged<'a> {
    held: &'a Held,
    folder: &'a str,
    checked: Checked,
}

impl Staged<'_> {
    pub fn activate(&self) -> Result<(), String> {
        self.held.select(self.folder, &self.checked)
    }

    pub fn keep(&self) {
        self.held.clear(&self.checked.before.current);
    }

    pub fn take_back(&self) -> Result<(), String> {
        let before = &self.checked.before;
        let versions = self.held.installation.versions();
        let failed = |reason: String| {
            format!(
                "Meta-Harness {} stays selected: {reason}",
                version_of(self.folder)
            )
        };
        if !is_staged(&versions.join(self.folder)).map_err(failed)? {
            return Err(failed("it may have begun to work.".to_owned()));
        }
        let owner = self.checked.owner.as_deref();
        let owner = owner.ok_or_else(|| failed("no earlier launcher is known.".to_owned()))?;
        self.held
            .check_programs()
            .and_then(|now| now.place_programs(&self.held.installation, owner, before))
            .map_err(failed)
    }
}

impl Installation {
    #[cfg(test)]
    pub(crate) fn install(&self, bundle: &Path) -> Result<PathBuf, String> {
        self.prepare_install(bundle, || Ok(()))?.install()
    }

    pub fn prepare_install<'a>(
        &self,
        bundle: &'a Path,
        check: impl FnOnce() -> Result<(), String>,
    ) -> Result<Prepared<'a>, String> {
        let download = real_place(bundle);
        for place in [self.prefix(), &self.versions()] {
            if real_place(place).starts_with(&download) {
                return Err(format!(
                    "{} lies in the download itself, so nothing was changed. Pass another \
                     --prefix.",
                    self.prefix().display()
                ));
            }
        }
        let new = matches!(there(self.prefix()), Ok(None));
        let held = self.hold()?;
        let checked = held.check_install(bundle)?;
        if let Err(error) = check() {
            if new {
                held.discard_empty_prefix();
            }
            return Err(error);
        }
        Ok(Prepared {
            held,
            bundle,
            checked,
        })
    }
}

impl Held {
    #[cfg(test)]
    pub(crate) fn install(&self, bundle: &Path) -> Result<PathBuf, String> {
        self.install_checked(bundle, &self.check_install(bundle)?)
    }

    fn check_install(&self, bundle: &Path) -> Result<Checked, String> {
        let checked = self.check_programs()?;
        let current = &checked.before.current;
        let installed = if current.is_empty() {
            self.placed(false)
                .map_err(|e| format!("Cannot identify the installed T3 pin: {e}"))?
        } else if is_folder_name(current) {
            vec![self.installation.versions().join(current)]
        } else {
            return Err("Cannot identify the installed T3 pin.".to_owned());
        };
        let incoming = bundled_t3(bundle)?;
        for version in installed {
            let pin = bundled_t3(&version)?;
            if pin != incoming {
                return Err(
                    "This download has another T3 than the installed Meta-Harness, and \
                     reinstalling cannot change T3. Nothing was changed. Keep using the \
                     installed version."
                        .to_owned(),
                );
            }
        }
        Ok(checked)
    }

    fn install_checked(&self, bundle: &Path, checked: &Checked) -> Result<PathBuf, String> {
        let folder = self.place(bundle)?;
        self.select(&folder, checked)?;
        self.clear(&checked.before.current);
        Ok(self.installation.launcher())
    }

    pub fn staged_install<'a>(
        &'a self,
        program: &'a Path,
        expected: &str,
    ) -> Result<Staged<'a>, String> {
        let bundle = program
            .ancestors()
            .nth(2)
            .ok_or("Missing staged version.")?;
        let folder = bundle
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| is_folder_name(name))
            .ok_or("Invalid staged version.")?;
        if self.installation.program(folder, "meta")? != program {
            return Err("The installation changed before the service started.".to_owned());
        }
        if !is_staged(bundle)? {
            return Err("The download no longer holds the staged version.".to_owned());
        }
        let checked = self.check_install(bundle)?;
        if checked.before.current != expected {
            return Err("The installation changed before the service started.".to_owned());
        }
        self.check_version(folder)?;
        Ok(Staged {
            held: self,
            folder,
            checked,
        })
    }

    fn select(&self, folder: &str, checked: &Checked) -> Result<(), String> {
        let launcher = program_in(&self.installation.versions().join(folder), "meta-launcher");
        let before = &checked.before;
        let previous = if version_of(&before.current) == version_of(folder) {
            before.previous.clone()
        } else {
            Some(before.current.clone()).filter(|folder| !folder.is_empty())
        };
        let selection = State {
            current: folder.to_owned(),
            previous,
            ..State::default()
        };
        let placed = std::fs::read(&launcher)
            .map_err(|e| could_not_install(&launcher, &e))
            .and_then(|new| checked.place_programs(&self.installation, &new, &selection));
        if let Err(error) = placed {
            if self.installation.settled().as_ref() == Ok(before) {
                self.discard(&self.installation.versions().join(folder));
            }
            return Err(error);
        }
        Ok(())
    }

    pub fn discard(&self, version: &Path) {
        let Ok(state) = self.installation.settled() else {
            return;
        };
        let mut kept = [Some(&state.current), state.previous.as_ref()]
            .into_iter()
            .flatten();
        if !kept.any(|kept| version.file_name() == Some(kept.as_ref())) && !is_running(version) {
            let _ = self.retire(version);
        }
    }

    pub fn place(&self, bundle: &Path) -> Result<String, String> {
        let (version, _) = bundle_info(bundle)?;
        self.place_with(&version, |place| {
            let whole = place.join("copy");
            Step::CreateFolder(&whole)
                .take()
                .and_then(|()| copy_tree(bundle, &whole))
                .map_err(|e| format!("Could not copy the download: {e}"))?;
            Ok(whole)
        })
    }

    pub fn place_with(
        &self,
        version: &str,
        fill: impl FnOnce(&Path) -> Result<PathBuf, String>,
    ) -> Result<String, String> {
        let versions = self.installation.versions();
        let failed = |e: io::Error| format!("Could not install into {}: {e}", versions.display());
        let folder = self.vacant(version).map_err(failed)?;
        let place = versions.join(
            self.vacant(&format!("{INSTALLING}{version}"))
                .map_err(failed)?,
        );
        Step::CreateFolder(&place).take().map_err(failed)?;
        let placed = mark(&place)
            .map_err(failed)
            .and_then(|()| fill(&place))
            .and_then(|whole| {
                check_executables(&whole)?;
                bundled_t3(&whole)?;
                flush_tree(&whole)
                    .and_then(|()| rename_durably(&whole, &versions.join(&folder)))
                    .map_err(failed)
            });
        let _ = remove_tree(&place, BUNDLE_INFO);
        placed.map(|()| folder)
    }

    fn vacant(&self, version: &str) -> io::Result<String> {
        let versions = self.installation.versions();
        let mut number = 1;
        loop {
            let folder = format!("{version}_{number}");
            if there(&versions.join(&folder))?.is_none() {
                return Ok(folder);
            }
            number += 1;
        }
    }

    pub(crate) fn retire(&self, folder: &Path) -> io::Result<()> {
        let name = folder
            .file_name()
            .and_then(|name| name.to_str())
            .expect("a placed version has a plain name");
        if is_temporary(name) {
            return remove_tree(folder, BUNDLE_INFO);
        }
        unless_missing(rename_durably(
            &folder.join(BUNDLE_INFO),
            &folder.join(REMOVING),
        ))?;
        remove_tree(folder, REMOVING)
    }

    pub(crate) fn check_version(&self, folder: &str) -> Result<(), String> {
        self.installation.program(folder, "meta")?;
        check_executables(&self.installation.versions().join(folder))
    }

    pub fn clear(&self, replaced: &str) {
        let Ok(state) = self.installation.state() else {
            return;
        };
        let state = state.unwrap_or_default();
        let to = state.update.as_ref().map(|update| &*update.to);
        let kept = [
            Some(&*state.current),
            state.previous.as_deref(),
            to,
            Some(replaced),
        ];
        for folder in self.placed(true).unwrap_or_default() {
            let name = folder.file_name();
            let mut kept = kept.iter().flatten();
            if !kept.any(|kept| name == Some(kept.as_ref())) && !is_running(&folder) {
                let _ = self.retire(&folder);
            }
        }
    }

    pub fn runs(&self, limit: Duration) -> Result<bool, String> {
        let versions = self.installation.versions();
        let placed = self.placed(true);
        let placed = placed.map_err(|e| format!("Could not read {}: {e}", versions.display()))?;
        let limit = Instant::now() + limit;
        while placed.iter().any(|folder| is_running(folder)) {
            if Instant::now() >= limit {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(false)
    }

    pub(crate) fn placed(&self, include_temporary: bool) -> io::Result<Vec<PathBuf>> {
        let mut placed = Vec::new();
        for entry in entries(&self.installation.versions())? {
            let named = entry.file_name().to_str().is_some_and(|name| {
                is_folder_name(name) || include_temporary && is_temporary(name)
            });
            let folder = entry.path();
            if named
                && entry.file_type()?.is_dir()
                && (folder.join(BUNDLE_INFO).is_file()
                    || include_temporary && is_placed(&folder, REMOVING)?)
            {
                placed.push(folder);
            }
        }
        Ok(placed)
    }
}

fn is_staged(folder: &Path) -> Result<bool, String> {
    let info = File::open(folder.join(BUNDLE_INFO)).map_err(|e| e.to_string())?;
    let shared = info.try_lock_shared().map(|()| Locked(info));
    Ok(matches!(shared, Err(TryLockError::WouldBlock)))
}

fn is_running(folder: &Path) -> bool {
    let info = File::open(folder.join(BUNDLE_INFO));
    info.is_ok_and(|info| matches!(Locked::exclusive(info), Err(TryLockError::WouldBlock)))
}

fn is_temporary(name: &str) -> bool {
    name.strip_prefix(INSTALLING).is_some_and(is_folder_name)
}

pub(crate) fn is_folder_name(name: &str) -> bool {
    name.split_once('_').is_some_and(|(version, number)| {
        is_version(version)
            && !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn check_executables(folder: &Path) -> Result<(), String> {
    for name in ["meta", "liq", "meta-launcher"] {
        let program = program_in(folder, name);
        if !is_program(&program) {
            return Err(format!("{} cannot be run.", program.display()));
        }
    }
    Ok(())
}

fn mark(place: &Path) -> io::Result<()> {
    let file = place.join(BUNDLE_INFO);
    Step::Write {
        file: &file,
        bytes: b"",
    }
    .take()?;
    Step::Flush(&file).take()?;
    Step::Flush(place).take()
}
