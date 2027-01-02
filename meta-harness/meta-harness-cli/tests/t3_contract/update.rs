use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::process::{Child, Stdio};
use std::sync::Arc;

use meta_harness_core::release::testing::{Keys, RELEASES, recovery, signed};
use tokio::io::AsyncReadExt as _;
use tokio::process::Command;
use tokio::sync::Notify;

use super::*;

const PACK: &str = r#"
import hashlib, json, sys, tarfile
stage, archive, name = sys.argv[1:]
def plain(info):
    info.mode &= 0o777
    info.uid = info.gid = 0
    info.uname = info.gname = ""
    return info
with tarfile.open(archive, "w:gz", format=tarfile.USTAR_FORMAT, compresslevel=1) as bundle:
    bundle.add(stage, name, filter=plain)
    unpacked = sum(entry.size for entry in bundle.getmembers())
content = open(archive, "rb").read()
print(json.dumps({"size": len(content), "unpacked": unpacked, "sha256": hashlib.sha256(content).hexdigest()}))
"#;

struct Host {
    dir: tempdir::Dir,
    installation: Installation,
    server: Child,
    keys: Keys,
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

fn put(file: &Path, content: &[u8], mode: u32) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
}

fn python() -> std::process::Command {
    std::process::Command::new("/usr/bin/python3")
}

