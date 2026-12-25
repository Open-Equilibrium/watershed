#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use liquid_core::{Ask, LocalModel, ModelFailure, ModelInfo, ModelState, Progress, Question};
use liquid_model_runtime::{Confinement, LlamaModel, Memory, Pressure, Setup, Source};
use sha2::{Digest, Sha256};

const PATIENCE: Duration = Duration::from_secs(20);
const SOON: Duration = Duration::from_millis(5);
const WHOLE: usize = 300_000;
const SPEAKS: &str = r#"
say() {
  size=${#1}
  printf "\\000\\000\\$(printf %03o $((size / 256)))\\$(printf %03o $((size % 256)))%s" "$1"
}
hear() {
  set -- $(dd bs=1 count=4 2>/dev/null | od -An -tu1)
  [ $# = 4 ] || exit 0
  dd bs=1 count=$((($2 * 256 + $3) * 256 + $4)) >/dev/null 2>/dev/null
}
ready() { say '{"status":"ready","labels":["A","B","C"]}'; }
"#;
const DECIDES: &str =
    r#"ready; while hear; do say '{"status":"scores","scores":[9.0,1.0,0.0]}'; done"#;

fn content() -> Vec<u8> {
    (0..WHOLE).map(|at| (at % 251) as u8).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Serves {
    Whole,
    Only(usize),
    ThenWaits(usize),
    WithoutRanges,
    Other,
}

struct Site {
    url: String,
    serves: Arc<Mutex<Serves>>,
    ranges: Arc<Mutex<Vec<Option<usize>>>>,
}

impl Site {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.gguf", listener.local_addr().unwrap());
        let serves = Arc::new(Mutex::new(Serves::Whole));
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let (now, asked) = (serves.clone(), ranges.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let serves = *now.lock().unwrap();
                let asked = asked.clone();
                thread::spawn(move || serve(&stream.unwrap(), serves, &asked));
            }
        });
        Self {
            url,
            serves,
            ranges,
        }
    }

    fn serves(&self, serves: Serves) {
        *self.serves.lock().unwrap() = serves;
    }

    fn ranges(&self) -> Vec<Option<usize>> {
        self.ranges.lock().unwrap().clone()
    }
}

fn serve(mut stream: &TcpStream, serves: Serves, asked: &Mutex<Vec<Option<usize>>>) {
    let lines = BufReader::new(stream).lines().map(Result::unwrap);
    let head: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
    let from = head.iter().find_map(|line| {
        let line = line.to_ascii_lowercase();
        let from = line.strip_prefix("range: bytes=")?.strip_suffix('-')?;
        from.parse::<usize>().ok()
    });
    asked.lock().unwrap().push(from);
    let mut whole = content();
    if serves == Serves::Other {
        whole.reverse();
    }
    let from = from.filter(|_| serves != Serves::WithoutRanges);
    let first = from.unwrap_or(0);
    let status = match from {
        Some(from) => format!(
            "206 Partial Content\r\nContent-Range: bytes {from}-{}/{WHOLE}",
            WHOLE - 1
        ),
        None => "200 OK".into(),
    };
    let length = WHOLE - first;
    let head = format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\r\n");
    let end = match serves {
        Serves::Only(bytes) | Serves::ThenWaits(bytes) => first + bytes,
        _ => WHOLE,
    };
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&whole[first..end]);
    if matches!(serves, Serves::ThenWaits(_)) {
        let _ = BufReader::new(stream).lines().next();
    }
}

struct Room(Arc<Mutex<Pressure>>);

impl Memory for Room {
    fn whole(&self) -> u64 {
        16 << 30
    }

    fn pressure(&self) -> Pressure {
        *self.0.lock().unwrap()
    }
}

struct Mac {
    folder: PathBuf,
    site: Site,
    pressure: Arc<Mutex<Pressure>>,
    bytes: u64,
    least_memory: u64,
    only_https: bool,
    rest: Duration,
}

type Heard = Arc<(Mutex<Vec<ModelState>>, Condvar)>;

struct Model {
    model: Arc<LlamaModel>,
    heard: Heard,
}

