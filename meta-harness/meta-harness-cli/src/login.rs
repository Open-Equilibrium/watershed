use std::path::{Path, PathBuf};
use std::time::Duration;

use meta_harness_core::write_atomic;
use meta_harness_launcher::LAUNCH;

use crate::ignore_missing;

pub const LABEL: &str = "io.github.open-equilibrium.meta-harness";
const UNIT: &str = "meta-harness.service";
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
            if let Some(value) = var(name).filter(|v| Path::new(v).is_absolute()) {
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

type TaskQuery = Box<dyn Fn() -> Result<Option<String>, String> + Send + Sync>;

pub struct Manager {
    pub file: PathBuf,
    render: fn(&Plan) -> String,
    task: Option<TaskQuery>,
    home_of: fn(&str) -> Option<String>,
    start: Vec<Step>,
    stop: Vec<Step>,
    stop_without_file: Option<Vec<Step>>,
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
            render: plist_of,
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
            render: unit_of,
            task: None,
            home_of: unit_home,
            start: vec![
                step("systemctl", &["--user", "daemon-reload"], true),
                step("systemctl", &["--user", "enable", UNIT], true),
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
        query: impl Fn() -> Result<Option<String>, String> + Send + Sync + 'static,
    ) -> Self {
        let file = local.join("Meta-Harness").join("meta-harness-task.xml");
        let xml = file.to_string_lossy().into_owned();
        let end = || step("schtasks", &["/End", "/TN", TASK], false);
        let delete = || step("schtasks", &["/Delete", "/TN", TASK, "/F"], false);
        let restart = || {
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
            task: Some(Box::new(query)),
            home_of: task_home,
            start: std::iter::once(end()).chain(restart()).collect(),
            stop: vec![end(), delete()],
            stop_without_file: None,
            restore: vec![delete()],
            restart: restart(),
            file,
        }
    }

    #[cfg(test)]
    pub(crate) fn existing_task(local: &Path, plan: &Plan) -> Self {
        let arguments = task_arguments(plan);
        let manager = Self::task_scheduler(local, move || Ok(Some(arguments.clone())));
        crate::testing::put(&manager.file, manager.encode(&task_of(plan)));
        manager
    }

    pub fn task_launcher(&self) -> Result<Option<PathBuf>, String> {
        match &self.task {
            Some(query) => self.checked_task(query()?.as_deref()),
            None => Ok(None),
        }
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
            _ => Err("The registered login task does not match the saved task.".to_owned()),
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
        self.install_with(plan, || Ok(()), run)
    }

    pub fn install_with(
        &self,
        plan: &Plan,
        activate: impl FnOnce() -> Result<(), String>,
        mut run: impl FnMut(&Step) -> Result<(), String>,
    ) -> Result<(), String> {
        let existing = task_at(&plan.program, self.task_launcher()?)?;
        let start = if self.task.is_some() && !existing {
            &self.restart
        } else {
            &self.start
        };
        std::fs::create_dir_all(&plan.home)
            .map_err(|e| format!("Could not create {}: {e}", plan.home.display()))?;
        let folder = self.file.parent().expect("a service file has a folder");
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("Could not create {}: {e}", folder.display()))?;
        let previous = self.read_service()?;
        write_atomic(&self.file, &self.encode(&(self.render)(plan)), false)
            .map_err(|e| format!("Could not write {}: {e}", self.file.display()))?;
        let activated = activate();
        let untouched = activated.is_err();
        let Err(error) = activated.and_then(|()| run_all(start, &mut run)) else {
            return Ok(());
        };
        let restored = match &previous {
            Some(bytes) => write_atomic(&self.file, bytes, false),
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

    fn read_service(&self) -> Result<Option<Vec<u8>>, String> {
        match std::fs::read(&self.file) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("Could not read {}: {e}", self.file.display())),
        }
    }

    pub fn recorded_home(&self) -> Result<Option<PathBuf>, String> {
        let Some(bytes) = self.read_service()? else {
            return Ok(None);
        };
        match self.decode(&bytes).and_then(|text| (self.home_of)(&text)) {
            Some(home) => Ok(Some(PathBuf::from(home))),
            None => Err(format!(
                "The login service file {} does not name its data folder, so nothing was removed.",
                self.file.display()
            )),
        }
    }

    pub fn uninstall(
        &self,
        launcher: impl FnOnce() -> Result<PathBuf, String>,
        mut run: impl FnMut(&Step) -> Result<(), String>,
    ) -> Result<Vec<String>, String> {
        let task = if let Some(query) = &self.task {
            let Some(saved) = self.read_service()? else {
                if query()?.is_some() {
                    return Err("The registered login task has no saved task.".to_owned());
                }
                return Ok(Vec::new());
            };
            let args = self
                .decode(&saved)
                .and_then(|text| {
                    let arguments = text
                        .split_once("<Arguments>")?
                        .1
                        .split_once("</Arguments>")?
                        .0;
                    Some(unxml(arguments))
                })
                .ok_or("Could not read the saved login task.")?;
            Some((query, args, launcher()?))
        } else {
            None
        };
        let stop = match &self.stop_without_file {
            Some(steps) if !self.file.exists() => steps,
            _ => &self.stop,
        };
        let mut failures = Vec::new();
        for step in stop {
            if let Some((query, args, launcher)) = &task {
                let registered = query()?;
                task_at(launcher, self.checked_task(Some(args))?)?;
                let Some(registered) = registered else { break };
                if &registered != args {
                    return Err(
                        "The registered login task does not match the saved task.".to_owned()
                    );
                }
            }
            if let Err(failure) = run(step) {
                if let Some((query, _, _)) = &task
                    && step.args[0] == "/Delete"
                {
                    let registered = query().map_err(|error| {
                        format!("Could not confirm removal of the login task ({failure}): {error}")
                    })?;
                    if registered.is_some() {
                        return Err(format!("The login task is still registered ({failure})."));
                    }
                } else if !not_loaded(&failure) {
                    return Err(format!(
                        "The login service could not be stopped ({failure}), so nothing was removed. Stop it, then run uninstall again."
                    ));
                }
                failures.push(failure);
            }
        }
        if let Some((_, args, _)) = &task {
            self.checked_task(Some(args))?;
        }
        ignore_missing(std::fs::remove_file(&self.file))
            .map_err(|e| format!("Could not remove {}: {e}", self.file.display()))?;
        Ok(failures)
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
        if run(step).is_err() {
            return Ok(());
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

pub fn task_at(launcher: &Path, task: Option<PathBuf>) -> Result<bool, String> {
    let Some(program) = task else {
        return Ok(false);
    };
    if !program.is_absolute()
        || meta_harness_launcher::real_place(&program)
            != meta_harness_launcher::real_place(launcher)
    {
        return Err("The login task belongs to another installation.".to_owned());
    }
    Ok(true)
}

fn registered_task() -> Result<Option<String>, String> {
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
[Console]::Write((ConvertTo-Json -Compress -InputObject ([string]$actions.Item(1).Arguments)))
"#;
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", query])
        .output()
        .map_err(|e| format!("Could not query the login task: {e}"))?;
    task_reply(output.status.success(), &output.stdout)
}

fn task_reply(success: bool, stdout: &[u8]) -> Result<Option<String>, String> {
    if !success {
        return Err("Could not verify the registered login task.".to_owned());
    }
    serde_json::from_slice(stdout).map_err(|_| "Could not read the login task.".to_owned())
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
    let value = text
        .split_once("<key>META_HARNESS_HOME</key>")?
        .1
        .trim_start()
        .strip_prefix("<string>")?
        .split_once("</string>")?
        .0;
    Some(unxml(value))
}

fn unit_home(text: &str) -> Option<String> {
    let quoted = text.lines().find_map(|line| {
        line.trim()
            .strip_prefix("Environment")?
            .trim_start()
            .strip_prefix('=')?
            .trim_start()
            .strip_prefix('"')?
            .strip_suffix('"')?
            .strip_prefix("META_HARNESS_HOME=")
    })?;
    let mut value = String::new();
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        if c == '\\' || c == '%' {
            value.push(chars.next()?);
        } else {
            value.push(c);
        }
    }
    Some(value)
}

fn unit_of(plan: &Plan) -> String {
    let log = plan.log().to_string_lossy().replace('%', "%%");
    format!(
        "[Unit]\n\
         Description=Meta-Harness\n\
         StartLimitIntervalSec=300\n\
         StartLimitBurst=5\n\
         \n\
         [Service]\n\
         Type=simple\n\
         WorkingDirectory=%h\n\
         ExecStart={} {LAUNCH}\n\
         {}\
         KillMode=mixed\n\
         Restart=always\n\
         RestartSec=5\n\
         StandardOutput=append:{log}\n\
         StandardError=append:{log}\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        systemd_value(&plan.program.to_string_lossy()),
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