impl Host {
    fn new() -> Self {
        let dir = tempdir::Dir::new();
        let served = dir.path().join("served");
        fs::create_dir(&served).unwrap();
        let fixture = "../meta-harness-core/tests/fixtures/release_server.py";
        let mut server = python()
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture))
            .arg(&served)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut told = String::new();
        let output = server.stdout.take().unwrap();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(output), &mut told).unwrap();
        let keys = Keys::new();
        fs::write(dir.path().join("releases"), keys.releases(&told)).unwrap();
        let installation = Installation::at(dir.path().join("prefix"));
        let host = Self {
            dir,
            installation,
            server,
            keys,
        };
        host.put("latest", b"1.1.0");
        let first = host.stage("1.0.0", None);
        let prepared = host.installation.prepare_install(&first, || Ok(()));
        prepared.unwrap().install().unwrap();
        host
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn put(&self, name: &str, content: &[u8]) {
        put(&self.path("served").join(name), content, 0o644);
    }

    fn stage(&self, version: &str, meta: Option<&str>) -> PathBuf {
        let stage = self.path("stages").join(version);
        for name in ["bin/liq", "bin/meta-launcher", "lib/meta-harness/t3-0/t3"] {
            put(&stage.join(name), b"#!/bin/sh\n", 0o755);
        }
        let program = stage.join("bin/meta");
        match meta {
            Some(script) => put(&program, script.as_bytes(), 0o755),
            None => drop(fs::copy(env!("CARGO_BIN_EXE_meta"), program).unwrap()),
        }
        let info = format!("{version}\n{PLATFORM}\n");
        put(&stage.join("bundle-info"), info.as_bytes(), 0o644);
        stage
    }

    fn release(&self, version: &str, meta: Option<&str>) -> String {
        let stage = self.stage(version, meta);
        let root = format!("meta-harness-{version}-{PLATFORM}");
        let asset = format!("download/v{version}/{root}.tar.gz");
        self.put(&asset, b"");
        let packed = python()
            .args(["-c", PACK])
            .args([&stage, &self.path("served").join(&asset)])
            .arg(&root)
            .output()
            .unwrap();
        let mut file: Value = serde_json::from_slice(&packed.stdout).unwrap();
        file["name"] = format!("{root}.tar.gz").into();
        let statement = json!({"format": "watershed-release-1", "product": "meta-harness",
            "version": version, "api_version": 1, "files": {PLATFORM: file}});
        let sent = signed(&statement, &self.keys.release);
        self.put(
            &format!("download/v{version}/release-statement.json"),
            &sent,
        );
        asset
    }

    fn command(&self, folder: &str, args: &[&str]) -> Result<Command, String> {
        eprintln!("{folder} meta {}", args.join(" "));
        let program = self.installation.program(folder, "meta")?;
        let mut command = Command::from(isolated_command(&program, self.dir.path()));
        let fails = args.contains(&"try") && self.path("fails").exists();
        command
            .args(args)
            .env("META_HARNESS_HOME", self.path("home"))
            .env(RELEASES, self.path("releases"))
            .env(
                "META_HARNESS_T3",
                if fails { self.path("fails") } else { t3() },
            )
            .kill_on_drop(true);
        Ok(command)
    }

    fn current(&self) -> String {
        self.installation.state().unwrap().unwrap().current
    }

    async fn meta(&self, args: &[&str], answer: &str) -> (bool, String) {
        let mut command = self.command(&self.current(), args).unwrap();
        self.told(command.stdin(Stdio::piped()), answer).await
    }

    async fn told(&self, command: &mut Command, answer: &str) -> (bool, String) {
        let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(answer.as_bytes()).await.unwrap();
        drop(input);
        let mut stdout = child.stdout.take().unwrap();
        let mut said = Vec::new();
        let wait =
            async { tokio::try_join!(child.wait_with_output(), stdout.read_to_end(&mut said)) };
        let ended = tokio::time::timeout(Duration::from_secs(120), wait).await;
        let Ok(ended) = ended else {
            panic!(
                "command timed out after reporting {}",
                String::from_utf8_lossy(&said)
            );
        };
        let (ended, _) = ended.unwrap();
        said.extend(ended.stderr);
        let said = String::from_utf8(said).unwrap();
        (ended.status.success(), said)
    }

    async fn refuses(&self, args: &[&str], reason: &str) {
        let before = self.installation.state().unwrap();
        let (done, said) = self.meta(args, "").await;
        assert!(!done && said.contains(reason), "{args:?}: {said}");
        assert_eq!(self.installation.state().unwrap(), before, "{said}");
        let versions = fs::read_dir(self.installation.versions()).unwrap();
        let folders = versions.filter(|entry| entry.as_ref().unwrap().path().is_dir());
        assert_eq!(folders.count(), 1, "{said}");
        assert!(!self.path("home/.meta-update").exists(), "{said}");
    }

    async fn runs(&self) {
        let connected = async {
            while remote::Host::connect(&self.path("home"), "contract")
                .await
                .is_err()
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let limit = Duration::from_secs(60);
        tokio::time::timeout(limit, connected)
            .await
            .expect("the service runs");
    }

    fn marked(&self, mark: &str) -> [bool; 2] {
        self.databases().map(|file| {
            let table = format!("SELECT * FROM {mark}");
            sqlite(&file).prepare(&table).is_ok()
        })
    }

    fn mark(&self, mark: &str) {
        for file in self.databases() {
            let table = format!("CREATE TABLE {mark} (id INTEGER)");
            sqlite(&file).execute(&table, []).unwrap();
        }
    }

    fn databases(&self) -> [PathBuf; 2] {
        ["meta-harness.sqlite", "t3/userdata/statev2.sqlite"]
            .map(|name| self.path("home").join(name))
    }
}

const PLATFORM: &str = if cfg!(target_os = "macos") {
    "darwin-arm64"
} else {
    "linux-x64"
};

#[tokio::test(flavor = "multi_thread")]
async fn a_person_updates_from_a_signed_release_and_goes_back() {
    let host = Arc::new(Host::new());
    let launcher = Launcher {
        installation: host.installation.clone(),
        command: |folder: &str, verb: &str| host.command(folder, &["launch", verb]),
        limits: Limits::default(),
    };
    let stop = Notify::new();
    let check = async {
        let result = tokio::spawn(check_update(host.clone())).await;
        stop.notify_one();
        result
    };
    let (checked, ended) = tokio::join!(check, launcher.run(stop.notified()));
    drop(host);
    if let Err(error) = checked {
        std::panic::resume_unwind(error.into_panic());
    }
    assert_eq!(ended, Ok(0));
}

