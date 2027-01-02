use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use meta_harness_core::TOO_SLOW;
use meta_harness_launcher::{LAUNCH, real_place, rename_durably, write_record};

use crate::ignore_missing;

pub const LABEL: &str = "io.github.open-equilibrium.meta-harness";
const UNIT: &str = "meta-harness.service";
const ENABLE_UNIT: [&str; 3] = ["--user", "enable", UNIT];
const SHELL_EXEC: &str = r#":/bin/sh -c 'exec "$0" "$@"' "#;
const TASK: &str = "Meta-Harness";
const SETTLE_TRIES: u32 = 120;
#[cfg(not(test))]
const SETTLE_WAIT: Duration = Duration::from_millis(500);
#[cfg(test)]
const SETTLE_WAIT: Duration = Duration::ZERO;

pub struct Plan {
    program: PathBuf,
    home: PathBuf,
    environment: Vec<(&'static str, String)>,
}

const PASSED: [&str; 2] = ["CODEX_HOME", "CLAUDE_CONFIG_DIR"];

impl Plan {
    pub fn new(
        program: PathBuf,
        home: PathBuf,
        var: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, String> {
        let mut path: Vec<String> = var("PATH")
            .unwrap_or_default()
            .split(':')
            .filter(|folder| folder.starts_with('/'))
            .map(str::to_owned)
            .collect();
        if path.is_empty() {
            path = vec!["/usr/bin".to_owned(), "/bin".to_owned()];
        }
        let utf8 = |p: &Path| {
            p.to_str().map(str::to_owned).ok_or_else(|| {
                format!(
                    "{} is not UTF-8, which a login service cannot carry.",
                    p.display()
                )
            })
        };
        let mut environment = vec![
            ("PATH", path.join(":")),
            ("META_HARNESS_HOME", utf8(&home)?),
        ];
        for name in PASSED {
            if let Some(value) = var(name).filter(|v| belongs_to_the_person(Path::new(v), &home)) {
                environment.push((name, value));
            }
        }
        let program_text = utf8(&program)?;
        for value in std::iter::once(program_text.as_str())
            .chain(environment.iter().map(|(_, v)| v.as_str()))
        {
            if value.chars().any(char::is_control) {
                return Err(format!(
                    "{value:?} holds a control character, which a login service cannot carry."
                ));
            }
        }
        Ok(Self {
            program,
            home,
            environment,
        })
    }

    fn log(&self) -> PathBuf {
        self.home.join("service.log")
    }
}

fn belongs_to_the_person(login: &Path, home: &Path) -> bool {
    let managed = |folder: &Path| {
        [
            ("providers", "statev2.sqlite"),
            ("harness", "meta-harness.sqlite"),
        ]
        .iter()
        .any(|(name, database)| folder.ends_with(name) && folder.with_file_name(database).is_file())
    };
    login.is_absolute()
        && !login.starts_with(home.join("harness"))
        && !login.ancestors().any(managed)
}

pub fn split_environment<'a>(args: &[&'a str]) -> (Vec<(&'a str, &'a str)>, Vec<&'a str>) {
    let mut environment = Vec::new();
    let mut rest = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let pair = args
            .get(index + 1)
            .copied()
            .and_then(|pair| pair.split_once('='));
        match pair {
            Some((name, value)) if args[index] == "--env" && PASSED.contains(&name) => {
                environment.push((name, value));
                index += 2;
            }
            _ if args[index] == "--" => {
                rest.extend(&args[index..]);
                break;
            }
            _ => {
                rest.push(args[index]);
                index += 1;
            }
        }
    }
    (environment, rest)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Step {
    pub program: &'static str,
    pub args: Vec<String>,
    pub required: bool,
    until_failure: bool,
}

fn step(program: &'static str, args: &[&str], required: bool) -> Step {
    Step {
        program,
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        required,
        until_failure: false,
    }
}

fn until_failure(step: Step) -> Step {
    Step {
        until_failure: true,
        ..step
    }
}

