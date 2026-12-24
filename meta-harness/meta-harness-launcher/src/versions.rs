use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::files::{
    BUNDLE_INFO, Step, copy_tree, entries, flush_tree, is_placed, is_program, real_place,
    remove_tree, there,
};
use crate::installation::{Held, Installation, State, program_in, version_of};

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

impl Installation {
    pub fn install(&self, bundle: &Path) -> Result<PathBuf, String> {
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
        self.hold()?.install(bundle)
    }
}

impl Held {
    pub(crate) fn install(&self, bundle: &Path) -> Result<PathBuf, String> {
        self.installation.settled()?;
        self.check_programs()?;
        let folder = self.place(bundle)?;
        let launcher = program_in(&self.installation.versions().join(&folder), "meta-launcher");
        let installed = self
            .place_programs(&launcher)
            .and_then(|()| self.select(&folder));
        if installed.is_err() {
            self.clear("");
        }
        installed.map(|()| self.installation.launcher())
    }

    pub fn place(&self, bundle: &Path) -> Result<String, String> {
        let (version, _) = bundle_info(bundle)?;
        let versions = self.installation.versions();
        let failed = |e: io::Error| format!("Could not install into {}: {e}", versions.display());
        let mut number = 1;
        let folder = loop {
            let folder = format!("{version}_{number}");
            if there(&versions.join(&folder)).map_err(failed)?.is_none() {
                break folder;
            }
            number += 1;
        };
        let place = versions.join(&folder);
        let placed = copy_bundle(bundle, &place)
            .map_err(failed)
            .and_then(|()| self.check_version(&folder));
        if placed.is_err() {
            let _ = remove_tree(&place, BUNDLE_INFO);
        }
        placed.map(|()| folder)
    }

    pub(crate) fn check_version(&self, folder: &str) -> Result<(), String> {
        for name in ["meta", "liq", "meta-launcher"] {
            let program = self.installation.program(folder, name)?;
            if !is_program(&program) {
                return Err(format!("{} cannot be run.", program.display()));
            }
        }
        Ok(())
    }

    fn select(&self, folder: &str) -> Result<(), String> {
        let before = self.installation.settled()?;
        let previous = if version_of(&before.current) == version_of(folder) {
            before.previous
        } else {
            Some(before.current.clone()).filter(|folder| !folder.is_empty())
        };
        self.record(&State {
            current: folder.to_owned(),
            previous,
            ..State::default()
        })?;
        self.clear(&before.current);
        Ok(())
    }

    pub(crate) fn clear(&self, replaced: &str) {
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
        for folder in self.placed().unwrap_or_default() {
            let name = folder.file_name();
            let mut kept = kept.iter().flatten();
            if !kept.any(|kept| name == Some(kept.as_ref())) && !is_running(&folder) {
                let _ = remove_tree(&folder, BUNDLE_INFO);
            }
        }
    }

    pub fn runs(&self, limit: Duration) -> Result<bool, String> {
        let versions = self.installation.versions();
        let placed = self.placed();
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

    pub(crate) fn placed(&self) -> io::Result<Vec<PathBuf>> {
        let mut placed = Vec::new();
        for entry in entries(&self.installation.versions())? {
            let named = entry.file_name().to_str().is_some_and(is_folder_name);
            let folder = entry.path();
            if named && entry.file_type()?.is_dir() && is_placed(&folder, BUNDLE_INFO)? {
                placed.push(folder);
            }
        }
        Ok(placed)
    }
}

fn is_running(folder: &Path) -> bool {
    let info = File::open(folder.join(BUNDLE_INFO));
    info.is_ok_and(|info| matches!(info.try_lock(), Err(TryLockError::WouldBlock)))
}

fn is_folder_name(name: &str) -> bool {
    name.split_once('_').is_some_and(|(version, number)| {
        is_version(version)
            && !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn copy_bundle(bundle: &Path, place: &Path) -> io::Result<()> {
    let info = place.join(BUNDLE_INFO);
    Step::CreateFolder(place).take()?;
    Step::Copy {
        from: &bundle.join(BUNDLE_INFO),
        to: &info,
    }
    .take()?;
    Step::Flush(&info).take()?;
    Step::Flush(place).take()?;
    copy_tree(bundle, place)?;
    flush_tree(place)?;
    Step::Flush(place.parent().unwrap_or(place)).take()
}
