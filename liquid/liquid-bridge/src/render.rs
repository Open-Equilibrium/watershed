use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use liquid_app_runtime::{at_most, until};
use liquid_channel::{
    APP_WAIT, Failure, MAX_RENDER_FILE_BYTES, MAX_RENDER_FILES, MAX_RENDER_STEPS,
    MAX_RESPONSE_BYTES,
};
use liquid_core::{AppAsset, AppRender, Error, OpenRender, ReadAsset};
use serde_json::{Value, json};

use crate::channel::{Caller, Who, stopped};
use crate::life::Life;
use crate::state::{Door, locked};
use crate::turns::Turns;

const RENDER_FLAG: &str = "--render-app";
const LONGEST_STEP: usize = 4096;
const KEPT_VARIABLES: &[&str] = &["HOME", "LANG", "LOGNAME", "TMPDIR", "USER"];
const LINUX_VARIABLES: &[&str] = &[
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "GDK_BACKEND",
    "FLUTTER_LINUX_RENDERER",
    "LC_ALL",
    "LC_TIME",
    "LC_NUMERIC",
];

static TURNS: Turns = Turns::new();

fn failed(error: impl std::fmt::Display) -> Failure {
    Failure::new("failed", error.to_string())
}

fn still_there(program: PathBuf) -> Result<PathBuf, Failure> {
    if program.exists() {
        return Ok(program);
    }
    let updated = "Liquid was updated. Restart Liquid, then try again.";
    Err(failed(updated))
}

fn own_program() -> Result<Command, Failure> {
    let unsupported = |platform| {
        let why = format!("app render is not available on {platform}.");
        Failure::new("unsupported", why)
    };
    let extra = match std::env::consts::OS {
        "macos" => &[][..],
        "linux" if cfg!(target_arch = "x86_64") => LINUX_VARIABLES,
        "linux" => return Err(unsupported("Linux on this processor")),
        "windows" => return Err(unsupported("Windows")),
        "android" => return Err(unsupported("Android")),
        other => return Err(unsupported(other)),
    };
    let program = still_there(std::env::current_exe().map_err(failed)?)?;
    let mut program = Command::new(program);
    program.arg(RENDER_FLAG).env_clear();
    for name in KEPT_VARIABLES.iter().chain(extra) {
        if let Some(value) = std::env::var_os(name) {
            program.env(name, value);
        }
    }
    Ok(program)
}

fn number(args: &Value, name: &str, usual: f64, least: f64, most: f64) -> Result<f64, Failure> {
    let given = args[name].as_str().map_or(Ok(usual), str::parse);
    given
        .ok()
        .filter(|value| (least..=most).contains(value))
        .ok_or_else(|| {
            let range = format!("--{name} takes a number from {least} to {most}.");
            Failure::new("usage", range)
        })
}

fn options(args: &Value) -> Result<Value, Failure> {
    let steps = args["do"].as_array().cloned().unwrap_or_default();
    if steps.len() > MAX_RENDER_STEPS {
        return Err(Failure::limit(
            "limit",
            format!("One picture takes at most {MAX_RENDER_STEPS} steps (MAX_RENDER_STEPS)."),
            MAX_RENDER_STEPS,
            Some("app render"),
        ));
    }
    let fits = |step: &Value| step.as_str().is_some_and(|step| step.len() <= LONGEST_STEP);
    if !steps.iter().all(fits) {
        let longest = format!("A step is text of at most {LONGEST_STEP} bytes.");
        return Err(Failure::new("usage", longest));
    }
    Ok(json!({
        "width": number(args, "width", 760.0, 200.0, 2000.0)?,
        "wait": number(args, "wait", 0.5, 0.0, 10.0)?,
        "dark": args["dark"] == true,
        "reduced": args["reduced"] == true,
        "do": steps,
    }))
}

fn given(args: &Value) -> Result<Vec<u64>, Failure> {
    let plain = |name: &&str| !name.is_empty() && !name.contains('/');
    let mut names = 0;
    let steps = args["do"].as_array().into_iter().flatten();
    for step in steps.filter_map(Value::as_str) {
        if let Some(asked) = step.strip_prefix("file:") {
            let given: Vec<&str> = asked.split('>').skip(1).collect();
            if given.is_empty() || !given.iter().all(plain) {
                let named = "A file step is file:Label>name, with the name of each file.";
                return Err(Failure::new("usage", named));
            }
            names += given.len();
        }
    }
    let over = |text: &str, limit: usize| {
        Failure::limit(
            "limit",
            format!("{text}: {limit}."),
            limit,
            Some("app render"),
        )
    };
    if names > MAX_RENDER_FILES {
        let most = "One picture takes at most MAX_RENDER_FILES files";
        return Err(over(most, MAX_RENDER_FILES));
    }
    let sizes = args["files"].as_array().into_iter().flatten();
    let sizes: Option<Vec<u64>> = sizes.map(Value::as_u64).collect();
    let Some(sizes) = sizes.filter(|sizes| sizes.len() == names) else {
        let each = "liq sends one file for each name in a file step.";
        return Err(Failure::new("usage", each));
    };
    if sizes.iter().any(|size| *size > MAX_RENDER_FILE_BYTES) {
        let most = "A file of a picture has at most MAX_RENDER_FILE_BYTES bytes";
        return Err(over(most, MAX_RENDER_FILE_BYTES as usize));
    }
    Ok(sizes)
}