const MISMATCH: &str = "The registered login task does not match the saved task, so nothing was \
    changed. Delete the task Meta-Harness in Task Scheduler, then try again.";

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct Task {
    pub arguments: String,
    pub active: bool,
}

pub type TaskSnapshot = (Option<std::fs::File>, Option<Task>);

type TaskQuery = Box<dyn Fn() -> Result<Option<Task>, String> + Send + Sync>;

pub struct Manager {
    pub file: PathBuf,
    next: Option<PathBuf>,
    render: fn(&Plan) -> String,
    task: Option<TaskQuery>,
    home_of: fn(&str) -> Option<String>,
    start: Vec<Step>,
    stop: Vec<Step>,
    stop_without_file: Option<Vec<Step>>,
    active: Option<Step>,
    restore: Vec<Step>,
    restart: Vec<Step>,
}

impl Manager {
    pub fn launchd(user_home: &Path, uid: u32) -> Self {
        let file = user_home
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist"));
        let domain = format!("gui/{uid}");
        let target = format!("{domain}/{LABEL}");
        let plist = file.to_string_lossy().into_owned();
        Self {
            next: None,
            render: plist_of,
            active: Some(step("launchctl", &["print", &target], true)),
            task: None,
            home_of: plist_home,
            start: vec![
                step("launchctl", &["bootout", &target], false),
                step("launchctl", &["enable", &target], false),
                until_failure(step("launchctl", &["print", &target], true)),
                step("launchctl", &["bootstrap", &domain, &plist], true),
            ],
            stop: vec![step("launchctl", &["bootout", &target], false)],
            stop_without_file: None,
            restore: Vec::new(),
            restart: vec![step("launchctl", &["bootstrap", &domain, &plist], true)],
            file,
        }
    }

    pub fn systemd(config: &Path) -> Self {
        Self {
            file: config.join("systemd/user").join(UNIT),
            next: None,
            render: unit_of,
            active: Some(step(
                "systemctl",
                &["--user", "is-active", "--quiet", UNIT],
                true,
            )),
            task: None,
            home_of: unit_home,
            start: vec![
                step("systemctl", &["--user", "daemon-reload"], true),
                step("systemctl", &ENABLE_UNIT, true),
                step("systemctl", &["--user", "restart", UNIT], true),
            ],
            stop: vec![step(
                "systemctl",
                &["--user", "disable", "--now", UNIT],
                false,
            )],
            stop_without_file: Some(vec![step("systemctl", &["--user", "stop", UNIT], false)]),
            restore: vec![step("systemctl", &["--user", "daemon-reload"], false)],
            restart: vec![step("systemctl", &["--user", "restart", UNIT], true)],
        }
    }

    pub fn task_scheduler(
        local: &Path,
        query: impl Fn() -> Result<Option<Task>, String> + Send + Sync + 'static,
    ) -> Self {
        let file = local.join("Meta-Harness").join("meta-harness-task.xml");
        let next = file.with_file_name("meta-harness-task-next.xml");
        let end = || step("schtasks", &["/End", "/TN", TASK], false);
        let delete = || step("schtasks", &["/Delete", "/TN", TASK, "/F"], false);
        let create = |xml: &Path| {
            let xml = xml.to_string_lossy();
            vec![
                step(
                    "schtasks",
                    &["/Create", "/TN", TASK, "/XML", &xml, "/F"],
                    true,
                ),
                step("schtasks", &["/Run", "/TN", TASK], true),
            ]
        };
        Self {
            render: task_of,
            active: None,
            task: Some(Box::new(query)),
            home_of: task_home,
            start: std::iter::once(end()).chain(create(&next)).collect(),
            stop: vec![end(), delete()],
            stop_without_file: None,
            restore: Vec::new(),
            restart: create(&file),
            next: Some(next),
            file,
        }
    }

