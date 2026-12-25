#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used)]

use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use liquid_bridge::api::session::AgentHost;
use liquid_bridge::harness::{Host, key};
use liquid_core::{AgentProfileId, Mutation, Template};
use serde_json::{Value, json};

const VIEW: &str = r#"
import { useAction, useQuery, useState } from "liquid:app";
import "./styles.css";
export default function View() {
  const names = useQuery("names") ?? [];
  const add = useAction("add");
  const [open, setOpen] = useState(false);
  const [bill, setBill] = useState("");
  return <main>
    <button onClick={() => setOpen(!open)}>Open</button>
    <button onClick={() => add({ name: "Drawn" })}>Add</button>
    <input type="file" accept=".txt" aria-label="Bill"
      onChange={async (event) => setBill(await event.target.files[0].text())} />
    {bill ? <section>{bill}</section> : null}
    {names.map((name) => <section>{name}</section>)}
    {open ? <section>Opened</section> : null}
  </main>;
}
"#;
const LOOK: &str = "section { height: 200px; background: #0a7f5a; color: white }";
const PASSPHRASE: &str = "throwaway";
const START: Duration = Duration::from_secs(60);
const SOON: Duration = Duration::from_secs(15);

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(None)) {
            return;
        }
        let _ = Command::new("/bin/kill")
            .arg(self.0.id().to_string())
            .status();
        let since = Instant::now();
        while matches!(self.0.try_wait(), Ok(None)) && since.elapsed() < SOON {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait_for<T>(what: &str, most: Duration, mut look: impl FnMut() -> Option<T>) -> T {
    let since = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(since.elapsed() < most, "waited {most:?} for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn done(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}{error}");
    text
}

impl Home {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/lqr-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let home = Self(path);
        for folder in ["Library/Keychains", "Library/Preferences", "tmp"] {
            fs::create_dir_all(home.0.join(folder)).unwrap();
        }
        home
    }

    fn command(&self, program: impl AsRef<Path>) -> Command {
        let mut command = Command::new(program.as_ref());
        command
            .current_dir(&self.0)
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("HOME", &self.0)
            .env("CFFIXED_USER_HOME", &self.0)
            .env("TMPDIR", self.0.join("tmp"))
            .env("LANG", "en_US.UTF-8")
            .env("META_HARNESS_HOME", self.0.join("meta"));
        for name in ["USER", "LOGNAME"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command
    }

    fn start(&self, mut command: Command, log: &str) -> Running {
        let log = File::create(self.0.join(log)).unwrap();
        command
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log);
        Running(command.spawn().unwrap())
    }

    fn app(&self) -> PathBuf {
        let built = std::env::var_os("LIQUID_APP").expect("LIQUID_APP names a built Liquid.app");
        let app = self.0.join("Liquid.app");
        done(
            &self
                .command("/bin/cp")
                .arg("-cR")
                .arg(built)
                .arg(&app)
                .output()
                .unwrap(),
        );
        let plist = app.join("Contents/Info.plist");
        for change in [
            &["-replace", "LSUIElement", "-bool", "true"][..],
            &[
                "-replace",
                "CFBundleIdentifier",
                "-string",
                "test.liquid.render",
            ],
            &["-remove", "CFBundleURLTypes"],
        ] {
            let mut plutil = self.command("/usr/bin/plutil");
            done(&plutil.args(change).arg(&plist).output().unwrap());
        }
        let mut sign = self.command("/usr/bin/codesign");
        done(
            &sign
                .args(["--force", "--sign", "-"])
                .arg(&app)
                .output()
                .unwrap(),
        );
        app
    }

    fn security(&self, args: &[&str]) -> Output {
        self.command("/usr/bin/security")
            .args(args)
            .output()
            .unwrap()
    }

    fn keep_key(&self, app: &Path, name: &str, key: &str) {
        let stray = self.security(&["default-keychain"]);
        assert!(!stray.status.success(), "HOME does not choose the keychain");
        let path = self.0.join("Library/Keychains/render.keychain-db");
        let path = path.to_str().unwrap();
        let signed = self
            .command("/usr/bin/codesign")
            .arg("-dvvv")
            .arg(app)
            .output();
        let signed = String::from_utf8(signed.unwrap().stderr).unwrap();
        let hash = signed.lines().find_map(|line| line.strip_prefix("CDHash="));
        let readers = format!("apple-tool:,cdhash:{}", hash.unwrap());
        let item = ["-s", "Liquid replica key", "-a", name];
        let add = [&["add-generic-password", "-A"], &item[..], &["-X", key]].concat();
        let allow = ["set-generic-password-partition-list", "-S", &readers];
        let allow = [&allow[..], &item, &["-k", PASSPHRASE]].concat();
        for args in [
            &["create-keychain", "-p", PASSPHRASE][..],
            &["list-keychains", "-s"],
            &["default-keychain", "-s"],
            &["set-keychain-settings"],
            &["unlock-keychain", "-p", PASSPHRASE],
            &add,
            &allow,
        ] {
            done(&self.security(&[args, &[path]].concat()));
        }
    }

    fn liq(&self, args: &[&str]) -> Command {
        let mut liq = self.command(env!("CARGO_BIN_EXE_liq"));
        liq.env("T3CODE_THREAD_ID", "thread")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        liq
    }

    fn call(&self, args: &[&str]) -> Result<Value, Value> {
        answered(&self.liq(args).output().unwrap())
    }

    fn write(&self, app: &str, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
        self.call(&["app", "draft", "write", app, name, "--file", name])
            .unwrap();
    }

    fn picture(&self, name: &str) -> Vec<u8> {
        let bytes = fs::read(self.0.join(name)).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"), "{name}");
        bytes
    }

    fn sips(&self, format: &str, from: &str, to: &str) {
        let mut sips = self.command("/usr/bin/sips");
        sips.args(["-s", "format", format, from, "--out", to]);
        done(&sips.output().unwrap());
    }

    fn red(&self, name: &str) {
        let mut bitmap = b"BM".to_vec();
        for word in [
            54 + 8 * 24_u32,
            0,
            54,
            40,
            8,
            8,
            1 | (24 << 16),
            0,
            8 * 24,
            0,
            0,
            0,
            0,
        ] {
            bitmap.extend(word.to_le_bytes());
        }
        bitmap.extend([0, 0, 255].repeat(64));
        fs::write(self.0.join("red.bmp"), bitmap).unwrap();
        self.sips("png", "red.bmp", name);
    }

    fn pixels(&self, name: &str) -> (u32, u32, impl Fn(u32, u32) -> [u8; 3]) {
        self.sips("bmp", name, "seen.bmp");
        let bytes = fs::read(self.0.join("seen.bmp")).unwrap();
        let word = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let (start, wide, high) = (word(10) as usize, word(18) as u32, word(22));
        let deep = usize::from(bytes[28] / 8);
        let line = (wide as usize * deep).next_multiple_of(4);
        let tall = high.unsigned_abs();
        let dot = move |x: u32, y: u32| {
            let y = if high > 0 { tall - 1 - y } else { y };
            let at = start + y as usize * line + x as usize * deep;
            [bytes[at + 2], bytes[at + 1], bytes[at]]
        };
        (wide, tall, dot)
    }

    fn open(&self, app: &Path) -> Running {
        let liquid = self.start(
            self.command(app.join("Contents/MacOS/Liquid")),
            "liquid.log",
        );
        let since = Instant::now();
        while let Err(error) = self.call(&["status"]) {
            let log = fs::read_to_string(self.0.join("liquid.log")).unwrap();
            assert!(since.elapsed() < START, "{error}\n{log}");
            std::thread::sleep(Duration::from_millis(200));
        }
        liquid
    }
}