pub(crate) fn in_time(life: &Life, wait: Duration) -> impl Fn() -> Option<Failure> {
    let since = Instant::now();
    move || match life.over() {
        true => Some(stopped()),
        false => (since.elapsed() > wait).then(|| failed("The files came too slowly.")),
    }
}

pub(crate) fn received(
    reader: &mut dyn BufRead,
    sizes: &[u64],
    cut: impl Fn() -> Option<Failure>,
) -> Result<Vec<Vec<u8>>, Failure> {
    let mut files = Vec::new();
    for &size in sizes {
        let mut bytes = Vec::new();
        while (bytes.len() as u64) < size {
            if let Some(cut) = cut() {
                return Err(cut);
            }
            let part = match reader.fill_buf() {
                Ok([]) => Err("liq ended before the whole file came.".to_owned()),
                part => part.map_err(|error| error.to_string()),
            };
            let part = part.map_err(|error| cut().unwrap_or_else(|| failed(error)))?;
            let left = usize::try_from(size).map_err(failed)? - bytes.len();
            let part = &part[..part.len().min(left)];
            bytes.extend_from_slice(part);
            let read = part.len();
            reader.consume(read);
        }
        files.push(bytes);
    }
    Ok(files)
}

struct Lines<R>(R);

impl<R: BufRead> Iterator for Lines<R> {
    type Item = io::Result<String>;

    fn next(&mut self) -> Option<io::Result<String>> {
        let mut line = String::new();
        let most = MAX_RESPONSE_BYTES as u64;
        match Read::take(&mut self.0, most + 1).read_line(&mut line) {
            Ok(0) => None,
            Ok(_) if line.len() as u64 > most => {
                Some(Err(io::Error::other("the picture is too large")))
            }
            Ok(_) => Some(Ok(line)),
            Err(error) => Some(Err(error)),
        }
    }
}

struct Ended<'a>(&'a Mutex<Child>, &'a AtomicBool);

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        self.1.store(true, Ordering::SeqCst);
        let mut child = locked(self.0);
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn talk(
    open: OpenRender,
    options: &Value,
    mut asks: ChildStdin,
    answers: ChildStdout,
) -> Result<Option<Value>, Failure> {
    let mut say = |text: &Value| match writeln!(asks, "{text}").and_then(|()| asks.flush()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        said => said,
    };
    say(options).map_err(failed)?;
    let spoken = |line: &io::Result<String>| {
        line.as_ref()
            .map_or(true, |line| line.starts_with(['[', '{']))
    };
    let lines = Lines(BufReader::new(answers)).filter(spoken);
    open.serve(lines, |kind, text| {
        say(&json!({"kind": kind, "text": text}))
    })
}

pub(crate) fn picture(
    render: AppRender,
    read: ReadAsset,
    options: &Value,
    program: Command,
    wait: Duration,
    life: &Life,
) -> Result<Value, Failure> {
    let deadline = Instant::now() + wait;
    let (life, ended) = (life.clone(), render.ended());
    let over = move || life.over() || ended();
    let cut = || over() || Instant::now() >= deadline;
    let drawn = until(over.clone(), || {
        at_most(wait, || drawn(render, read, options, program, &cut))
    });
    if over() {
        return Err(stopped());
    }
    if cut() {
        let seconds = wait.as_secs();
        return Err(failed(format!(
            "The App was not drawn within {seconds} seconds."
        )));
    }
    let answer = drawn?.ok_or_else(|| failed("Liquid could not draw the App."))?;
    match answer["error"].as_str() {
        Some(error) => Err(failed(error)),
        None => Ok(answer),
    }
}