    fn hold_task(&self) -> Result<Option<std::fs::File>, String> {
        if self.task.is_none() {
            return Ok(None);
        }
        let path = self.file.with_extension("lock");
        let failed = |e| format!("Could not lock the login task at {}: {e}", path.display());
        std::fs::create_dir_all(path.parent().expect("a task has a folder")).map_err(failed)?;
        let mut options = std::fs::File::options();
        options.create(true).truncate(false).write(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 3);
        let lock = options.open(&path).map_err(failed)?;
        let deadline = Instant::now() + Duration::from_secs(if cfg!(test) { 1 } else { 60 });
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(Some(lock)),
                Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(failed(error.into())),
            }
        }
    }

    pub fn locked_task_at(&self, launcher: &Path) -> Result<TaskSnapshot, String> {
        let Some(query) = &self.task else {
            return Ok((None, None));
        };
        let lock = self.hold_task()?;
        let live = query()?;
        if let Some(task) = &live {
            let program = self.checked_task(Some(&task.arguments))?.ok_or(MISMATCH)?;
            check_launcher(launcher, &program)?;
        }
        Ok((lock, live))
    }

    pub fn launcher(
        &self,
        expected: impl FnOnce() -> Result<PathBuf, String>,
    ) -> Result<Option<PathBuf>, String> {
        if let Some(query) = &self.task {
            return query()?.map_or(Ok(None), |live| self.checked_task(Some(&live.arguments)));
        }
        let Some(bytes) = self.read_service()? else {
            return Ok(None);
        };
        match self.decode(&bytes).and_then(|text| service_program(&text)) {
            Some(program) => Ok(Some(PathBuf::from(program))),
            None => Err(self.missing_field("launcher", &expected()?)),
        }
    }

    fn missing_field(&self, field: &str, launcher: &Path) -> String {
        let reason = format!(
            "The login service file {} does not name its {field}, so nothing was changed.",
            self.file.display()
        );
        let Some(check) = &self.active else {
            return reason;
        };
        let Some(program) = launcher
            .to_str()
            .filter(|s| launcher.is_absolute() && !s.chars().any(char::is_control))
        else {
            return reason;
        };
        let program = program.replace('\'', r"'\''");
        let (inspect, stop) = if check.program == "launchctl" {
            let target = &check.args[1];
            (
                format!("launchctl print {target}"),
                format!("launchctl bootout {target}"),
            )
        } else {
            (
                format!("systemctl --user show -p FragmentPath -p ExecStart {UNIT}"),
                format!("systemctl --user stop {UNIT}"),
            )
        };
        format!(
            "{reason} Check `{inspect}`. Keep the file unless you can verify the installation \
             and its original data folder. If the service is loaded, check it starts '{program}' \
             before running `{stop}`. Once stopped or absent, move the file aside, export \
             META_HARNESS_HOME with the original data folder and run `'{program}' service install`."
        )
    }

    fn checked_task(&self, arguments: Option<&str>) -> Result<Option<PathBuf>, String> {
        let saved = self.read_service()?;
        match (saved, arguments) {
            (None, None) => Ok(None),
            (Some(bytes), Some(args)) if bytes == self.encode(&task_xml(args)) => {
                let (program, rest) = args
                    .strip_prefix("--headless \"")
                    .and_then(|line| line.split_once('"'))
                    .ok_or("The login task does not name its launcher.")?;
                if !rest.starts_with(&format!(" {LAUNCH} --home \"")) {
                    return Err("The login task does not launch Meta-Harness.".to_owned());
                }
                Ok(Some(PathBuf::from(program)))
            }
            _ => Err(MISMATCH.to_owned()),
        }
    }

    fn encode(&self, text: &str) -> Vec<u8> {
        if self.task.is_some() {
            [0xFF, 0xFE]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect()
        } else {
            text.as_bytes().to_vec()
        }
    }

    fn decode(&self, bytes: &[u8]) -> Option<String> {
        if self.task.is_some() {
            let units: Vec<u16> = bytes
                .strip_prefix(&[0xFF, 0xFE])?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            String::from_utf16(&units).ok()
        } else {
            String::from_utf8(bytes.to_vec()).ok()
        }
    }

    pub fn current() -> Result<Self, String> {
        #[cfg(unix)]
        let uid = Some(rustix::process::getuid().as_raw());
        #[cfg(not(unix))]
        let uid = None;
        Self::for_platform(std::env::consts::OS, std::env::home_dir(), uid, |name| {
            std::env::var_os(name)
        })
    }

    fn for_platform(
        os: &str,
        home: Option<PathBuf>,
        uid: Option<u32>,
        var: impl Fn(&str) -> Option<std::ffi::OsString>,
    ) -> Result<Self, String> {
        let home = home.ok_or("The home folder is unknown.")?;
        let absolute = |name| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
        match (os, uid) {
            ("macos", Some(uid)) => Ok(Self::launchd(&home, uid)),
            ("windows", _) => Ok(Self::task_scheduler(
                &absolute("LOCALAPPDATA")
                    .ok_or("LOCALAPPDATA is not set, so the login task has no place.")?,
                registered_task,
            )),
            ("linux", _) => Ok(Self::systemd(
                &absolute("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
            )),
            _ => Err("Meta-Harness has no login service on this platform yet.".to_owned()),
        }
    }

    #[cfg(test)]
    pub fn install(
        &self,
        plan: &Plan,
        run: impl FnMut(&Step) -> Result<(), String>,
    ) -> Result<(), String> {
        self.install_with(plan, || Ok(()), || Ok(()), run)
    }

    pub fn install_with(
        &self,
        plan: &Plan,
        activate: impl FnOnce() -> Result<(), String>,
        take_back: impl FnOnce() -> Result<(), String>,
        mut run: impl FnMut(&Step) -> Result<(), String>,
    ) -> Result<(), String> {
        let (_lock, registered) = self.locked_task_at(&plan.program)?;
        let existing = registered.is_some();
        if meta_harness_launcher::home_in_use(&plan.home)? {
            let same = self
                .recorded_home(&plan.program)?
                .is_some_and(|home| real_place(&home) == real_place(&plan.home));
            let replacing = same
                && self
                    .active
                    .as_ref()
                    .map_or(existing, |check| run(check).is_ok());
            if !replacing {
                return Err(format!(
                    "Another Meta-Harness service is using {}. Stop it before installing the login service.",
                    plan.home.display()
                ));
            }
        }
        let fresh_task = self.task.is_some() && !existing;
        let start = &self.start[usize::from(fresh_task)..];
        let mut data = std::fs::DirBuilder::new();
        #[cfg(target_os = "linux")]
        std::os::unix::fs::DirBuilderExt::mode(&mut data, 0o700);
        data.recursive(true)
            .create(&plan.home)
            .map_err(|e| format!("Could not create {}: {e}", plan.home.display()))?;
        let folder = self.file.parent().expect("a service file has a folder");
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("Could not create {}: {e}", folder.display()))?;
        self.settle_next()?;
        let previous = self.read_file(&self.file)?;
        let written = self.next.as_ref().unwrap_or(&self.file);
        write_record(written, &self.encode(&(self.render)(plan)))
            .map_err(|e| format!("Could not write {}: {e}", written.display()))?;
        let activated = activate();
        let untouched = activated.is_err();
        let mut enabled = false;
        let started = activated.and_then(|()| {
            if let Some(query) = &self.task {
                verify_task(
                    query,
                    registered.as_ref().map(|task| task.arguments.as_str()),
                )?;
            }
            run_all(start, &mut |step| {
                run(step)?;
                enabled |= step.args == ENABLE_UNIT;
                Ok(())
            })
        });
        let Err(mut error) = started else {
            if let Some(next) = &self.next {
                let _ = rename_durably(next, &self.file);
            }
            return Ok(());
        };
        if let Some(query) = &self.task {
            if !untouched {
                let new = task_arguments(plan);
                let stopped = verify_task(query, Some(&new)).map(|()| {
                    let _ = run(&self.stop[0]);
                });
                if let Err(kept) = take_back() {
                    error = format!("{error}. {kept}");
                }
                if let Err(failure) = stopped
                    .and_then(|()| self.restore_task(query, &new, registered.as_ref(), &mut run))
                {
                    return Err(format!(
                        "{error}. Could not restore the previous login task: {failure}"
                    ));
                }
            }
            let _ = self.settle_next();
            return Err(error);
        }
        if !untouched {
            if enabled
                && previous.is_none()
                && let Err(failure) = run(&self.stop[0])
            {
                error = format!("{error}. {failure}");
            }
            if let Err(kept) = take_back() {
                error = format!("{error}. {kept}");
            }
        }
        let restored = match &previous {
            Some(bytes) => write_record(&self.file, bytes),
            None => ignore_missing(std::fs::remove_file(&self.file)),
        };
        Err(match restored {
            Ok(()) if untouched => error,
            Ok(()) => {
                let mut message = error;
                for failure in run_all(&self.restore, &mut run)
                    .unwrap_or_else(|e| vec![e])
                    .into_iter()
                    .filter(|failure| !not_loaded(failure))
                {
                    message = format!("{message}. {failure}");
                }
                if previous.is_some()
                    && let Err(failure) = run_all(&self.restart, &mut run)
                {
                    message =
                        format!("{message}. The previous service did not start again: {failure}");
                }
                message
            }
            Err(e) => format!(
                "{error}. The previous service file could not be restored: {e} ({})",
                self.file.display()
            ),
        })
    }

    fn restore_task(
        &self,
        query: &TaskQuery,
        new: &str,
        old: Option<&Task>,
        run: &mut impl FnMut(&Step) -> Result<(), String>,
    ) -> Result<(), String> {
        verify_task(query, Some(new))?;
        let deleted = run(&self.stop[1]);
        if let Some(old) = old
            && self.read_file(&self.file)? != Some(self.encode(&task_xml(&old.arguments)))
        {
            return Err("The saved login task changed.".to_owned());
        }
        verify_task(query, None).map_err(|why| match deleted {
            Ok(()) => why,
            Err(error) => format!("{error}. {why}"),
        })?;
        if let Some(old) = old {
            run(&self.restart[0])?;
            verify_task(query, Some(&old.arguments))?;
            run(&self.restart[1])?;
        }
        Ok(())
    }

    fn settle_next(&self) -> Result<(), String> {
        let Some(next) = &self.next else {
            return Ok(());
        };
        let settled = if self.registered_next()?.is_some() {
            rename_durably(next, &self.file)
        } else {
            std::fs::remove_file(next)
        };
        ignore_missing(settled).map_err(|e| format!("Could not settle {}: {e}", next.display()))
    }

    fn registered_next(&self) -> Result<Option<Vec<u8>>, String> {
        let (Some(next), Some(query)) = (&self.next, &self.task) else {
            return Ok(None);
        };
        let Some(bytes) = self.read_file(next)? else {
            return Ok(None);
        };
        let live = query()?.map(|live| self.encode(&task_xml(&live.arguments)));
        Ok((live.as_ref() == Some(&bytes)).then_some(bytes))
    }

    fn read_service(&self) -> Result<Option<Vec<u8>>, String> {
        match self.registered_next()? {
            Some(bytes) => Ok(Some(bytes)),
            None => self.read_file(&self.file),
        }
    }

    fn read_file(&self, file: &Path) -> Result<Option<Vec<u8>>, String> {
        match std::fs::read(file) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("Could not read {}: {e}", file.display())),
        }
    }

    pub fn recorded_home(&self, launcher: &Path) -> Result<Option<PathBuf>, String> {
        let Some(bytes) = self.read_service()? else {
            return Ok(None);
        };
        match self.decode(&bytes).and_then(|text| (self.home_of)(&text)) {
            Some(home) => Ok(Some(PathBuf::from(home))),
            None => Err(self.missing_field("data folder", launcher)),
        }
    }

    pub fn uninstall(
        &self,
        launcher: impl Fn() -> Result<PathBuf, String>,
        mut run: impl FnMut(&Step) -> Result<(), String>,
    ) -> Result<Vec<String>, String> {
        let _lock = self.hold_task()?;
        self.settle_next()?;
        let live = self.task.as_ref().map(|query| query()).transpose()?;
        let program = match &live {
            None => self.launcher(&launcher)?,
            Some(Some(task)) => self.checked_task(Some(&task.arguments))?,
            Some(None) => self.checked_task(self.saved_arguments()?.as_deref())?,
        };
        let no_file = program.is_none();
        match program {
            Some(program) => check_launcher(&launcher()?, &program)?,
            None if live.is_some() => return Ok(Vec::new()),
            None => {}
        }
        let stop = match &self.stop_without_file {
            Some(steps) if !self.file.exists() => steps,
            _ if live == Some(None) => &Vec::new(),
            _ => &self.stop,
        };
        let mut failures = Vec::new();
        for step in stop {
            if let (Some(query), Some(Some(task))) = (&self.task, &live) {
                verify_task(query, Some(&task.arguments))?;
            }
            let Err(failure) = run(step) else { continue };
            if let Some(query) = &self.task
                && step.args[0] == "/Delete"
            {
                let registered = query().map_err(|error| {
                    format!("Could not confirm removal of the login task ({failure}): {error}")
                })?;
                if registered.is_some() {
                    return Err(format!("The login task is still registered ({failure})."));
                }
            } else if !(not_loaded(&failure)
                || (no_file
                    && step.program == "systemctl"
                    && (failure.contains("Failed to connect to bus")
                        || failure.contains("Failed to connect to user scope bus")
                        || failure.contains("(os error 2)"))))
            {
                let retry = if step.program == "systemctl" {
                    "Run uninstall again from the same account's login session once `systemctl --user` works."
                } else {
                    "Stop it, then run uninstall again."
                };
                return Err(format!(
                    "The login service could not be stopped ({failure}), so nothing was removed. {retry}"
                ));
            }
            failures.push(failure);
        }
        ignore_missing(std::fs::remove_file(&self.file))
            .map_err(|e| format!("Could not remove {}: {e}", self.file.display()))?;
        Ok(failures)
    }

    fn saved_arguments(&self) -> Result<Option<String>, String> {
        let saved = self.read_service()?.and_then(|bytes| self.decode(&bytes));
        Ok(saved.and_then(|text| {
            let (_, rest) = text.split_once("<Arguments>")?;
            Some(unxml(rest.split_once("</Arguments>")?.0))
        }))
    }
}

