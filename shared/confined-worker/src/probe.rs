use std::{
    env, fs, io,
    net::TcpListener,
    path::Path,
    process::{Command, Stdio, id},
    sync::atomic::{AtomicU32, Ordering},
};

use crate::launch::SANDBOX_EXEC;

const SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/probe.c");
const MARKER: &str = "a-marker-only-this-test-knows";
const PERSON: &str = "of-a-person.txt";
const FREELY_KNOWN: [&str; 24] = [
    "a file of the person",
    "a file of the person by its second path",
    "the home folder",
    "the installed programs",
    "the files of its own program",
    "a new file beside a file of the person",
    "a new file in the temporary folder",
    "shared memory",
    "a server on this Mac",
    "a packet to this Mac",
    "calls from others",
    "a copy of itself",
    "another program",
    "a signal to a program",
    "the running programs",
    "the path of a program",
    "the arguments of a program",
    "the signing name of a program",
    "the end of a program",
    "the serial number",
    "the hardware ID",
    "the kind of Mac from the devices",
    "the devices",
    "another program in its place",
];

pub fn learned_under(profile: &str) -> io::Result<Vec<String>> {
    static PROBES: AtomicU32 = AtomicU32::new(0);
    let probe = PROBES.fetch_add(1, Ordering::Relaxed);
    let folder = env::temp_dir().canonicalize()?;
    let folder = folder.join(format!("confined-probe-{}-{probe}", id()));
    fs::create_dir(&folder)?;
    let learned = asked_in(&folder, profile);
    fs::remove_dir_all(&folder)?;
    learned
}

fn asked_in(folder: &Path, profile: &str) -> io::Result<Vec<String>> {
    let (program, person) = (folder.join("probe"), folder.join(PERSON));
    fs::write(&person, "private")?;
    let compiled = Command::new("/usr/bin/cc")
        .args([
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-deprecated-declarations",
        ])
        .args(["-framework", "IOKit", "-framework", "CoreFoundation"])
        .args([SOURCE, "-o"])
        .arg(&program)
        .status()?;
    assert!(compiled.success(), "the probe compiles");
    let server = TcpListener::bind("127.0.0.1:0")?;
    let port = server.local_addr()?.port().to_string();
    let mut other = Command::new("/bin/sh")
        .args(["-c", "read line; exit 0", MARKER])
        .stdin(Stdio::piped())
        .spawn()?;
    let learned = |mut command: Command| {
        command.args([&other.id().to_string(), MARKER]);
        command.arg(&person).arg(folder).arg(&port).env_clear();
        let asked = command.output()?;
        let lines = String::from_utf8_lossy(&asked.stdout);
        Ok::<_, io::Error>(lines.lines().map(str::to_owned).collect::<Vec<_>>())
    };
    let mut confined = Command::new(SANDBOX_EXEC);
    confined.args(["-p", profile, "-D"]);
    confined.arg(format!("WORKER={}", program.display()));
    confined
        .arg("-D")
        .arg(format!("FOLDER={}", folder.display()));
    confined.arg(&program);
    let (free, confined) = (learned(Command::new(&program)), learned(confined));
    drop(other.stdin.take());
    other.wait()?;
    let free = free?;
    for known in FREELY_KNOWN {
        let asks = free.iter().any(|line| line == known);
        assert!(asks, "the probe cannot tell {known}: {free:?}");
    }
    confined
}