fn drawn(
    render: AppRender,
    read: ReadAsset,
    options: &Value,
    mut program: Command,
    cut: &(impl Fn() -> bool + Sync),
) -> Result<Option<Value>, Failure> {
    let open = render.open(read)?;
    let mut child = program
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let (child, ended) = (Mutex::new(child), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let _ending = Ended(&child, &ended);
        scope.spawn(|| {
            while !ended.load(Ordering::SeqCst) {
                if cut() {
                    let _ = locked(&child).kill();
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        pipes
            .ok_or_else(|| failed("Liquid has no pipe to draw with."))
            .and_then(|(asks, answers)| talk(open, options, asks, answers))
    })
}

impl Door {
    pub(crate) fn render_for(
        &self,
        who: &Who<'_>,
        args: &Value,
        reader: &mut dyn BufRead,
        caller: &Caller<'_>,
    ) -> Result<Value, Failure> {
        let life = caller.life();
        let (options, sizes) = (options(args)?, given(args)?);
        let program = own_program()?;
        let app = args["app"].as_str().unwrap_or_default();
        let mut render = self.step(who, |inner, actor| inner.workspace.app_render(&actor, app))?;
        render.give(received(reader, &sizes, in_time(life, APP_WAIT))?);
        let _turn = TURNS.take(caller.linked(), Instant::now() + APP_WAIT, life)?;
        let door = self.clone();
        let read = Box::new(move |asset: &AppAsset| {
            let workspace = door.open().map_err(Error::Storage)?;
            workspace.asset_bytes(asset)
        });
        let drawn = picture(render, read, &options, program, APP_WAIT, life);
        self.step(who, |_, _| drawn)
    }
}

#[cfg(test)]
mod tests {
    use liquid_channel::MAX_RENDER_FILE_BYTES;
    use serde_json::{Value, json};

    use super::{given, in_time, options, received, still_there};
    use crate::life::Life;

    #[test]
    fn a_render_takes_one_file_for_each_name_a_step_gives() {
        let ask = |step: &str, files: Value| {
            let mut stream = &b"a,bc"[..];
            let sizes = given(&json!({"do": ["click:Go", step], "files": files}))?;
            received(&mut stream, &sizes, || None)
        };
        let two = "file:Bill>march.csv>april.csv";
        assert_eq!(ask(two, json!([3, 1])).unwrap(), [&b"a,b"[..], b"c"]);
        assert!(ask("click:Bill", Value::Null).unwrap().is_empty());
        let large = json!([MAX_RENDER_FILE_BYTES + 1]);
        for (step, files, code) in [
            (two, json!([3]), "usage"),
            (two, Value::Null, "usage"),
            ("click:Bill", json!([3]), "usage"),
            ("file:Bill", json!([]), "usage"),
            ("file:Bill>", json!([3]), "usage"),
            ("file:Bill>in/march.csv", json!([3]), "usage"),
            ("file:Bill>march.csv", json!(["3"]), "usage"),
            ("file:Bill>march.csv", json!(["3", 3]), "usage"),
            ("file:Bill>march.csv", large, "limit"),
            (
                &format!("file:Bill{}", ">a".repeat(21)),
                json!(vec![1; 21]),
                "limit",
            ),
            ("file:Bill>march.csv", json!([9]), "failed"),
        ] {
            assert_eq!(ask(step, files).unwrap_err().code, code, "{step}");
        }
    }

    #[test]
    fn a_program_that_was_replaced_asks_for_a_restart() {
        let own = std::env::current_exe().unwrap();
        assert_eq!(still_there(own.clone()).unwrap(), own);
        let mut replaced = own.into_os_string();
        replaced.push(" (deleted)");
        let refused = still_there(replaced.into()).unwrap_err();
        assert!(refused.error.contains("Restart"), "{refused:?}");
    }

    #[test]
    fn files_that_come_too_slowly_end_the_render() {
        let turns = std::cell::Cell::new(0);
        let mut slow = std::io::BufReader::with_capacity(1, std::io::repeat(b'x'));
        let life = Life::new();
        let late = in_time(&life, std::time::Duration::ZERO);
        let cut = || {
            (turns.replace(turns.get() + 1) == 100)
                .then(&late)
                .flatten()
        };
        let refused = received(&mut slow, &[MAX_RENDER_FILE_BYTES], cut).unwrap_err();
        assert!(refused.error.contains("too slowly"), "{refused:?}");
        assert_eq!(turns.get(), 101);
        life.end();
        for mut gone in [&b""[..], b"a"] {
            let refused = received(&mut gone, &[2], &late).unwrap_err();
            assert_eq!(refused.code, "stopped");
        }
    }

    #[test]
    fn a_render_takes_only_options_within_their_bounds() {
        let usual = options(&json!({"width": null, "do": []})).unwrap();
        assert_eq!(usual["width"], 760.0);
        let asked = json!({"width": "340", "dark": true, "wait": "2", "do": ["click:Add"]});
        let asked = options(&asked).unwrap();
        let expected = json!({
            "width": 340.0, "wait": 2.0, "dark": true, "reduced": false, "do": ["click:Add"]
        });
        assert_eq!(asked, expected);
        for (wrong, code) in [
            (json!({"width": "90000"}), "usage"),
            (json!({"width": "NaN"}), "usage"),
            (json!({"wait": "-1"}), "usage"),
            (json!({"do": ["x".repeat(5000)]}), "usage"),
            (json!({"do": vec!["wait:1"; 51]}), "limit"),
        ] {
            assert_eq!(options(&wrong).unwrap_err().code, code, "{wrong}");
        }
    }
}
