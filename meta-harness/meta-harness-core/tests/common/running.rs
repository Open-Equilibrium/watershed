use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub(crate) fn end_all(folder: &Path) {
    let left = left(folder);
    for process in &left {
        let pid = process.split(' ').next().unwrap();
        let _ = Command::new("kill").args(["-KILL", pid]).status();
    }
    assert!(
        left.is_empty() || std::thread::panicking(),
        "the test left processes running: {left:?}"
    );
}

pub(crate) fn left(folder: &Path) -> Vec<String> {
    for _ in 0..100 {
        if now(folder).is_empty() {
            return Vec::new();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    now(folder)
}

pub(crate) fn now(folder: &Path) -> Vec<String> {
    let listing = Command::new("ps")
        .args(if cfg!(target_os = "macos") {
            ["-axwwEo", "pid=,command="]
        } else {
            ["axeww", "-opid=,args="]
        })
        .output()
        .unwrap();
    let folder = folder.to_string_lossy();
    let names = |line: &str| {
        let mut after = line.match_indices(&*folder);
        after.any(|(at, _)| !line[at + folder.len()..].starts_with(char::is_alphanumeric))
    };
    String::from_utf8_lossy(&listing.stdout)
        .lines()
        .filter(|line| names(line))
        .map(|line| {
            line.split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}
