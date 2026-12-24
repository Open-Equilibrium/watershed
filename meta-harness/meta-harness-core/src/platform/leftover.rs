use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process, kill_process_group};

const GRACE: Duration = Duration::from_secs(2);
const LIMIT: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(20);
const QUIET_LOOKS: usize = 2;

struct Process {
    parent: i32,
    group: i32,
    started: u64,
    own: bool,
}

type Processes = HashMap<i32, Process>;

#[derive(Clone, Copy, PartialEq)]
enum Home {
    Ours,
    Other,
    Hidden,
}

pub(crate) fn end_leftovers(variable: &OsStr, t3: Option<u32>) {
    let started = Instant::now();
    let t3 = t3.and_then(|pid| i32::try_from(pid).ok());
    let adopter = os::adopter();
    let mut known: HashMap<i32, u64> = HashMap::new();
    let mut quiet = 0;
    while quiet < QUIET_LOOKS && started.elapsed() < LIMIT {
        let processes = os::processes();
        known.retain(|pid, started| {
            let held = processes.get(pid);
            held.is_some_and(|held| held.started == *started)
        });
        let left = Look::new(&processes, variable, adopter).left(t3, known.keys().copied());
        quiet = if left.is_empty() { quiet + 1 } else { 0 };
        if started.elapsed() > GRACE {
            signal(&processes, &left, Signal::KILL);
        } else {
            let mut new = left.clone();
            new.retain(|pid| !known.contains_key(pid));
            signal(&processes, &new, Signal::TERM);
        }
        known.extend(left.iter().map(|pid| (*pid, processes[pid].started)));
        std::thread::sleep(PAUSE);
    }
}

fn signal(processes: &Processes, chosen: &HashSet<i32>, how: Signal) {
    let mixed: HashSet<i32> = processes
        .iter()
        .filter(|(pid, _)| !chosen.contains(pid))
        .map(|(_, held)| held.group)
        .collect();
    let mut groups = HashSet::new();
    for pid in chosen {
        let group = processes[pid].group;
        if mixed.contains(&group) {
            let _ = Pid::from_raw(*pid).map(|pid| kill_process(pid, how));
        } else if groups.insert(group) {
            let _ = Pid::from_raw(group).map(|group| kill_process_group(group, how));
        }
    }
}

struct Look<'a> {
    processes: &'a Processes,
    homes: HashMap<i32, Home>,
    adopter: i32,
}

impl<'a> Look<'a> {
    fn new(processes: &'a Processes, variable: &OsStr, adopter: i32) -> Self {
        let home = |pid: &i32| match os::environment(*pid) {
            Some(held) if held.iter().any(|held| held == variable.as_bytes()) => Home::Ours,
            Some(_) => Home::Other,
            None => Home::Hidden,
        };
        Self {
            processes,
            homes: processes.keys().map(|pid| (*pid, home(pid))).collect(),
            adopter,
        }
    }

    fn left(&self, t3: Option<i32>, known: impl Iterator<Item = i32>) -> HashSet<i32> {
        let mut left: HashSet<i32> = known.collect();
        for (pid, held) in self.processes {
            if self.homes[pid] == Home::Ours
                && (Some(held.group) == t3 || os::is_spoken_to(*pid))
                && let Some(shells) = self.shells_above(*pid)
            {
                left.insert(*pid);
                left.extend(
                    shells
                        .iter()
                        .filter(|shell| self.share_a_group(**shell, *pid)),
                );
            }
        }
        let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
        for (pid, held) in self.processes {
            children.entry(held.parent).or_default().push(*pid);
        }
        let mut open: Vec<i32> = left.iter().copied().collect();
        while let Some(parent) = open.pop() {
            for child in children.get(&parent).into_iter().flatten() {
                if self.homes[child] != Home::Other
                    && (self.share_a_group(*child, parent) || os::is_spoken_to(*child))
                    && left.insert(*child)
                {
                    open.push(*child);
                }
            }
        }
        left
    }

    fn shells_above(&self, pid: i32) -> Option<Vec<i32>> {
        let mut shells = Vec::new();
        let mut parent = self.processes.get(&pid)?.parent;
        while parent > 1 && parent != self.adopter {
            let held = self.processes.get(&parent)?;
            if self.homes[&parent] != Home::Hidden || !held.own || shells.contains(&parent) {
                return None;
            }
            shells.push(parent);
            parent = held.parent;
        }
        Some(shells)
    }

    fn share_a_group(&self, one: i32, other: i32) -> bool {
        self.processes[&one].group == self.processes[&other].group
    }
}

#[cfg(not(target_os = "macos"))]
mod os {
    use std::io::{Read, Write};
    use std::os::unix::fs::MetadataExt;
    use std::process::{Command, Stdio};

    use super::{Process, Processes};

    const ORPHAN: &str = "exec 3<&0; (read _ <&3; read held </proc/self/stat; echo \"$held\") &";

