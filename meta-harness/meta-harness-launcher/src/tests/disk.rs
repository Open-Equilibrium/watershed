use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::files::Step;

static DISKS: Mutex<BTreeMap<PathBuf, Disk>> = Mutex::new(BTreeMap::new());

type Fault = Box<dyn FnMut(&Step) -> bool + Send>;

#[derive(Default)]
struct Disk {
    fault: Option<Fault>,
    cut: Option<Cut>,
    lost: Vec<Undo>,
    unwritten: Vec<PathBuf>,
    unreadable: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Cut {
    Steps(usize),
    BeforeRename(usize),
}

enum Undo {
    Made(PathBuf),
    Moved {
        from: PathBuf,
        to: PathBuf,
        old: Option<Vec<u8>>,
        old_unwritten: Vec<PathBuf>,
    },
    Removed(PathBuf, Option<Vec<u8>>),
}

fn disks() -> MutexGuard<'static, BTreeMap<PathBuf, Disk>> {
    DISKS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn disk<T>(root: &Path, change: impl FnOnce(&mut Disk) -> T) -> T {
    change(disks().entry(root.to_owned()).or_default())
}

pub(super) fn cut_after(root: &Path, cut: Option<Cut>) {
    disk(root, |disk| disk.cut = cut);
}

pub(super) fn fail_once(root: &Path, fault: impl FnMut(&Step) -> bool + Send + 'static) {
    disk(root, |disk| disk.fault = Some(Box::new(fault)));
}

pub(super) fn cannot_copy(root: &Path, file: PathBuf) {
    disk(root, |disk| disk.unreadable = Some(file));
}

pub(super) fn is_cut(root: &Path) -> bool {
    disk(root, |disk| disk.cut.is_some_and(Cut::is_now))
}

pub(super) fn forget(root: &Path) {
    disks().remove(root);
}

pub(super) fn lose(root: &Path, mut pick: impl FnMut(usize) -> usize) {
    let mut lost = disk(root, std::mem::take);
    let kept = pick(lost.lost.len() + 1);
    for undo in lost.lost.drain(kept..).rev() {
        undo.take(&mut lost.unwritten);
    }
    for file in lost.unwritten {
        if file.is_file() && pick(2) == 0 {
            fs::write(file, "").unwrap();
        }
    }
}

pub(crate) fn before(step: &Step) -> io::Result<()> {
    let path = match step {
        Step::CreateFolder(path)
        | Step::Copy { to: path, .. }
        | Step::Write { file: path, .. }
        | Step::Rename { to: path, .. }
        | Step::RemoveFile(path)
        | Step::RemoveFolder(path)
        | Step::Flush(path)
        | Step::Commit(path) => *path,
    };
    let mut disks = disks();
    let Some((_, disk)) = disks.iter_mut().find(|(root, _)| path.starts_with(root)) else {
        return Ok(());
    };
    if disk.fault.as_mut().is_some_and(|fault| fault(step)) {
        disk.fault = None;
        return Err(io::Error::other(format!(
            "injected failure at {}",
            path.display()
        )));
    }
    if disk.cut.is_some_and(Cut::is_now) {
        return Err(io::Error::other("the power is off"));
    }
    if matches!(step, Step::Copy { from, .. } if disk.unreadable.as_deref() == Some(*from)) {
        return Err(io::Error::other("the file cannot be read"));
    }
    match &mut disk.cut {
        Some(Cut::Steps(left)) => *left -= 1,
        Some(Cut::BeforeRename(left)) if matches!(step, Step::Rename { .. }) => {
            if *left == 0 {
                disk.cut = Some(Cut::Steps(0));
                return Err(io::Error::other("the power is off"));
            }
            *left -= 1;
        }
        _ => {}
    }
    disk.note(step, path);
    Ok(())
}

impl Cut {
    fn is_now(self) -> bool {
        matches!(self, Self::Steps(0))
    }
}

impl Disk {
    fn note(&mut self, step: &Step, path: &Path) {
        let place = path.to_owned();
        let empty = |path: &Path| fs::read_dir(path).is_ok_and(|mut all| all.next().is_none());
        match step {
            Step::CreateFolder(_) if !path.exists() => self.lost.push(Undo::Made(place)),
            Step::Copy { .. } | Step::Write { .. } => {
                if !path.exists() {
                    self.lost.push(Undo::Made(place.clone()));
                }
                self.unwritten.push(place);
            }
            Step::Rename { from, .. } if from.exists() && !path.is_dir() => {
                let replaced = |file: &mut PathBuf| file.starts_with(path);
                let old_unwritten = self.unwritten.extract_if(.., replaced).collect();
                moved(&mut self.unwritten, from, path);
                self.lost.push(Undo::Moved {
                    from: from.to_path_buf(),
                    to: place,
                    old: fs::read(path).ok(),
                    old_unwritten,
                });
            }
            Step::RemoveFile(_) if path.is_file() => {
                let bytes = fs::read(path).ok();
                self.lost.push(Undo::Removed(place, bytes));
            }
            Step::RemoveFolder(_) if empty(path) => {
                self.lost.push(Undo::Removed(place, None));
            }
            Step::Flush(_) | Step::Commit(_) => {
                self.unwritten.retain(|file| file != path);
                self.lost.retain(|undo| undo.path().parent() != Some(path));
            }
            _ => {}
        }
    }
}

fn moved(files: &mut [PathBuf], from: &Path, to: &Path) {
    for file in files {
        if let Ok(rest) = file.strip_prefix(from) {
            *file = if rest.as_os_str().is_empty() {
                to.to_owned()
            } else {
                to.join(rest)
            };
        }
    }
}

impl Undo {
    fn path(&self) -> &Path {
        match self {
            Self::Made(path) | Self::Moved { to: path, .. } | Self::Removed(path, _) => path,
        }
    }

