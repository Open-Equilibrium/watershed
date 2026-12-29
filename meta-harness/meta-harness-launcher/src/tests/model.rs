use std::fmt::Write as _;
use std::fs::{self, File};
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::time::Duration;

use super::disk::{self, Cut};
use super::fake::{
    DATABASE, FOLDER, HOME, ROOT, Root, T3_DATABASE, T3_LOG, VERB, VERSION, end_at_last, files,
    heard, was_given_its_home,
};
use crate::installation::{program_in, version_of};
use crate::{FromVersion, Limits, ToVersion};

const SEEDS: u64 = 80;
const ROUNDS: usize = 5;
const FIRST: &str = "MODEL_FIRST";
const BY_HAND: &str = "MODEL_BY_HAND";
const REFUSED: i32 = 4;
const RUNS_ALREADY: i32 = 8;
const PROGRAM: &str = "tests::model::a_modelled_version";
const THEIRS: [&str; 5] = [
    "prefix/bin/tool",
    "prefix/lib/notes",
    "prefix/versions/notes",
    "prefix/versions/1.0.0/notes",
    "prefix/versions/2.0.0_1/notes",
];
const FATES: [&str; 11] = [
    "fails",
    "fails half migrated",
    "crashes",
    "hangs",
    "fails after it began",
    "fails after it began",
    "fails after it began",
    "fails after it recorded",
    "ignores its stop after it began",
    "works",
    "works",
];

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((mixed ^ (mixed >> 31)) % limit as u64).unwrap()
    }

    fn one_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }
}

struct Model {
    root: Root,
    random: Random,
    story: String,
    newest: usize,
    running: [File; 2],
}

#[test]
fn whatever_happens_one_version_works_on_databases_that_fit_it() {
    let every = |first: usize| {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::model::every_fourth_seed", "--nocapture"])
            .env(FIRST, first.to_string())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let parts = [0, 1, 2, 3].map(every);
    for ended in parts.map(|part| part.wait_with_output().unwrap()) {
        let told = String::from_utf8_lossy(&ended.stderr);
        assert!(ended.status.success(), "{told}");
    }
}

#[tokio::test]
async fn every_fourth_seed() {
    let Ok(first) = std::env::var(FIRST) else {
        return;
    };
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(600));
        std::process::exit(70)
    });
    for seed in (first.parse().unwrap()..SEEDS).step_by(4) {
        Model::new(seed).play().await;
    }
}

impl Model {
    fn new(seed: u64) -> Self {
        let root = Root::new();
        for file in [DATABASE, T3_DATABASE, T3_LOG] {
            root.put(file, "0 0");
        }
        fs::remove_file(root.path(super::fake::LOG)).unwrap();
        root.put("written", "0");
        for file in THEIRS {
            root.put(file, "theirs");
        }
        disk::cut_after(&root.0, None);
        if seed % 8 >= 4 {
            disk::like_windows(&root.0);
        }
        Self {
            random: Random(seed),
            story: format!("seed {seed}"),
            newest: 0,
            running: ["managed", "running"].map(|name| File::create(root.path(name)).unwrap()),
            root,
        }
    }

    async fn play(mut self) {
        self.install(false);
        for _ in 0..ROUNDS {
            let state = self.root.state();
            let kept = state.way_back(&self.root.path(HOME)).is_ok() && !state.is_updating();
            match self.random.below(8) {
                _ if kept && self.random.one_in(2) => self.go_back(),
                0 => self.install(false),
                1 | 2 => {
                    for _ in 0..=self.random.below(8) {
                        self.install(true);
                    }
                }
                3 => self.uninstall(),
                4 => self.serve_by_hand().await,
                _ => self.update().await,
            }
            if !self.random.one_in(3) {
                self.works().await;
            }
        }
        self.works().await;
    }

    fn told(&mut self, what: &str) {
        write!(self.story, "\n  {what}").unwrap();
    }