    pub(super) fn adopter() -> i32 {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", ORPHAN]);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let asked = crate::spawn_alone(|| command.spawn()).and_then(|mut shell| {
            let (orphan, told) = (shell.stdin.take(), shell.stdout.take());
            shell.wait()?;
            if let Some(mut orphan) = orphan {
                orphan.write_all(b"\n")?;
            }
            let mut stat = Vec::new();
            told.map(|mut told| told.read_to_end(&mut stat))
                .transpose()?;
            Ok(stat)
        });
        asked
            .ok()
            .and_then(|stat| process(&stat, true))
            .map_or(1, |orphan| orphan.parent)
    }

    fn process(stat: &[u8], own: bool) -> Option<Process> {
        let name_ends = stat.iter().rposition(|byte| *byte == b')')?;
        let fields = std::str::from_utf8(&stat[name_ends + 1..]).ok()?;
        let fields: Vec<&str> = fields.split_whitespace().collect();
        if *fields.first()? == "Z" {
            return None;
        }
        Some(Process {
            parent: fields.get(1)?.parse().ok()?,
            group: fields.get(2)?.parse().ok()?,
            started: fields.get(19)?.parse().ok()?,
            own,
        })
    }

    pub(super) fn processes() -> Processes {
        let user = rustix::process::geteuid().as_raw();
        let listed = std::fs::read_dir("/proc").into_iter().flatten().flatten();
        listed
            .filter_map(|entry| {
                let pid = entry.file_name().to_str()?.parse().ok()?;
                let own = entry.metadata().ok()?.uid() == user;
                let stat = std::fs::read(entry.path().join("stat")).ok()?;
                Some((pid, process(&stat, own)?))
            })
            .collect()
    }

    pub(super) fn environment(pid: i32) -> Option<Vec<Vec<u8>>> {
        let held = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
        Some(held.split(|byte| *byte == 0).map(<[u8]>::to_vec).collect())
    }

    pub(super) fn is_spoken_to(pid: i32) -> bool {
        (0..3).any(|stream| {
            std::fs::read_link(format!("/proc/{pid}/fd/{stream}")).is_ok_and(|held| {
                let held = held.to_string_lossy();
                held.starts_with("pipe:") || held.starts_with("socket:")
            })
        })
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::{Process, Processes};

    pub(super) fn adopter() -> i32 {
        1
    }

    fn info<T>(pid: i32, flavor: i32, into: &mut [T]) -> usize {
        let size = i32::try_from(std::mem::size_of_val(into)).unwrap_or(0);
        let read = unsafe { libc::proc_pidinfo(pid, flavor, 0, into.as_mut_ptr().cast(), size) };
        usize::try_from(read).unwrap_or(0) / std::mem::size_of::<T>()
    }

    pub(super) fn processes() -> Processes {
        let mut pids = vec![0i32; 16_384];
        let size = i32::try_from(std::mem::size_of_val(&pids[..])).unwrap_or(0);
        let found = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
        pids.truncate(usize::try_from(found).unwrap_or(0));
        let user = rustix::process::geteuid().as_raw();
        pids.into_iter()
            .filter_map(|pid| {
                let mut held: [libc::proc_bsdinfo; 1] = unsafe { std::mem::zeroed() };
                let read = info(pid, libc::PROC_PIDTBSDINFO, &mut held);
                let [held] = held;
                if read == 0 || held.pbi_status == libc::SZOMB {
                    return None;
                }
                let process = Process {
                    parent: i32::try_from(held.pbi_ppid).ok()?,
                    group: i32::try_from(held.pbi_pgid).ok()?,
                    started: held.pbi_start_tvsec * 1_000_000 + held.pbi_start_tvusec,
                    own: held.pbi_uid == user,
                };
                Some((pid, process))
            })
            .collect()
    }

    pub(super) fn environment(pid: i32) -> Option<Vec<Vec<u8>>> {
        let held = arguments(pid)?;
        let (count, rest) = held.split_first_chunk()?;
        let count = usize::try_from(i32::from_ne_bytes(*count)).ok()?;
        let program = rest.iter().position(|byte| *byte == 0)?;
        let gap = rest[program..].iter().position(|byte| *byte != 0)?;
        let parts = rest[program + gap..].split(|byte| *byte == 0);
        let shown: Vec<_> = parts.skip(count).map(<[u8]>::to_vec).collect();
        shown.iter().any(|part| !part.is_empty()).then_some(shown)
    }

    fn arguments(pid: i32) -> Option<Vec<u8>> {
        let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        let mut read = |into: *mut libc::c_void, size: &mut usize| unsafe {
            libc::sysctl(name.as_mut_ptr(), 3, into, size, std::ptr::null_mut(), 0) == 0
        };
        let mut size = 0;
        if !read(std::ptr::null_mut(), &mut size) {
            return None;
        }
        let mut held = vec![0u8; size];
        read(held.as_mut_ptr().cast(), &mut size).then(|| {
            held.truncate(size);
            held
        })
    }

    pub(super) fn is_spoken_to(pid: i32) -> bool {
        let mut held: [libc::proc_fdinfo; 3] = unsafe { std::mem::zeroed() };
        let found = info(pid, libc::PROC_PIDLISTFDS, &mut held);
        held[..found.min(3)].iter().any(|stream| {
            stream.proc_fd < 3
                && [libc::PROX_FDTYPE_PIPE, libc::PROX_FDTYPE_SOCKET]
                    .contains(&i32::try_from(stream.proc_fdtype).unwrap_or(-1))
        })
    }
}