async fn check_update(host: Arc<Host>) {
    host.runs().await;
    host.mark("before_it");
    assert_eq!(
        host.meta(&["--version"], "").await,
        (true, "meta 1.0.0\n".to_owned())
    );

    for args in [&["update"][..], &["update", "1.1.0"], &["update", "back"]] {
        let mut command = host.command("1.0.0_1", args).unwrap();
        command
            .env(meta_harness_core::T3_THREAD, "t")
            .stdin(Stdio::piped());
        let (done, said) = host.told(&mut command, "yes\n").await;
        assert!(!done && said.contains("inside an agent"), "{said}");
    }
    let interrupted = host.installation.versions().join("1.0.9_2/bundle-info");
    put(&interrupted, b"1.0.9\n", 0o644);
    host.refuses(&["update"], "There is no release").await;
    host.refuses(&["update", "back"], "no update to go back from")
        .await;

    host.release("0.9.0", Some(""));
    host.refuses(&["update", "0.9.0"], "not newer than the installed 1.0.0")
        .await;
    host.put("latest", b"0.9.0");
    let (done, said) = host.meta(&["update"], "").await;
    assert!(done && said.contains("1.0.0 is up to date"), "{said}");
    host.put("latest", b"1.1.0");

    host.release("1.0.5", Some("#!/bin/sh\necho meta 9\n"));
    host.refuses(&["update", "1.0.5"], "does not run on this computer")
        .await;
    let mut damaged = fs::read(host.path("served").join(host.release("1.0.6", Some("")))).unwrap();
    *damaged.last_mut().unwrap() ^= 1;
    host.put(
        &format!("download/v1.0.6/meta-harness-1.0.6-{PLATFORM}.tar.gz"),
        &damaged,
    );
    host.refuses(&["update", "1.0.6"], "is not the file that was released")
        .await;

    let mut notice = recovery(1, &host.keys.release);
    notice["withdrawn"] = json!(["1.0.5"]);
    let asset = host.release("1.1.0", None);
    let notice = signed(&notice, &host.keys.recovery);
    host.put("download/v1.1.0/recovery-notice.json", &notice);
    host.refuses(&["update", "1.0.5"], "was withdrawn").await;

    let stalls = host.path("served").join(format!("{asset}.stalls"));
    fs::write(&stalls, "").unwrap();
    let mut left = host.command("1.0.0_1", &["update"]).unwrap();
    let mut left = left.stdout(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(left.stdout.take().unwrap()).lines();
    let line = lines.next_line().await.unwrap().unwrap();
    assert!(line.starts_with("Downloading Meta-Harness 1.1.0"), "{line}");
    let (done, said) = host.meta(&["update"], "").await;
    assert!(!done && said.contains("Another update runs"), "{said}");
    left.kill().await.unwrap();
    fs::remove_file(stalls).unwrap();
    while host.installation.hold().is_err() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!host.path("home/.meta-update").exists());

    let fails = "#!/bin/sh\n[ \"$1\" = serve ] && exit 1\nexec \"$PIN\" \"$@\"\n";
    let fails = fails.replace("$PIN", t3().to_str().unwrap());
    put(&host.path("fails"), fails.as_bytes(), 0o755);
    let (done, said) = host.meta(&["update"], "").await;
    assert!(!done && said.contains("1.0.0 is in use again"), "{said}");
    assert_eq!(host.current(), "1.0.0_1");
    fs::remove_file(host.path("fails")).unwrap();
    host.runs().await;
    assert_eq!(host.marked("before_it"), [true; 2]);

    let (done, said) = host.meta(&["update", "1.1.0"], "").await;
    assert!(done && said.contains("Meta-Harness 1.1.0 runs"), "{said}");
    assert!(host.current().starts_with("1.1.0_"));
    host.runs().await;
    host.mark("since_then");

    let (done, said) = host.meta(&["update", "back"], "no\n").await;
    assert!(
        !done && said.contains("What they got since then is lost"),
        "{said}"
    );
    assert!(said.contains("Settings files"), "{said}");
    assert!(said.contains("Nothing was changed"), "{said}");
    let (done, said) = host.meta(&["update", "back"], "yes\n").await;
    assert!(done && said.contains("1.0.0 is in use again"), "{said}");
    host.runs().await;
    assert_eq!(host.marked("before_it"), [true; 2]);
    assert_eq!(host.marked("since_then"), [false; 2]);
    host.refuses(&["update", "back"], "no update to go back from")
        .await;
}
