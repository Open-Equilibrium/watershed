use std::fs::{self, OpenOptions};
use std::io::{BufRead, Write};
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::process::Command;

use super::disk;
use crate::installation::{Held, Phase, program_in, version_of};
use crate::{FromVersion, Installation, Launcher, Limits, State, ToVersion};

pub(super) const VERB: &str = "FAKE_VERB";
pub(super) const VERSION: &str = "FAKE_VERSION";
pub(super) const ROOT: &str = "FAKE_ROOT";

const LIMIT: Duration = Duration::from_secs(40);

pub(super) const FOLDER: &str = "FAKE_FOLDER";
pub(super) const HOME: &str = "home";
pub(super) const DATABASE: &str = "home/meta-harness.sqlite";
pub(super) const LOG: &str = "home/meta-harness.sqlite-wal";
pub(super) const T3_DATABASE: &str = "home/t3/userdata/statev2.sqlite";
pub(super) const T3_LOG: &str = "home/t3/userdata/statev2.sqlite-wal";
pub(super) const OWNER: &str = "home/t3/userdata/server-owner.sqlite";
pub(super) const NEW_DATABASE: &str = "home/t3/userdata/statev3.sqlite";

pub(super) struct Root(pub PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        disk::forget(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Root {
    pub fn new() -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("meta-launcher-{:016x}", u64::from_le_bytes(random));
        let root = Self(std::env::temp_dir().join(name));
        for file in [DATABASE, LOG, T3_DATABASE, T3_LOG] {
            root.put(file, "before");
        }
        root
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub fn put(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.path(name)).ok()
    }

    pub fn installation(&self) -> Installation {
        Installation::at(self.path("prefix"))
    }

    pub fn held(&self) -> Held {
        let limit = Instant::now() + LIMIT;
        loop {
            match self.installation().hold() {
                Ok(held) => return held,
                Err(error) => assert!(Instant::now() < limit, "{error}"),
            }
            std::thread::yield_now();
        }
    }

    pub fn does(&self, version: &str, what: &str) {
        self.put(&format!("does/{version}"), what);
    }

    pub fn download(&self, version: &str) -> PathBuf {
        let bundle = self.path("downloads").join(version);
        fs::create_dir_all(bundle.join("bin")).unwrap();
        for (name, text) in [
            ("meta", "meta"),
            ("liq", "liq"),
            ("meta-launcher", "launcher"),
        ] {
            let program = program_in(&bundle, name);
            fs::write(&program, format!("{text} {version}")).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(program, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        fs::write(bundle.join("bundle-info"), format!("{version}\nany\n")).unwrap();
        let t3 = bundle.join("lib/meta-harness/t3-0.1.18-any");
        fs::create_dir_all(&t3).unwrap();
        fs::copy(
            program_in(&bundle, "meta"),
            t3.join(format!("t3{}", std::env::consts::EXE_SUFFIX)),
        )
        .unwrap();
        bundle
    }

    pub fn place(&self, version: &str, does: &str) -> String {
        self.does(version, does);
        self.held().place(&self.download(version)).unwrap()
    }

    pub fn install(&self, version: &str, does: &str) -> Result<PathBuf, String> {
        self.does(version, does);
        self.held().install(&self.download(version))
    }

    pub fn state(&self) -> State {
        self.installation().state().unwrap().unwrap()
    }

    pub fn check_trial(&self) -> Result<(), String> {
        let installation = self.installation();
        let program = installation.program(&std::env::var(FOLDER).unwrap(), "meta")?;
        let home = self.path(HOME);
        let version = std::env::var(VERSION).unwrap();
        let own = format!(
            "t3/userdata/new.sqlite-{}",
            version.split('.').nth(1).unwrap()
        );
        let makes = [&crate::DATABASES[..], &["t3/userdata/statev3.sqlite", &own]].concat();
        installation.check_trial(&program, &home, &[&home, &home.join("t3/userdata")], &makes)
    }

    pub fn databases(&self) -> Vec<PathBuf> {
        vec![
            self.path(HOME),
            self.path("home/t3/userdata"),
            self.path("home/../home/t3/userdata"),
            self.path(HOME),
        ]
    }

    pub fn log(&self) -> Vec<String> {
        let log = match fs::read(self.path("log")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => panic!("Could not read the fake log: {error}"),
        };
        let end = log
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |i| i + 1);
        std::str::from_utf8(&log[..end])
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    pub async fn launch(&self, stop: impl Future<Output = ()>) -> Result<i32, String> {
        self.launch_within(Duration::from_secs(20), stop).await
    }

    pub async fn launch_within(
        &self,
        trial: Duration,
        stop: impl Future<Output = ()>,
    ) -> Result<i32, String> {
        let limits = Limits {
            stop: Duration::from_secs(20),
            settle: Duration::from_secs(20),
            trial,
        };
        self.launch_as("tests::fake::a_version", limits, stop).await
    }

    pub async fn launch_as(
        &self,
        program: &str,
        limits: Limits,
        stop: impl Future<Output = ()>,
    ) -> Result<i32, String> {
        let launcher = Launcher {
            installation: self.installation(),
            command: |folder: &str, verb: &str| {
                self.installation().program(folder, "meta")?;
                if disk::is_cut(&self.0) {
                    return Err("the power is off".to_owned());
                }
                let mut command = Command::new(std::env::current_exe().unwrap());
                command
                    .args(["--exact", program, "--nocapture", "--"])
                    .env(VERB, verb)
                    .env(VERSION, version_of(folder))
                    .env(FOLDER, folder)
                    .env(ROOT, &self.0);
                Ok(command)
            },
            limits,
        };
        let run = tokio::time::timeout(LIMIT, launcher.run(stop)).await;
        run.unwrap_or_else(|_| panic!("the launcher hangs after {:?}", self.log()))
    }

    pub async fn run(&self) -> Result<i32, String> {
        self.launch(std::future::pending()).await
    }
}

struct Fake {
    root: ManuallyDrop<Root>,
    version: String,
}

impl Fake {
    fn note(&self, what: &str) {
        let mut log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.path("log"))
            .unwrap();
        let record = format!("{} {what}\n", self.version);
        log.write_all(record.as_bytes()).unwrap();
    }

    fn say(&self, message: &FromVersion) {
        println!("\n{}", serde_json::to_string(message).unwrap());
    }
}

pub(super) fn was_given_its_home(root: &Root) -> bool {
    let given: Vec<_> = std::env::args_os()
        .skip_while(|arg| arg != "--home")
        .collect();
    given == ["--home".into(), root.path(HOME).into_os_string()]
}

pub(super) fn end_at_last() {
    std::thread::spawn(|| {
        std::thread::sleep(LIMIT * 2);
        std::process::exit(70)
    });
}

pub(super) fn heard() -> Option<ToVersion> {
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).unwrap();
    serde_json::from_str(&line).ok()
}

#[test]
fn a_version() {
    let Ok(verb) = std::env::var(VERB) else {
        return;
    };
    end_at_last();
    let fake = Fake {
        root: ManuallyDrop::new(Root(PathBuf::from(std::env::var_os(ROOT).unwrap()))),
        version: std::env::var(VERSION).unwrap(),
    };
    let does = fake.root.read(&format!("does/{}", fake.version)).unwrap();
    let does = |what: &str| does.lines().any(|line| line == what);
    fake.note(&verb);
    if verb == "undo" && does("hangs on undo") {
        loop {
            std::thread::park();
        }
    }
    if verb == "settle" || verb == "undo" {
        assert!(was_given_its_home(&fake.root));
        let compares = fake
            .root
            .read("home/t3/userdata/before-update/statev2.sqlite")
            .is_some();
        let refuses =
            does("never settles") || (verb == "undo" && (does("has begun threads") || !compares));
        std::process::exit(i32::from(refuses));
    }
    if verb == "try" {
        if does("backup mismatch") {
            fake.root.put(OWNER, "new database");
            fake.root.put(T3_LOG, "new work");
        }
        if does("changes existing WAL") {
            fake.root.put(T3_LOG, "latest");
            fake.note("changed WAL");
        }
        if does("skips verification") {
            fake.say(&FromVersion::Prepared);
            if heard() == Some(ToVersion::Open) {
                fake.note("opened");
            }
            std::process::exit(1);
        }
        if let Err(reason) = fake.root.check_trial() {
            fake.note("refused backup");
            if does("hangs") {
                while heard().is_some() {}
            }
            fake.say(&FromVersion::Failed { reason });
            std::process::exit(1);
        }
    }
    if does("changes the databases") {
        fake.root.put(DATABASE, "after");
        fake.root.put(NEW_DATABASE, "after");
        for log in [LOG, T3_LOG] {
            let _ = fs::remove_file(fake.root.path(log));
        }
    }
    if does("fails") {
        fake.say(&FromVersion::Failed {
            reason: "no room.".to_owned(),
        });
        std::process::exit(1);
    }
    if does("crashes") {
        std::process::exit(3);
    }
    if verb == "try" && !does("hangs") {
        fake.say(&FromVersion::Prepared);
        assert_eq!(heard(), Some(ToVersion::Open));
        let begun = fake
            .root
            .state()
            .update
            .is_some_and(|update| update.phase == Phase::Begun);
        fake.note(if begun { "begins" } else { "begins unrecorded" });
        if does("fails after it began") {
            fake.say(&FromVersion::Failed {
                reason: "no T3.".to_owned(),
            });
            std::process::exit(1);
        }
        fake.say(&FromVersion::Ready);
    }
    if does("ends") {
        if verb == "try" {
            while fake.root.state().update.is_some() {
                std::thread::yield_now();
            }
        }
        std::process::exit(7);
    }
    let asks = fake
        .root
        .read("ask")
        .filter(|_| fs::rename(fake.root.path("ask"), fake.root.path("asked")).is_ok());
    let asked = asks.is_some();
    if let Some(to) = asks {
        fake.say(&FromVersion::Update {
            to,
            home: if does("names no whole folder") {
                HOME.into()
            } else {
                fake.root.path(HOME)
            },
            databases: fake.root.databases(),
        });
        if let Some(ToVersion::Refused { reason }) = heard() {
            fake.note(&format!("refused: {reason}"));
            std::process::exit(7);
        }
    } else {
        while heard().is_some() {}
    }
    if asked && does("changes on its way out") {
        fake.root.put(DATABASE, "last words");
    }
    fake.note("stops");
    std::process::exit(0)
}

pub(super) fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn the_log_exposes_only_finished_records() {
    let root = Root::new();
    assert!(root.log().is_empty());
    root.put("log", "1 serve\n2 tr");
    assert_eq!(root.log(), ["1 serve"]);
    root.put("log", "1 serve\n2 try\n");
    assert_eq!(root.log(), ["1 serve", "2 try"]);
}

#[test]
#[should_panic(expected = "Could not read the fake log")]
fn an_unreadable_log_is_not_an_empty_log() {
    let root = Root::new();
    fs::create_dir(root.path("log")).unwrap();
    root.log();
}