    fn take(self, unwritten: &mut Vec<PathBuf>) {
        let _ = match self {
            Self::Made(path) if path.is_dir() => fs::remove_dir_all(path),
            Self::Made(path) => fs::remove_file(path),
            Self::Moved {
                from,
                to,
                old,
                old_unwritten,
            } => {
                let back = fs::rename(&to, &from);
                moved(unwritten, &to, &from);
                unwritten.extend(old_unwritten);
                old.map_or(back, |old| fs::write(to, old))
            }
            Self::Removed(path, Some(bytes)) => fs::write(path, bytes),
            Self::Removed(path, None) => fs::create_dir(path),
        };
    }
}

#[test]
fn what_was_not_flushed_is_lost_under_its_name_of_the_moment() {
    let root = super::fake::Root::new();
    cut_after(&root.0, None);
    let at = |name: &str| root.path(name);
    let write = |name: &str, bytes: &[u8]| {
        Step::Write {
            file: &at(name),
            bytes,
        }
        .take()
        .unwrap()
    };
    let rename = |from: &str, to: &str| {
        let (from, to) = (at(from), at(to));
        Step::Rename {
            from: &from,
            to: &to,
        }
        .take()
        .unwrap();
    };
    write("kept", b"old");
    Step::Commit(&at("kept")).take().unwrap();
    Step::Commit(&root.0).take().unwrap();
    write("next", b"new");
    rename("next", "kept");
    lose(&root.0, |_| 0);
    assert_eq!(root.read("kept").as_deref(), Some("old"));
    assert_eq!(root.read("next"), None);

    write("next", b"new");
    rename("next", "kept");
    Step::Commit(&root.0).take().unwrap();
    lose(&root.0, |_| 0);
    assert_eq!(root.read("kept").as_deref(), Some(""));

    fs::create_dir(at("folder")).unwrap();
    write("folder/file", b"new");
    rename("folder", "moved");
    Step::Commit(&root.0).take().unwrap();
    lose(&root.0, |_| 0);
    assert_eq!(root.read("moved/file").as_deref(), Some(""));
}