impl Mac {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("liquid-model-{}-{next}", std::process::id());
        let folder = std::env::temp_dir().canonicalize().unwrap().join(name);
        fs::create_dir_all(&folder).unwrap();
        let mac = Self {
            folder,
            site: Site::new(),
            pressure: Arc::new(Mutex::new(Pressure::None)),
            bytes: WHOLE as u64,
            least_memory: 8 << 30,
            only_https: false,
            rest: PATIENCE,
        };
        mac.helper(DECIDES);
        mac
    }

    fn helper(&self, does: &str) {
        let program = self.folder.join("helper");
        let started = self.folder.join("started");
        let script = format!(
            "#!/bin/sh\necho x >> '{}'\n{SPEAKS}\n{does}\n",
            started.display()
        );
        let new = self.folder.join("helper.new");
        fs::write(&new, script).unwrap();
        fs::set_permissions(&new, fs::Permissions::from_mode(0o700)).unwrap();
        fs::rename(new, program).unwrap();
    }

    fn starts(&self) -> usize {
        fs::read_to_string(self.folder.join("started")).map_or(0, |text| text.lines().count())
    }

    fn file(&self) -> PathBuf {
        self.folder.join("models/model.gguf")
    }

    fn part(&self) -> PathBuf {
        self.folder.join("models/model.gguf.part")
    }

    fn has_the_file(&self, bytes: &[u8]) {
        fs::create_dir_all(self.folder.join("models")).unwrap();
        fs::write(self.file(), bytes).unwrap();
    }

    fn press(&self, pressure: Pressure) {
        *self.pressure.lock().unwrap() = pressure;
    }

    fn model(&self) -> Model {
        let sum = Sha256::digest(content());
        let model = Arc::new(LlamaModel::new(Setup {
            folder: self.folder.join("models"),
            source: Source {
                url: self.site.url.clone(),
                name: "model.gguf".into(),
                bytes: self.bytes,
                sha256: sum.iter().map(|byte| format!("{byte:02x}")).collect(),
            },
            info: ModelInfo {
                name: "Model".into(),
                maker: "Maker".into(),
                license: "Apache-2.0".into(),
                license_url: "https://example.com/license".into(),
                source: "example.com".into(),
                bytes: self.bytes,
                memory: 4 << 30,
                update: None,
                millis_per_row: None,
            },
            least_memory: self.least_memory,
            program: self.folder.join("helper"),
            confinement: Confinement::UnconfinedForTests,
            memory: Box::new(Room(self.pressure.clone())),
            only_https: self.only_https,
            rest: self.rest,
            look_every: SOON,
        }));
        let heard = Heard::default();
        let (told, tells) = (heard.clone(), Arc::downgrade(&model));
        model.watch(Box::new(move || {
            if let Some(model) = tells.upgrade() {
                told.0.lock().unwrap().push(model.state());
                told.1.notify_all();
            }
        }));
        Model { model, heard }
    }
}

impl Drop for Mac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Model {
    fn becomes(&self, wanted: impl Fn(&ModelState) -> bool) -> ModelState {
        let (told, changed) = &*self.heard;
        let told = told.lock().unwrap();
        let still = |_: &mut Vec<ModelState>| !wanted(&self.model.state());
        let (told, waited) = changed.wait_timeout_while(told, PATIENCE, still).unwrap();
        assert!(!waited.timed_out(), "{:?}", *told);
        self.model.state()
    }

    fn loads(&self) -> ModelState {
        let (told, changed) = &*self.heard;
        let before = told.lock().unwrap().len();
        self.model.load();
        let loads = |told: &mut Vec<ModelState>| {
            let now = told[before..].last();
            now.is_none_or(|now| matches!(now, ModelState::Loading(_) | ModelState::Checking))
        };
        let told = told.lock().unwrap();
        let (told, waited) = changed.wait_timeout_while(told, PATIENCE, loads).unwrap();
        assert!(!waited.timed_out(), "{:?}", *told);
        *told.last().unwrap()
    }

    fn told(&self) -> Vec<ModelState> {
        self.heard.0.lock().unwrap().clone()
    }

    fn decides(&self) -> Result<u8, ModelFailure> {
        let question = Question {
            field: "Priority".into(),
            options: vec!["High".into(), "Low".into()],
        };
        let ask = Ask {
            instruction: String::new(),
            row: vec![("Title".into(), "Export hangs".into())],
            examples: Vec::new(),
            questions: vec![question],
        };
        let answers = self.model.decide(&ask)?;
        Ok(answers[0].percents[0])
    }

    fn helper_ends(&self) {
        let began = std::time::Instant::now();
        while self.model.helper_id().is_some() {
            assert!(began.elapsed() < PATIENCE, "the helper runs on");
            thread::yield_now();
        }
    }
}

fn mode(path: PathBuf) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_downloaded_model_is_checked_and_tried_before_it_is_ready() {
    let mac = Mac::new();
    let model = mac.model();
    assert_eq!(model.model.state(), ModelState::Missing);
    assert_eq!(model.loads(), ModelState::Ready);
    assert!(model.told().contains(&ModelState::Checking));
    assert_eq!(mac.starts(), 1);
    assert_eq!(fs::read(mac.file()).unwrap(), content());
    assert_eq!(
        (mode(mac.file()), mode(mac.folder.join("models"))),
        (0o400, 0o700)
    );
    assert!(!mac.part().exists());
    assert_eq!(model.decides(), Ok(100));
    assert_eq!(mac.starts(), 1);
    assert!(model.model.info().millis_per_row.is_some());
}