    fn cut(&mut self, steps: usize, renames: usize) -> Cut {
        let cut = if self.random.one_in(4) {
            Cut::Steps(self.random.below(steps))
        } else {
            Cut::BeforeRename(self.random.below(renames))
        };
        disk::cut_after(&self.root.0, Some(cut));
        cut
    }

    fn is_interrupted(&self) -> bool {
        let state = self.root.installation().state().unwrap();
        state.is_some_and(|state| state.update.is_some())
    }

    fn all_ended(&self) {
        for lock in &self.running {
            lock.lock().unwrap();
            lock.unlock().unwrap();
        }
    }

    fn power_on(&mut self) {
        self.all_ended();
        disk::lose(&self.root.0, |limit| self.random.below(limit));
    }

    fn install(&mut self, cut: bool) {
        if !self.is_interrupted() {
            let _ = fs::remove_file(self.root.path("agreed"));
        }
        if self.newest == 0 || !self.random.one_in(3) {
            self.newest += 1;
        }
        let version = format!("1.{}.0", self.newest);
        if cut {
            let cut = self.cut(60, 5);
            let installed = self.root.install(&version, "");
            self.told(&format!(
                "install {version} cut after {cut:?}: {installed:?}"
            ));
            return self.power_on();
        }
        let (interrupted, before) = (self.is_interrupted(), self.beside());
        let installed = self.root.install(&version, "");
        self.told(&format!("install {version}: {installed:?}"));
        if interrupted {
            assert!(installed.is_err(), "{}", self.story);
            assert_eq!(self.beside(), before, "{}", self.story);
        } else {
            let launcher = format!("launcher {version}");
            assert_eq!(
                installed.map(|_| self.beside()),
                Ok([Some(launcher.clone()), Some(launcher)]),
                "{}",
                self.story
            );
        }
    }

    fn uninstall(&mut self) {
        let held = self.root.held();
        if self.is_interrupted() {
            return assert!(held.check_removal().is_err(), "{}", self.story);
        }
        let cut = self.random.one_in(2).then(|| self.cut(30, 1));
        let removed = held.check_removal().and_then(|()| held.remove());
        self.told(&format!("uninstall cut after {cut:?}: {removed:?}"));
        if cut.is_some() {
            self.power_on();
        } else {
            let stay = files(&self.root.installation().versions());
            assert_eq!(stay, ["1.0.0", "2.0.0_1", "notes"], "{}", self.story);
            assert_eq!(self.beside(), [None, None], "{}", self.story);
        }
        self.install(false);
    }

    async fn update(&mut self) {
        self.newest += 1;
        let version = format!("1.{}.0", self.newest);
        let to = self.root.place(&version, "");
        let fate = FATES[self.random.below(FATES.len())];
        let undo = if self.random.one_in(4) {
            "undo fails\n"
        } else {
            ""
        };
        let settle = if self.random.one_in(8) {
            "settle fails\n"
        } else {
            ""
        };
        let log = if self.random.one_in(2) {
            "removes the log\n"
        } else {
            ""
        };
        self.root.put("ask", &to);
        let cut = (!self.random.one_in(3)).then(|| self.cut(45, 9));
        let stop = self.random.one_in(4).then(|| self.random.below(7));
        let interrupt = stop.map_or_else(String::new, |lines| format!("stop after {lines}"));
        self.root
            .put("fate", &format!("{fate}\n{undo}{settle}{log}{interrupt}"));
        let hand = (cut.is_none() && self.random.one_in(2)).then(|| self.random.below(7));
        self.told(&format!(
            "update to {to}, {fate} {undo:?}{settle:?}{log:?}, cut after {cut:?}, stop after {stop:?}, by hand after {hand:?}"
        ));
        let ended = self.run(stop, hand).await;
        self.told(&format!("ended {ended:?} with {:?}", self.root.log()));
        let state = self.root.installation().state();
        let tried = state.ok().flatten().filter(|state| {
            let last = state.last.as_ref();
            last.is_some_and(|last| last.to == version)
        });
        if let (None, Some(state)) = (cut, tried) {
            let mut left = files(&self.root.installation().versions());
            left.retain(|name| name.starts_with("1.") && name.contains('_'));
            left.retain(|name| *name != state.current && Some(name) != state.previous.as_ref());
            assert!(left.is_empty(), "{left:?} left\n{}", self.story);
        }
        if cut.is_some() {
            self.power_on();
        }
    }

