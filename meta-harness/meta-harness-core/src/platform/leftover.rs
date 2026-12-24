use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, getpgrp, kill_process_group};

const GRACE: Duration = Duration::from_secs(2);
const LIMIT: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(20);

struct Process {
    parent: i32,
    group: i32,
}

type Processes = HashMap<i32, Process>;

pub(crate) fn end_leftovers(variable: &OsStr, ended: Option<u32>) {
    let started = Instant::now();
    let ended = ended.and_then(|pid| Pid::from_raw(i32::try_from(pid).ok()?));
    let mut known: HashSet<Pid> = ended.into_iter().collect();
    for group in &known {
        let _ = kill_process_group(*group, Signal::TERM);
    }
    loop {
        let processes = os::processes();
        let found = agent_groups(&processes, variable);
        for group in found.difference(&known) {
            let _ = kill_process_group(*group, Signal::TERM);
        }
        known.extend(&found);
        known.retain(|group| {
            processes
                .values()
                .any(|held| held.group == group.as_raw_pid())
        });
        if known.is_empty() || started.elapsed() > LIMIT {
            return;
        }
        if started.elapsed() > GRACE {
            for group in &known {
                let _ = kill_process_group(*group, Signal::KILL);
            }
        }
        std::thread::sleep(PAUSE);
    }
}

fn agent_groups(processes: &Processes, variable: &OsStr) -> HashSet<Pid> {
    let carriers: HashSet<i32> = processes
        .keys()
        .copied()
        .filter(|pid| os::environment(*pid).any(|held| held == variable.as_bytes()))
        .collect();
    let agents: HashSet<i32> = carriers
        .iter()
        .copied()
        .filter(|pid| !above(processes, *pid).any(|pid| carriers.contains(&pid)))
        .filter(|pid| os::is_spoken_to(*pid))
        .collect();
    let own = getpgrp();
    processes
        .iter()
        .filter(|(pid, _)| {
            agents.contains(pid) || above(processes, **pid).any(|pid| agents.contains(&pid))
        })
        .filter_map(|(_, process)| Pid::from_raw(process.group))
        .filter(|group| *group != own && *group != Pid::INIT)
        .collect()
}

fn above(processes: &Processes, pid: i32) -> impl Iterator<Item = i32> {
    let parent = |pid: &i32| processes.get(pid).map(|process| process.parent);
    std::iter::successors(parent(&pid), parent).take(processes.len())
}

#[cfg(not(target_os = "macos"))]
mod os {
    use super::{Process, Processes};

    pub(super) fn processes() -> Processes {
        let listed = std::fs::read_dir("/proc").into_iter().flatten().flatten();
        listed
            .filter_map(|entry| {
                let pid = entry.file_name().to_str()?.parse().ok()?;
                let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
                let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
                if fields.next()? == "Z" {
                    return None;
                }
                let parent = fields.next()?.parse().ok()?;
                let group = fields.next()?.parse().ok()?;
                Some((pid, Process { parent, group }))
            })
            .collect()
    }

    pub(super) fn environment(pid: i32) -> impl Iterator<Item = Vec<u8>> {
        let held = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
        let parts: Vec<_> = held.split(|byte| *byte == 0).map(<[u8]>::to_vec).collect();
        parts.into_iter()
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
        pids.into_iter()
            .filter_map(|pid| {
                let mut held: [libc::proc_bsdinfo; 1] = unsafe { std::mem::zeroed() };
                let read = info(pid, libc::PROC_PIDTBSDINFO, &mut held);
                if read == 0 || held[0].pbi_status == libc::SZOMB {
                    return None;
                }
                let parent = i32::try_from(held[0].pbi_ppid).ok()?;
                let group = i32::try_from(held[0].pbi_pgid).ok()?;
                Some((pid, Process { parent, group }))
            })
            .collect()
    }

    pub(super) fn environment(pid: i32) -> impl Iterator<Item = Vec<u8>> {
        let held = arguments(pid).unwrap_or_default();
        let (count, rest) = held.split_first_chunk().unwrap_or((&[0; 4], &[]));
        let count = usize::try_from(i32::from_ne_bytes(*count)).unwrap_or(0);
        let program = rest.iter().position(|byte| *byte == 0).unwrap_or(0);
        let gap = rest[program..].iter().position(|byte| *byte != 0);
        let parts = rest[program + gap.unwrap_or(0)..].split(|byte| *byte == 0);
        let parts: Vec<_> = parts.skip(count).map(<[u8]>::to_vec).collect();
        parts.into_iter()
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
