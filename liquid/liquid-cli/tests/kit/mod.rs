use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

pub struct Home(pub PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Home {
    pub fn new() -> Self {
        let tid = std::thread::current().id();
        let path = PathBuf::from(format!("/tmp/liq-{}-{tid:?}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn liq(&self, args: &str) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_liq"));
        cmd.current_dir(&self.0)
            .env("HOME", &self.0)
            .env_remove("T3CODE_THREAD_ID")
            .env_remove("META_HARNESS_HOME")
            .env("LIQ_WAIT", "0")
            .env("XDG_RUNTIME_DIR", "")
            .args(args.split_ascii_whitespace());
        cmd
    }
}

pub fn ended(mut child: Child, args: &str) -> Output {
    let mut stdout = child.stdout.take().unwrap();
    let reading = std::thread::spawn(move || {
        let mut held = Vec::new();
        stdout.read_to_end(&mut held).map(|_| held)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() >= Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("blocked on {args}");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let stdout = reading.join().unwrap().unwrap();
    let stderr = Vec::new();
    Output {
        status,
        stdout,
        stderr,
    }
}