    fn go_back(&mut self) {
        self.all_ended();
        let copy = self
            .root
            .read("home/t3/userdata/before-update/statev2.sqlite");
        let cut = self.random.one_in(2).then(|| self.cut(12, 3));
        let begun = self
            .root
            .installation()
            .go_back_at_the_next_start(&self.root.path(HOME));
        self.told(&format!("go back cut after {cut:?}: {begun:?}"));
        if cut.is_some() {
            self.power_on();
        } else {
            assert!(begun.is_ok(), "{}", self.story);
        }
        if self.is_interrupted() {
            let written = copy.unwrap().split(' ').nth(1).unwrap().to_owned();
            self.root.put("written", &written);
        }
    }

    async fn serve_by_hand(&mut self) {
        let interrupted = self.is_interrupted();
        let state = self.root.state();
        let previous = state.previous.filter(|_| self.random.one_in(2));
        let expected = if interrupted || previous.is_some() {
            REFUSED
        } else {
            7
        };
        let folder = previous.unwrap_or(state.current);
        let ended = self.by_hand(&folder).await;
        self.told(&format!("{folder} served by hand: {ended:?}"));
        assert_eq!(self.root.read("broken"), None, "{}", self.story);
        assert_eq!(ended, Some(expected), "{}", self.story);
    }

    async fn by_hand(&self, folder: &str) -> Option<i32> {
        let served = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", PROGRAM, "--nocapture"])
            .env(VERB, "serve")
            .env(VERSION, version_of(folder))
            .env(FOLDER, folder)
            .env(ROOT, &self.root.0)
            .env(BY_HAND, "")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .kill_on_drop(true)
            .status();
        served.await.unwrap().code()
    }

    async fn run(&self, stop: Option<usize>, hand: Option<usize>) -> Result<i32, String> {
        let _ = fs::remove_file(self.root.path("log"));
        let stopped = async {
            while stop.is_none_or(|lines| self.root.log().len() < lines) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        };
        let limits = Limits {
            stop: Duration::from_secs(1),
            settle: Duration::from_secs(20),
            trial: Duration::from_millis(400),
        };
        let over = std::cell::Cell::new(false);
        let by_hand = async {
            let Some(lines) = hand else {
                return;
            };
            self.root.put("by hand", "");
            while self.root.log().len() < lines && !over.get() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            let ended = self.by_hand(&self.root.state().current).await;
            let expected = [Some(7), Some(REFUSED), Some(RUNS_ALREADY)];
            assert!(
                expected.contains(&ended),
                "by hand {ended:?}\n{}",
                self.story
            );
        };
        let run = async {
            let ended = self.root.launch_as(PROGRAM, limits, stopped).await;
            while self.root.installation().hold().is_err() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            over.set(true);
            ended
        };
        let run = async { tokio::join!(run, by_hand).0 };
        let limit = Duration::from_secs(20);
        let ended = tokio::time::timeout(limit, run).await;
        let _ = fs::remove_file(self.root.path("by hand"));
        ended.unwrap_or_else(|_| panic!("{} hangs with {:?}", self.story, self.root.log()))
    }