#[test]
fn a_mac_whose_graphics_chip_the_model_cannot_use_is_told_so_before_a_row_waits() {
    for does in [r#"say '{"status":"no_graphics"}'"#, "kill -ABRT $$"] {
        let mac = Mac::new();
        mac.helper(does);
        let model = mac.model();
        assert_eq!(model.loads(), ModelState::NoGraphics);
        assert!(model.decides().is_err());
    }
}

#[test]
fn a_trial_that_fails_while_memory_is_short_does_not_blame_the_graphics_chip() {
    let mac = Mac::new();
    mac.has_the_file(&content());
    mac.helper(r#"while [ ! -e "$0.go" ]; do :; done; say '{"status":"no_graphics"}'"#);
    let model = mac.model();
    thread::scope(|scope| {
        let decided = scope.spawn(|| model.decides());
        while model.model.helper_id().is_none() {
            thread::yield_now();
        }
        mac.press(Pressure::Some);
        fs::write(mac.folder.join("helper.go"), "").unwrap();
        assert_eq!(decided.join().unwrap(), Err(ModelFailure::Missing));
    });
    assert_eq!(model.model.state(), ModelState::WaitsForMemory);
}

#[test]
fn a_broken_download_goes_on_where_it_stopped() {
    let mac = Mac::new();
    mac.site.serves(Serves::Only(100_000));
    let model = mac.model();
    let kept = |loaded| {
        ModelState::Interrupted(Progress {
            loaded,
            total: WHOLE as u64,
            seconds_left: None,
        })
    };
    assert_eq!(model.loads(), kept(100_000));
    let again = mac.model();
    assert_eq!(again.model.state(), kept(100_000));
    mac.site.serves(Serves::Whole);
    assert_eq!(again.loads(), ModelState::Ready);
    assert_eq!(mac.site.ranges(), [None, Some(100_000)]);
}

#[test]
fn a_server_that_starts_over_is_followed() {
    let mac = Mac::new();
    mac.site.serves(Serves::Only(100_000));
    let model = mac.model();
    model.loads();
    mac.site.serves(Serves::WithoutRanges);
    assert_eq!(model.loads(), ModelState::Ready);
    assert_eq!(fs::read(mac.file()).unwrap(), content());
}

#[test]
fn a_paused_download_keeps_its_part_and_a_removed_one_keeps_nothing() {
    let mac = Mac::new();
    mac.site.serves(Serves::ThenWaits(100_000));
    let model = mac.model();
    model.model.load();
    let began = std::time::Instant::now();
    while fs::metadata(mac.part()).map_or(0, |part| part.len()) < 100_000 {
        assert!(began.elapsed() < PATIENCE, "nothing is loaded");
        thread::yield_now();
    }
    model.model.pause();
    let paused = model.becomes(|state| matches!(state, ModelState::Paused(_)));
    assert!(matches!(paused, ModelState::Paused(at) if at.loaded == 100_000));
    model.model.remove();
    model.becomes(|state| *state == ModelState::Missing);
    assert!(!mac.part().exists());
    mac.site.serves(Serves::Whole);
    assert_eq!(model.loads(), ModelState::Ready);
    model.model.remove();
    model.becomes(|state| *state == ModelState::Missing);
    assert!(!mac.file().exists());
    assert_eq!(model.model.helper_id(), None);
}

#[test]
fn a_file_that_is_not_the_expected_one_never_reaches_the_helper() {
    let mac = Mac::new();
    mac.site.serves(Serves::Other);
    let model = mac.model();
    assert_eq!(model.loads(), ModelState::WrongFile);
    assert!(!mac.part().exists() && !mac.file().exists());

    let mut other = content();
    other[WHOLE / 2] ^= 1;
    mac.has_the_file(&other);
    let model = mac.model();
    assert_eq!(model.model.state(), ModelState::Ready);
    assert_eq!(model.decides(), Err(ModelFailure::Missing));
    assert_eq!(model.model.state(), ModelState::WrongFile);
    assert!(!mac.file().exists());

    let elsewhere = mac.folder.join("elsewhere.gguf");
    fs::write(&elsewhere, content()).unwrap();
    symlink(&elsewhere, mac.file()).unwrap();
    assert_eq!(mac.model().model.state(), ModelState::WrongFile);
    assert_eq!(fs::read(&elsewhere).unwrap(), content());
    assert_eq!(mac.starts(), 0);
}

#[test]
fn a_part_behind_a_link_is_not_written_to() {
    let mac = Mac::new();
    let elsewhere = mac.folder.join("elsewhere");
    fs::write(&elsewhere, "kept").unwrap();
    fs::create_dir_all(mac.folder.join("models")).unwrap();
    symlink(&elsewhere, mac.part()).unwrap();
    let model = mac.model();
    assert!(matches!(model.loads(), ModelState::Interrupted(_)));
    assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "kept");
}