fn answered(output: &Output) -> Result<Value, Value> {
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(answer["ok"], output.status.success());
    match output.status.success() {
        true => Ok(answer["result"].clone()),
        false => Err(answer["error"].clone()),
    }
}

fn drawing(liquid: &Running) -> Vec<u32> {
    let found = Command::new("/usr/bin/pgrep")
        .args(["-P", &liquid.0.id().to_string(), "-f", "--", "--render-app"])
        .output()
        .unwrap();
    assert!(matches!(found.status.code(), Some(0 | 1)), "{found:?}");
    let found = String::from_utf8(found.stdout).unwrap();
    found.lines().map(|line| line.parse().unwrap()).collect()
}

fn second(liquid: &Running) -> u32 {
    wait_for("the second process", SOON, || {
        let found = drawing(liquid);
        assert!(found.len() < 2, "{found:?}");
        found.first().copied()
    })
}

fn runs(process: u32) -> bool {
    let mut check = Command::new("/bin/kill");
    let check = check.args(["-0", &process.to_string()]);
    check.stderr(Stdio::null()).status().unwrap().success()
}

#[test]
#[ignore = "needs LIQUID_APP, a built Liquid.app, and META, a built meta with META_HARNESS_T3"]
fn a_running_liquid_draws_drafts_in_a_second_process_that_never_outlives_it() {
    let home = Home::new();
    let mut serve =
        home.command(std::env::var_os("META").expect("META names meta").as_ref() as &Path);
    serve.arg("serve").env(
        "META_HARNESS_T3",
        std::env::var_os("META_HARNESS_T3").unwrap(),
    );
    let _meta = home.start(serve, "meta.log");
    let meta = home.0.join("meta").to_str().unwrap().to_owned();
    let desk = wait_for("Meta-Harness", START, || {
        AgentHost::connect(Some(meta.clone()))
            .and_then(|host| host.environment_id())
            .ok()
    });

    let folder = home.0.join("Library/Application Support/Liquid/Workspace");
    let seed = Host::open(&home.0, &folder).unwrap();
    seed.apply(Mutation::CreateArea {
        id: None,
        name: "Private".into(),
    })
    .unwrap();
    seed.remember("thread", "scribe");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    seed.apply(Mutation::AllowAgentGrant {
        host: desk,
        thread: "thread".into(),
        profile: AgentProfileId::new("scribe"),
        role: Template::CanEdit.id(),
        area: None,
        expires: Some(now.as_millis() as i64 + 3_600_000),
    })
    .unwrap();
    drop(seed);
    let app = home.app();
    let (name, key) = key(&folder).unwrap();
    home.keep_key(&app, &name, &key);

    let liquid = home.open(&app);
    let page = home.call(&["page", "new", "Drafts"]).unwrap();
    let made = home.call(&["app", "new", page["page"].as_str().unwrap(), "List"]);
    let made = made.unwrap();
    let draft = made["app"].as_str().unwrap();
    home.write(draft, "styles.css", LOOK);
    home.write(draft, "ui.tsx", VIEW);

    let drawn = home
        .call(&["app", "render", draft, "a.png", "--width", "340"])
        .unwrap();
    assert_eq!(drawn["width"], (340 + 32) * 2);
    let closed = home.picture("a.png");
    fs::write(home.0.join("tmp/bill.txt"), "12 euros").unwrap();
    let given = ["--do", "file:Bill>tmp/bill.txt", "--do", "wait:0.5"];
    let steps = ["--width", "340", "--do", "click:Open", "--do", "click:Add"];
    let steps = [&steps[..], &given].concat();
    let acted = home.call(&[&["app", "render", draft, "a.png"][..], &steps].concat());
    let acted = acted.unwrap();
    let opened = home.picture("a.png");
    assert_ne!(closed, opened);
    let high = |picture: &Value| picture["height"].as_i64().expect("a height");
    assert!(high(&acted) >= high(&drawn) + 1200);
    home.call(&["app", "render", draft, "again.png", "--width", "340"])
        .unwrap();
    assert_eq!(home.picture("again.png"), closed, "a step changed the data");

    home.red("red.png");
    home.call(&[
        "app", "draft", "write", draft, "own.png", "--file", "red.png",
    ])
    .unwrap();
    let backed =
        format!("{LOOK} main {{ position: relative; height: 300px; background: url(./own.png) }}");
    home.write(draft, "styles.css", &backed);
    let own = home
        .call(&["app", "render", draft, "own.png", "--width", "340"])
        .unwrap();
    let (wide, high, dot) = home.pixels("own.png");
    assert_eq!(
        (json!(wide), json!(high)),
        (own["width"].clone(), own["height"].clone())
    );
    let [red, green, blue] = dot(wide / 2, high - 80);
    assert!(red > 220 && green < 60 && blue < 60, "{red} {green} {blue}");

    let missing = ["app", "render", draft, "a.png", "--do", "click:Nothing"];
    let missing = home.call(&missing).unwrap_err();
    assert!(missing["error"].as_str().unwrap().contains("“Nothing”"));
    assert_eq!(home.picture("a.png"), opened);

    let slow = ["app", "render", draft, "b.png", "--wait", "4"];
    let first = home.liq(&slow).spawn().unwrap();
    let drew = second(&liquid);
    assert!(home.call(&["status"]).is_ok());
    let next = home.call(&["app", "render", draft, "next.png", "--width", "340"]);
    next.unwrap();
    assert!(!runs(drew), "two drawings ran at once");
    home.picture("next.png");
    answered(&first.wait_with_output().unwrap()).unwrap();
    home.picture("b.png");
    assert_eq!(home.picture("a.png"), opened);
    assert!(drawing(&liquid).is_empty());

    let slow = ["app", "render", draft, "a.png", "--wait", "10"];
    let mut cut = Running(home.liq(&slow).spawn().unwrap());
    let second = second(&liquid);
    let mut liquid = liquid;
    liquid.0.kill().unwrap();
    liquid.0.wait().unwrap();
    let ended = Instant::now();
    let status = wait_for("liq to end", Duration::from_secs(5), || {
        cut.0.try_wait().unwrap()
    });
    let mut stdout = Vec::new();
    cut.0
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut stdout)
        .unwrap();
    let stderr = Vec::new();
    answered(&Output {
        status,
        stdout,
        stderr,
    })
    .unwrap_err();
    wait_for("the second process to end", Duration::from_secs(5), || {
        (!runs(second)).then_some(())
    });
    assert!(ended.elapsed() < Duration::from_secs(5));
    assert_eq!(home.picture("a.png"), opened);
    let left = fs::read_dir(&home.0).unwrap().flatten();
    let parts = left.filter(|file| file.path().extension().is_some_and(|end| end == "part"));
    assert_eq!(parts.count(), 0);

    let _again = home.open(&app);
    home.call(&["app", "render", draft, "a.png"]).unwrap();
}