    async fn works(&mut self) {
        self.all_ended();
        let _ = fs::remove_file(self.root.path("ask"));
        self.root.put("fate", "");
        let ended = self.run(None, None).await;
        let log = self.root.log();
        self.told(&format!("then {ended:?} with {log:?}"));
        assert_eq!(self.root.read("broken"), None, "{}", self.story);
        assert_eq!(ended, Ok(7), "{}", self.story);
        let state = self.root.state();
        assert!(state.update.is_none(), "{}", self.story);
        let version = state.current.split('_').next().unwrap();
        assert_eq!(
            log.last(),
            Some(&format!("{version} serve")),
            "{}",
            self.story
        );
        for program in self.beside() {
            let program = program.unwrap_or_default();
            assert!(program.starts_with("launcher 1."), "{}", self.story);
        }
        for file in THEIRS {
            assert_eq!(
                self.root.read(file).as_deref(),
                Some("theirs"),
                "{}",
                self.story
            );
        }
    }

    fn beside(&self) -> [Option<String>; 2] {
        ["liq", "meta"]
            .map(|name| fs::read_to_string(program_in(&self.root.path("prefix"), name)).ok())
    }
}

struct Modelled {
    root: ManuallyDrop<Root>,
    version: usize,
}

impl Modelled {
    fn breaks(&self, what: &str) -> ! {
        self.root
            .put("broken", &format!("1.{}.0: {what}", self.version));
        std::process::exit(9)
    }

    fn databases(&self) -> (usize, usize) {
        let main = self.root.read(DATABASE).unwrap_or_default();
        let logs = self.root.read(T3_LOG).unwrap_or_else(|| main.clone());
        if self.root.read(T3_DATABASE).as_ref() != Some(&main) || logs != main {
            self.breaks("the databases are not of one time");
        }
        let numbers: Vec<usize> = main.split(' ').filter_map(|n| n.parse().ok()).collect();
        let [schema, written] = numbers[..] else {
            self.breaks("the databases are damaged");
        };
        for file in files(&self.root.path("home/t3/userdata")) {
            let newer = file
                .strip_prefix("new.sqlite-")
                .and_then(|n| n.parse().ok());
            if newer.is_some_and(|version: usize| version > self.version) {
                self.breaks("a database of a newer version is left");
            }
        }
        if schema > self.version {
            self.breaks("the databases are of a newer version");
        }
        if Some(written.to_string()) != self.root.read("written") {
            self.breaks("written work is lost");
        }
        (schema, written)
    }

    fn write(&self, written: usize) {
        let text = format!("{} {written}", self.version);
        for file in [DATABASE, T3_DATABASE, T3_LOG] {
            self.root.put(file, &text);
        }
        self.root.put("written", &written.to_string());
    }

    fn say(message: &FromVersion) {
        println!("\n{}", serde_json::to_string(message).unwrap());
    }

    fn fails() -> ! {
        let reason = "fate.".to_owned();
        Self::say(&FromVersion::Failed { reason });
        std::process::exit(1)
    }
}