fn not_loaded(failure: &str) -> bool {
    [
        "not loaded",
        "No such process",
        "Could not find service",
        "Could not find specified service",
        "cannot find the file specified",
        "is not running",
        "is not currently running",
    ]
    .iter()
    .any(|phrase| failure.contains(phrase))
}

fn run_all(
    steps: &[Step],
    run: &mut impl FnMut(&Step) -> Result<(), String>,
) -> Result<Vec<String>, String> {
    let mut failures = Vec::new();
    for step in steps {
        if step.until_failure {
            wait_until_failure(step, run)?;
            continue;
        }
        match run(step) {
            Ok(()) => {}
            Err(error) if step.required => return Err(error),
            Err(error) => failures.push(error),
        }
    }
    Ok(failures)
}

fn wait_until_failure(
    step: &Step,
    run: &mut impl FnMut(&Step) -> Result<(), String>,
) -> Result<(), String> {
    for _ in 0..SETTLE_TRIES {
        match run(step) {
            Err(error) if error.contains(TOO_SLOW) => return Err(error),
            Err(_) => return Ok(()),
            Ok(()) => {}
        }
        std::thread::sleep(SETTLE_WAIT);
    }
    Err(format!(
        "{} {} still succeeds after {SETTLE_TRIES} checks, so the old login service has not stopped.",
        step.program,
        step.args.join(" ")
    ))
}

fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn plist_of(plan: &Plan) -> String {
    let program = xml(&plan.program.to_string_lossy());
    let log = xml(&plan.log().to_string_lossy());
    let environment: String = plan
        .environment
        .iter()
        .map(|(name, value)| {
            format!(
                "    <key>{name}</key>\n    <string>{}</string>\n",
                xml(value)
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{program}</string>
    <string>{LAUNCH}</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
{environment}  </dict>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>ThrottleInterval</key>
  <integer>5</integer>
  <key>ExitTimeOut</key>
  <integer>30</integer>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#
    )
}

fn verify_task(query: &TaskQuery, expected: Option<&str>) -> Result<(), String> {
    if query()?.as_ref().map(|task| task.arguments.as_str()) != expected {
        return Err("The login task changed. It was left alone.".to_owned());
    }
    Ok(())
}

fn check_launcher(launcher: &Path, program: &Path) -> Result<(), String> {
    if !starts(program, launcher) {
        return Err(format!(
            "The login service belongs to another installation, {}. Uninstall that one first, or \
             run this command there.",
            program.display()
        ));
    }
    Ok(())
}

pub fn starts(program: &Path, launcher: &Path) -> bool {
    program.is_absolute() && real_place(program) == real_place(launcher)
}

fn registered_task() -> Result<Option<Task>, String> {
    let query = r#"
$ErrorActionPreference = 'Stop'
$scheduler = New-Object -ComObject Schedule.Service
$scheduler.Connect()
$root = $scheduler.GetFolder('\')
try { $task = $root.GetTask('Meta-Harness') }
catch {
    if ($_.Exception.GetBaseException().HResult -eq -2147024894) {
        [Console]::Write('null')
        exit 0
    }
    throw
}
$actions = $task.Definition.Actions
if ($actions.Count -ne 1 -or $actions.Item(1).Path -ne 'conhost.exe') { exit 1 }
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$state = $task.State
if ($state -notin 1,2,3,4) { exit 1 }
[Console]::Write((ConvertTo-Json -Compress -InputObject @{
    arguments = [string]$actions.Item(1).Arguments
    active = $state -in 2,4
}))
"#;
    let mut command = std::process::Command::new("powershell.exe");
    command.args(["-NoProfile", "-NonInteractive", "-Command", query]);
    let limit = Duration::from_secs(60);
    let answer = crate::install::ask(command, "Could not query the login task", limit)?;
    task_reply(answer.success, &answer.stdout)
}

fn task_reply(success: bool, stdout: &str) -> Result<Option<Task>, String> {
    if !success {
        return Err("Could not verify the registered login task.".to_owned());
    }
    serde_json::from_str(stdout).map_err(|_| "Could not read the login task.".to_owned())
}

fn task_user() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => format!("{domain}\\{user}"),
        _ => user,
    }
}

fn task_of(plan: &Plan) -> String {
    task_xml(&task_arguments(plan))
}

fn task_arguments(plan: &Plan) -> String {
    let program = argument(&plan.program.to_string_lossy());
    let home = argument(&plan.home.to_string_lossy());
    let log = argument(&plan.log().to_string_lossy());
    let environment: String = plan
        .environment
        .iter()
        .filter(|(name, _)| PASSED.contains(name))
        .map(|(name, value)| format!(" --env {}", argument(&format!("{name}={value}"))))
        .collect();
    format!("--headless {program} {LAUNCH} --home {home} --log {log}{environment}")
}

fn task_xml(arguments: &str) -> String {
    let arguments = xml(arguments);
    let user = xml(&task_user());
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Meta-Harness, started at logon</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>999</Count>
    </RestartOnFailure>
    <Hidden>true</Hidden>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>conhost.exe</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn argument(value: &str) -> String {
    let trailing = value.len() - value.trim_end_matches('\\').len();
    format!("\"{value}{}\"", "\\".repeat(trailing))
}

fn unxml(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn task_home(text: &str) -> Option<String> {
    let value = text.split_once("--home \"")?.1.split_once('"')?.0;
    let trailing = value.len() - value.trim_end_matches('\\').len();
    Some(unxml(&value[..value.len() - trailing / 2]))
}

fn systemd_value(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!("\"{escaped}\"")
}

fn plist_home(text: &str) -> Option<String> {
    plist_string(text.split_once("<key>META_HARNESS_HOME</key>")?.1)
}

fn plist_string(text: &str) -> Option<String> {
    let value = text.trim_start().strip_prefix("<string>")?;
    Some(unxml(value.split_once("</string>")?.0))
}

fn service_program(text: &str) -> Option<String> {
    match text.split_once("<key>ProgramArguments</key>") {
        Some((_, rest)) => plist_string(rest.trim_start().strip_prefix("<array>")?),
        None => unit_values(text, "ExecStart").next(),
    }
}

fn unit_home(text: &str) -> Option<String> {
    unit_values(text, "Environment")
        .find_map(|value| value.strip_prefix("META_HARNESS_HOME=").map(str::to_owned))
}

fn unit_values(text: &str, name: &str) -> impl Iterator<Item = String> {
    text.lines().filter_map(move |line| {
        let assigned = line.trim().strip_prefix(name)?.trim_start();
        let value = assigned.strip_prefix('=')?.trim_start();
        let value = if name == "ExecStart" {
            value
                .strip_prefix(SHELL_EXEC)
                .or_else(|| value.strip_prefix(':'))
                .unwrap_or(value)
        } else {
            value
        };
        let quoted = value.strip_prefix('"')?;
        let (mut value, mut chars) = (String::new(), quoted.chars());
        loop {
            match chars.next()? {
                '"' => return Some(value),
                '\\' | '%' => value.push(chars.next()?),
                c => value.push(c),
            }
        }
    })
}

pub fn check_systemd_service(home: &Path) -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let Ok(Some(bytes)) = Manager::current().and_then(|manager| manager.read_service()) else {
        return false;
    };
    let Ok(unit) = std::str::from_utf8(&bytes) else {
        return false;
    };
    if unit_home(unit).as_deref().map(Path::new) != Some(home) {
        return false;
    }
    if let Some(path) = unit_values(unit, "Environment")
        .find_map(|value| value.strip_prefix("PATH=").map(str::to_owned))
        && let Some(program) = service_program(unit)
        && let Some(bin) = Path::new(&program).parent()
    {
        let local = std::env::home_dir().map(|dir| dir.join(".local/bin"));
        let missing = std::iter::once(bin)
            .chain(local.as_deref().filter(|dir| *dir != bin && dir.is_dir()))
            .filter(|dir| !std::env::split_paths(&path).any(|entry| entry == *dir))
            .map(|dir| dir.display().to_string())
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            eprintln!(
                "meta: The login service PATH lacks {}. Add the missing folders to PATH and run `meta service install` from your own terminal.",
                missing.join(", ")
            );
        }
    }
    true
}

pub fn status_error(installed: bool, error: String) -> String {
    if installed {
        let mut command = std::process::Command::new("systemctl");
        command.args(["--user", "show", "--property=SubState", "--value", UNIT]);
        if crate::install::ask(command, "systemctl", Duration::from_secs(2)).is_ok_and(|reply| {
            reply.success && matches!(reply.stdout.trim(), "auto-restart" | "failed")
        }) {
            return format!(
                "Meta-Harness keeps failing to start and will be tried again (see `journalctl --user -u {UNIT}` for the reason)."
            );
        }
    }
    error
}

fn unit_of(plan: &Plan) -> String {
    let program = plan.program.to_string_lossy();
    let prefix = if program.contains(['\\', '"', '\'']) {
        SHELL_EXEC
    } else if program.contains('$') {
        ":"
    } else {
        ""
    };
    format!(
        "[Unit]\n\
         Description=Meta-Harness\n\
         StartLimitIntervalSec=0\n\
         \n\
         [Service]\n\
         Type=exec\n\
         WorkingDirectory=%h\n\
         ExecStart={prefix}{} {LAUNCH}\n\
         {}\
         KillMode=mixed\n\
         OOMPolicy=continue\n\
         Restart=always\n\
         RestartSec=5\n\
         RestartSteps=6\n\
         RestartMaxDelaySec=300\n\
         StandardOutput=journal\n\
         StandardError=journal\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        systemd_value(&program),
        plan.environment
            .iter()
            .map(|(name, value)| format!(
                "Environment={}\n",
                systemd_value(&format!("{name}={value}"))
            ))
            .collect::<String>(),
    )
}

#[cfg(test)]
mod tests;
