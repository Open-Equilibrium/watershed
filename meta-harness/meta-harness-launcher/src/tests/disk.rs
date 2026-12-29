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
    like_windows: bool,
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
        old: Option<Old>,
        old_unwritten: Vec<PathBuf>,
    },
    Removed(PathBuf, Option<Old>),
}

struct Old(Vec<u8>, fs::Permissions);

impl Old {
    fn read(path: &Path) -> Option<Self> {
        Some(Self(
            fs::read(path).ok()?,
            path.metadata().ok()?.permissions(),
        ))
    }

    fn put(self, path: &Path) -> io::Result<()> {
        fs::write(path, self.0)?;
        fs::set_permissions(path, self.1)
    }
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

pub(super) fn like_windows(root: &Path) {
    disk(root, |disk| disk.like_windows = true);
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
    let mut lost = disk(root, |disk| {
        let like_windows = disk.like_windows;
        let kept = Disk {
            like_windows,
            ..Disk::default()
        };
        std::mem::replace(disk, kept)
    });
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
    fn is_windows(&self) -> bool {
        cfg!(windows) || self.like_windows
    }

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
                if self.is_windows() {
                    return self.lost.clear();
                }
                self.lost.push(Undo::Moved {
                    from: from.to_path_buf(),
                    to: place,
                    old: Old::read(path),
                    old_unwritten,
                });
            }
            Step::RemoveFile(_) if path.is_file() => {
                self.lost.push(Undo::Removed(place, Old::read(path)));
            }
            Step::RemoveFolder(_) if empty(path) => {
                self.lost.push(Undo::Removed(place, None));
            }
            Step::Flush(_) | Step::Commit(_) => {
                self.unwritten.retain(|file| file != path);
                if !self.is_windows() {
                    self.lost.retain(|undo| undo.path().parent() != Some(path));
                }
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
                old.map_or(back, |old| old.put(&to))
            }
            Self::Removed(path, Some(old)) => old.put(&path),
            Self::Removed(path, None) => fs::create_dir(path),
        };
    }
}

#[test]
fn only_a_folder_flush_or_on_windows_a_rename_keeps_a_name() {
    for windows in [cfg!(windows), true] {
        let root = super::fake::Root::new();
        cut_after(&root.0, None);
        if windows {
            like_windows(&root.0);
        }
        let at = |name: &str| root.path(name);
        let write = |name: &str, bytes: &[u8]| {
            let file = &at(name);
            Step::Write { file, bytes }.take().unwrap();
        };
        let commit = |name: &str| Step::Commit(&at(name)).take().unwrap();
        let rename = |from: &str, to: &str| {
            let (from, to) = (&at(from), &at(to));
            Step::Rename { from, to }.take().unwrap();
        };
        let left = |name: &str| {
            lose(&root.0, |_| 0);
            root.read(name)
        };
        let known = |text: &str| Some(text.to_owned());
        write("next", b"old");
        commit("next");
        commit("");
        assert_eq!(left("next"), known("old").filter(|_| !windows));

        write("next", b"old");
        commit("next");
        rename("next", "kept");
        commit("");
        write("next", b"new");
        rename("next", "kept");
        assert_eq!(left("kept"), known(if windows { "" } else { "old" }));
        assert_eq!(root.read("next"), None);

        fs::create_dir(at("folder")).unwrap();
        write("folder/file", b"new");
        rename("folder", "moved");
        commit("");
        assert_eq!(left("moved/file"), known(""));
    }
}