#[test]
fn a_modelled_version() {
    let Ok(verb) = std::env::var(VERB) else {
        return;
    };
    end_at_last();
    let by_hand = std::env::var_os(BY_HAND).is_some();
    let name = std::env::var(VERSION).unwrap();
    let fake = Modelled {
        root: ManuallyDrop::new(Root(PathBuf::from(std::env::var_os(ROOT).unwrap()))),
        version: name.split('.').nth(1).unwrap().parse().unwrap(),
    };
    if !by_hand {
        let log = fake.root.path("log");
        let mut log = File::options().create(true).append(true).open(log).unwrap();
        std::io::Write::write_all(&mut log, format!("{name} {verb}\n").as_bytes()).unwrap();
    }
    let running = File::options()
        .write(true)
        .open(fake.root.path("running"))
        .unwrap();
    let fate = fake.root.read("fate").unwrap_or_default();
    let fated = |what: &str| fate.lines().any(|line| line == what);
    let hangs = || while heard().is_some() {};
    if verb == "settle" || verb == "undo" {
        assert!(was_given_its_home(&fake.root));
        running.lock().unwrap();
        let copy = fake
            .root
            .read("home/t3/userdata/before-update/statev2.sqlite");
        let written =
            |text: Option<String>| text.and_then(|text| text.split(' ').nth(1).map(str::to_owned));
        let live = written(fake.root.read(T3_DATABASE));
        let begun = verb == "undo" && (copy.is_none() || written(copy) != live);
        let agreed = fake.root.read("agreed") == Some(name.clone());
        let fails = fated(&format!("{verb} fails")) && !agreed;
        if verb == "undo" && !begun && !fails {
            fake.root.put("agreed", &name);
        }
        let stop = fate
            .lines()
            .find_map(|line| line.strip_prefix("stop after "));
        if stop.is_some_and(|lines| fake.root.log().len() >= lines.parse().unwrap()) {
            loop {
                std::thread::park();
            }
        }
        std::process::exit(i32::from(begun || fails));
    }
    let managed = File::options()
        .write(true)
        .open(fake.root.path("managed"))
        .unwrap();
    if !by_hand && managed.try_lock().is_err() {
        fake.breaks("two versions run");
    }
    if running.try_lock().is_err() {
        if by_hand || fake.root.read("by hand").is_some() {
            std::process::exit(RUNS_ALREADY);
        }
        fake.breaks("another version runs");
    }
    let own = std::env::var(FOLDER).unwrap();
    let own = program_in(&fake.root.installation().versions().join(own), "meta");
    if verb == "serve" && fake.root.installation().may_serve(&own).is_err() {
        std::process::exit(REFUSED);
    }
    if fake.root.read("agreed").as_ref() == Some(&name) {
        fake.breaks("it runs again although it was undone");
    }
    for program in ["meta", "liq", "launcher"] {
        let file = if program == "launcher" {
            "meta-launcher"
        } else {
            program
        };
        let installation = fake.root.installation();
        let folder = fake.root.state();
        let folder = match (&*verb, folder.update) {
            ("try", Some(update)) => update.to,
            _ => folder.current,
        };
        let there = installation.program(&folder, file).map(fs::read_to_string);
        if !matches!(there, Ok(Ok(text)) if text == format!("{program} {name}")) {
            fake.breaks("the version is not whole");
        }
    }
    let (_, written) = fake.databases();
    if verb == "try" {
        fake.root.check_trial().unwrap();
        if fated("fails half migrated") {
            fake.root.put(DATABASE, "half");
            Modelled::fails();
        }
        fake.write(written);
        fake.root
            .put(&format!("home/t3/userdata/new.sqlite-{}", fake.version), "");
        if fated("removes the log") {
            fs::remove_file(fake.root.path(T3_LOG)).unwrap();
        }
        if fated("hangs") {
            return hangs();
        }
        if fated("crashes") {
            std::process::exit(3);
        }
        if fated("fails") {
            Modelled::fails();
        }
        Modelled::say(&FromVersion::Prepared);
        if heard() != Some(ToVersion::Open) {
            return;
        }
        if fated("fails after it recorded") {
            fake.write(written + 1);
            Modelled::fails();
        }
        if fated("fails after it began") {
            Modelled::fails();
        }
        if fated("ignores its stop after it began") {
            return std::thread::sleep(Duration::from_secs(60));
        }
        Modelled::say(&FromVersion::Ready);
    }
    let ask = fake.root.path("ask");
    if let (false, Ok(to)) = (by_hand, fs::read_to_string(&ask)) {
        fs::remove_file(ask).unwrap();
        Modelled::say(&FromVersion::Update {
            to,
            home: fake.root.path(HOME),
            databases: fake.root.databases(),
        });
        let _ = heard();
    } else if verb == "try" {
        while fake.root.state().update.is_some() {
            std::thread::yield_now();
        }
    }
    fake.write(written + 1);
    std::process::exit(7)
}