#[test]
fn nothing_is_downloaded_without_https_room_or_enough_memory() {
    let mut mac = Mac::new();
    mac.only_https = true;
    assert!(matches!(mac.model().loads(), ModelState::Interrupted(_)));
    mac.only_https = false;
    mac.bytes = 1 << 60;
    assert!(matches!(mac.model().loads(), ModelState::NoSpace { needs, free } if needs > free));
    mac.least_memory = 32 << 30;
    let model = mac.model();
    let little = ModelState::TooLittleMemory {
        needs: 32 << 30,
        has: 16 << 30,
    };
    model.model.load();
    assert_eq!(model.model.state(), little);
    assert_eq!(mac.site.ranges(), []);
}

#[test]
fn a_row_waits_for_free_memory_and_the_model_goes_on_by_itself() {
    let mac = Mac::new();
    mac.has_the_file(&content());
    let model = mac.model();
    mac.press(Pressure::Some);
    assert_eq!(model.decides(), Err(ModelFailure::Missing));
    assert_eq!(model.model.state(), ModelState::WaitsForMemory);
    assert_eq!(mac.starts(), 0);
    mac.press(Pressure::None);
    model.becomes(|state| *state == ModelState::Ready);
    assert_eq!(model.decides(), Ok(100));
    mac.press(Pressure::Some);
    assert_eq!(model.decides(), Ok(100));
    mac.press(Pressure::Critical);
    model.helper_ends();
    assert_eq!(model.decides(), Err(ModelFailure::Missing));
}

#[test]
fn a_row_that_is_decided_when_memory_runs_out_waits_instead_of_failing() {
    let mac = Mac::new();
    mac.has_the_file(&content());
    mac.helper("ready; hear; hear");
    let model = mac.model();
    thread::scope(|scope| {
        let decided = scope.spawn(|| model.decides());
        while model.model.helper_id().is_none() {
            thread::yield_now();
        }
        mac.press(Pressure::Critical);
        assert_eq!(decided.join().unwrap(), Err(ModelFailure::Missing));
    });
    assert_eq!(model.model.state(), ModelState::WaitsForMemory);
}

#[test]
fn a_canceled_row_ends_the_helper_and_the_next_one_starts_it_again() {
    let mac = Mac::new();
    mac.has_the_file(&content());
    mac.helper("ready; hear; hear");
    let model = mac.model();
    thread::scope(|scope| {
        let decided = scope.spawn(|| model.decides());
        while model.model.helper_id().is_none() {
            thread::yield_now();
        }
        model.model.cancel();
        assert_eq!(decided.join().unwrap(), Err(ModelFailure::Canceled));
    });
    assert_eq!(model.model.helper_id(), None);
    mac.helper(DECIDES);
    assert_eq!(model.decides(), Ok(100));
}

#[test]
fn a_helper_that_ends_or_answers_nonsense_fails_the_row_and_the_next_row_gets_a_new_one() {
    let mac = Mac::new();
    mac.has_the_file(&content());
    let model = mac.model();
    for does in [
        "",
        "ready; hear",
        "ready; hear; say '{'",
        r#"ready; hear; say '{"status":"scores","scores":[9.0]}'"#,
        r#"ready; hear; say '{"status":"too_long"}'"#,
        r#"say '{"status":"ready","labels":["b","A"]}'; hear"#,
        "printf '\\377\\377\\377\\377'",
    ] {
        mac.helper(does);
        assert!(
            matches!(model.decides(), Err(ModelFailure::Stopped(_))),
            "{does}"
        );
    }
    mac.helper(DECIDES);
    assert_eq!(model.decides(), Ok(100));
    assert_eq!(model.model.state(), ModelState::Ready);
}

#[test]
fn a_model_that_nobody_asks_ends_its_helper() {
    let mut mac = Mac::new();
    mac.rest = Duration::from_millis(50);
    mac.has_the_file(&content());
    let model = mac.model();
    assert_eq!(model.decides(), Ok(100));
    model.helper_ends();
    assert_eq!(model.model.state(), ModelState::Ready);
    assert_eq!(model.decides(), Ok(100));
    assert_eq!(mac.starts(), 2);
}

#[test]
fn two_liquids_of_one_account_run_the_model_one_after_the_other() {
    let mac = Mac::new();
    mac.has_the_file(&content());
    let (first, second) = (mac.model(), mac.model());
    assert_eq!(first.decides(), Ok(100));
    assert_eq!(second.decides(), Err(ModelFailure::Missing));
    assert_eq!(second.model.state(), ModelState::WaitsForMemory);
    assert_eq!(mac.starts(), 1);
    drop(first);
    second.becomes(|state| *state == ModelState::Ready);
    assert_eq!(second.decides(), Ok(100));
}
