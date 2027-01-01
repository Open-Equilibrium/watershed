use std::fs::{self, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::files::{Step, is_missing, real_place, unless_missing, write_record};
use crate::installation::{Installation, Locked};

const LOCK: &str = "service.lock";
const RESERVATION: &str = "trial.json";

#[derive(Deserialize, Serialize)]
pub(crate) struct Reservation {
    installation: PathBuf,
    pub makes: Vec<String>,
}

pub(crate) fn reservation_file(home: &Path) -> PathBuf {
    home.join(RESERVATION)
}

pub(crate) fn hold(home: &Path) -> Result<Option<Locked>, String> {
    let path = home.join(LOCK);
    let failed = |e: io::Error| format!("Could not lock {}: {e}", path.display());
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(failed)?;
    match Locked::exclusive(file) {
        Ok(lock) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(failed(error)),
    }
}

pub fn home_in_use(home: &Path) -> Result<bool, String> {
    Ok(home.join(LOCK).try_exists().map_err(|e| e.to_string())? && hold(home)?.is_none())
}

pub fn check_home(home: &Path) -> Result<(), String> {
    reservation(home)?.map_or(Ok(()), |reservation| reservation.check(home))
}

pub fn open_home(home: &Path) -> Result<(), String> {
    check_home(home)?;
    release(home)
}

pub fn release_home(home: &Path) {
    if let Ok(Some(_lock)) = hold(home) {
        let _ = open_home(home);
    }
}

fn reservation(home: &Path) -> Result<Option<Reservation>, String> {
    let path = reservation_file(home);
    let read = || match fs::read(&path) {
        Ok(text) => Ok(Some(serde_json::from_slice(&text)?)),
        Err(error) if is_missing(&error) => Ok(None),
        Err(error) => Err(error),
    };
    read().map_err(|e: io::Error| {
        format!(
            "Could not read {}: {e}. It names the installation whose update of this data has not \
             ended. Start that installation once to end it. Delete the file only if that \
             installation is gone.",
            path.display()
        )
    })
}

pub(crate) fn release(home: &Path) -> Result<(), String> {
    let path = reservation_file(home);
    unless_missing(Step::RemoveFile(&path).take())
        .map_err(|e| format!("Could not remove {}: {e}", path.display()))
}

impl Reservation {
    fn check(&self, home: &Path) -> Result<(), String> {
        let owner = Installation::at(&self.installation);
        let ended = owner.state().is_ok_and(|state| {
            state.map_or(self.makes.is_empty(), |state| {
                let update = state.update;
                update.is_none_or(|update| real_place(&update.home) != real_place(home))
            })
        });
        if ended {
            return Ok(());
        }
        Err(format!(
            "An update of the Meta-Harness in {} has not ended, and it may still put back the \
             data in {}, so nothing was started or changed. Run `{} serve` once to end that \
             update, then try again. Only if that installation is gone, delete {}.",
            self.installation.display(),
            home.display(),
            owner.launcher().display(),
            reservation_file(home).display()
        ))
    }
}

impl Installation {
    pub(crate) fn reserve(&self, home: &Path, makes: &[&str]) -> Result<(), String> {
        if let Some(other) = reservation(home)?
            && !self.made(&other)
        {
            other.check(home)?;
        }
        let path = reservation_file(home);
        let own = Reservation {
            installation: self.prefix().to_owned(),
            makes: makes.iter().map(|name| (*name).to_owned()).collect(),
        };
        serde_json::to_vec(&own)
            .map_err(io::Error::from)
            .and_then(|text| write_record(&path, &text))
            .map_err(|e| format!("Could not write {}: {e}", path.display()))
    }

    pub(crate) fn reserved(&self, home: &Path) -> Result<Option<Reservation>, String> {
        Ok(reservation(home)?.filter(|reservation| self.made(reservation)))
    }

    fn made(&self, reservation: &Reservation) -> bool {
        real_place(&reservation.installation) == real_place(self.prefix())
    }
}
