mod agents;
mod args;
mod device_call;
mod guard;
mod hosts;
mod import;
mod install;
mod launched;
mod login;
mod metrics;
mod pairing;
mod prices;
mod restarts;
mod runs;
mod schedule;
mod sessions;
mod update;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use meta_harness_core::{
    Secret, Service, ServiceConfig, Submission, ValueKind, api, default_home, remote, t3_version,
};
use meta_harness_launcher::LAUNCH;

const USAGE: &str = "\
usage: meta <command>

  help                      show this usage
  --version                 show the version of this program
  serve                     run Meta-Harness in the foreground, without the login service
  status                    show whether Meta-Harness runs, its T3 Code release and revision
  config import             review personal Claude Code or Codex files locally and propose changes
  config show               print the current configuration revision as JSON
  config propose FILE [SUMMARY]
                            propose the changes in FILE, a JSON array or {changes, sources} (format:
                            https://github.com/Open-Equilibrium/watershed/blob/main/docs/concept/V-Spec_MetaHarness.html#config)
  config revert REVISION    propose going back to an earlier revision
  config pending            list the proposals that wait for a decision
  config approve NUMBER     approve a proposal; new harness sessions use the new revision
  config reject NUMBER      reject a proposal; approve and reject are not for agents
  config log                print the append-only configuration log
  config mcp set-env SERVER KEY [--clear] | set-header SERVER KEY [--clear]
                            for a person only, enter one hidden line or pipe a value to this
                            host's T3 secret store. Empty input fails. Use --clear to remove it.
  remote on [--port N]      listen for other hosts and devices on the Tailscale addresses
                            (port 3774 by default); it stays on across restarts
  remote off                stop listening there
  remote status             show whether remote access is on, and where
  invite --device | --host [--access LEVEL]
                            print a pairing code for another device or host, valid 5 minutes; a
                            host's LEVEL is the most its agents get here, auto by default
  host add ADDRESS [--access LEVEL]
                            link the host at ADDRESS; asks for its pairing code without showing
                            it, or reads the code from standard input; LEVEL is read-only,
                            approval-required, auto-accept-edits, auto or full-access, and asks
                            for less than the host invited, which is the default
  host list                 print the linked hosts and the clients paired here as JSON
  host remove NAME          unlink a host, and end its T3 link
  host revoke NAME          refuse a paired client's token from its next connection on, and
                            end the T3 sessions of that host's link
  agent create NAME --project PATH --model INSTANCE/MODEL [--permissions MODE]
        [--instructions TEXT]
                            create a persistent agent: its own thread in PATH and a private
                            memory folder here; MODE is approval-required (the default),
                            auto-accept-edits, auto or full-access
  agent list                print the persistent agents as JSON
  agent remove NAME         remove an agent and its Automations; its memory folder stays
  run MESSAGE --model INSTANCE/MODEL [--option ID=VALUE] [--permissions MODE]
        [--project PATH] [--worktree BASE [--branch NAME]] [--title TEXT] [--detach]
                            start a thread in this folder's project and follow it: replies go to
                            standard output, the rest to standard error; exits 0 when it is done,
                            1 when it fails or is stopped, 2 when it waits for you and 3 when
                            the start is unconfirmed. Ctrl-C and
                            --detach leave it running; MESSAGE - reads standard input
  attach THREAD             follow a thread from its latest turn on, with the exits of run
  sessions list [--project PATH]
                            print the threads of this host and what each one waits for
  sessions show THREAD [--messages N]
                            print a thread's state, its open requests and latest messages
  sessions send THREAD MESSAGE [--steer]
                            send a message as the next turn, or into the running one
  sessions answer THREAD REQUEST ANSWER...
                            answer an approval, or each question of a request; several options as
                            \"A,B\" or '[\"A\",\"B\"]'; send and answer exit 3 when the thread does not
                            show it, so look before you try again
  sessions stop THREAD      stop a thread, with what it has running
  schedule list             print the scheduled tasks of this host
  schedule add AGENT (--every 30m|2h|1d | --at HH:MM [--days mon,fri] | --once ISO | --webhook)
        --prompt TEXT [--title TEXT] [--delivery queue|steer]
                            wake a persistent agent on a schedule or webhook; --once takes a date
                            and time with an offset, such as 2026-12-01T07:30:00+01:00
  schedule edit TASK        change what the options of add name, and nothing else; --at keeps the
                            days and --days the time
  schedule pause | resume | run | remove TASK
                            run starts it now. Add and run exit 3 if unconfirmed
  price list                print this host's own model prices and mappings as JSON
  price set MODEL --input USD --output USD [--cache-read USD] [--cache-write USD]
                            set what a million tokens of a model cost; 0 is free, and a cache
                            price left out is the input price
  price map MODEL OTHER     count a model as another one
  price reset MODEL         go back to the automatic price; price works on this host only, also
                            for past usage and for every provider with that model name
  metrics [--days N]        print the tokens, cost and limits of the last 30 or N days
  install [--prefix PATH] [--no-service]
                            install this download and start the login service
  update                    install the newest release and start it on trial; if it does not
                            start, this version and its data come back
  update VERSION            the same with this version, which must be newer
  update back               go back to the version and the databases from before the last update;
                            what they got since then is lost, so it asks first
  service install           start the login service, also after each login and crash
  service uninstall         stop and remove the login service
  uninstall                 remove the login service and this installation; data stays

run, attach, sessions, schedule and metrics take --json for scripts. They, update, invite and what
changes remote access, hosts or agents refuse to run inside an agent's session or a thread's
terminal.
Meta-Harness keeps its data in META_HARNESS_HOME, else ~/.meta-harness.";

const CLIENT: &str = "meta";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (environment, args) = login::split_environment(&args);
    for (name, value) in environment {
        unsafe { std::env::set_var(name, value) }
    }
    match &args[..] {
        [device_call::COMMAND, thread] => device_call::run(thread),
        [LAUNCH, _, rest @ ..] => {
            if let Ok((Some(folder), _)) = launch_options(rest) {
                unsafe { std::env::set_var("META_HARNESS_HOME", folder) }
            }
        }
        _ => {}
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("the runtime starts");
    match runtime.block_on(run(&args)) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("meta: {}", error.text);
            ExitCode::from(error.code)
        }
    }
}

async fn run(args: &[&str]) -> Result<ExitCode, sessions::Refused> {
    if matches!(
        args,
        [] | ["help" | "--help" | "-h"]
            | [_, "--help"]
            | [
                "config"
                    | "remote"
                    | "host"
                    | "agent"
                    | "sessions"
                    | "schedule"
                    | "price"
                    | "service",
                _,
                "--help"
            ]
            | ["config", "mcp", _, "--help"]
    ) {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(args, ["--version"]) {
        println!("meta {}", install::version()?);
        return Ok(ExitCode::SUCCESS);
    }
    if let ["install", rest @ ..] = args {
        install::install_download(rest)?;
        return Ok(ExitCode::SUCCESS);
    }
    if let Some(message) = missing(args) {
        return Err(message.to_owned().into());
    }
    let home = default_home()?;
    let open_to_agents = matches!(
        args,
        ["status"]
            | [
                "config",
                "show" | "propose" | "revert" | "pending" | "log",
                ..
            ]
            | ["remote", "status"]
            | ["host" | "agent", "list"]
            | ["price", ..]
    );
    let host = async || {
        if open_to_agents {
            connect(&home).await
        } else {
            guard::person(&home, matches!(args, ["config", "import"])).await
        }
    };
    let mut out = std::io::stdout();
    match args {
        ["run", rest @ ..] => {
            return Ok(runs::run(&host().await?, rest, &mut out).await?.into());
        }
        ["attach", rest @ ..] => {
            return Ok(runs::attach(&host().await?, rest, &mut out).await?.into());
        }
        ["sessions", rest @ ..] => say(&sessions::sessions(&host().await?, rest).await?),
        ["schedule", rest @ ..] => say(&schedule::schedule(&host().await?, rest).await?),
        ["metrics", rest @ ..] => say(&metrics::metrics(&host().await?, rest).await?),
        ["update", rest @ ..] => update::update(&home, rest).await,
        ["serve"] => serve(home).await,
        [
            LAUNCH,
            verb @ ("serve" | "try" | "settle" | "undo"),
            rest @ ..,
        ] => {
            let (folder, log) = launch_options(rest)?;
            if let Some(log) = log {
                log_to(Path::new(log))?;
            }
            let home = folder.map_or(home, PathBuf::from);
            match *verb {
                "serve" => launched::serve(home).await,
                "try" => launched::try_out(home).await,
                "settle" => launched::settled(home).await,
                _ => launched::undone(home).await,
            }
        }
        ["status"] => {
            let installed = login::check_systemd_service(&home);
            let status = host()
                .await
                .map_err(|error| login::status_error(installed, error))?
                .status()
                .await?;
            println!("{}", status_text(&status));
            Ok(())
        }
        ["config", rest @ ..] => config(&host().await?, rest).await,
        ["remote", rest @ ..] => hosts::remote(&host().await?, rest).await,
        ["invite", rest @ ..] => hosts::invite(&host().await?, rest).await,
        ["host", rest @ ..] => hosts::host(&host().await?, rest).await,
        ["agent", rest @ ..] => agents::agent(&host().await?, rest).await,
        ["price", rest @ ..] => say(&prices::price(&host().await?, rest).await?),
        ["service", "install"] => {
            install::install_service(home, None)?;
            Ok(())
        }
        ["service", "install", "--from", current] => {
            install::install_service(home, Some(current))?;
            Ok(())
        }
        ["service", "uninstall"] => install::remove_login_service(),
        ["uninstall"] => install::uninstall().await,
        _ => Err(format!("unknown command \"{}\"\n{USAGE}", args.join(" "))),
    }?;
    Ok(ExitCode::SUCCESS)
}

fn launch_options<'a>(args: &[&'a str]) -> Result<(Option<&'a str>, Option<&'a str>), String> {
    let (mut home, mut log) = (None, None);
    for pair in args.chunks(2) {
        match pair {
            ["--home", folder] => home = Some(*folder),
            ["--log", file] => log = Some(*file),
            _ => return Err(format!("{LAUNCH} does not take {pair:?}")),
        }
    }
    Ok((home, log))
}

fn missing(args: &[&str]) -> Option<&'static str> {
    Some(match args {
        ["config", "propose"] => "meta config propose needs a change file",
        ["config", "revert"] => "meta config revert needs a revision number",
        ["config", "approve"] => "meta config approve needs a proposal number",
        ["config", "reject"] => "meta config reject needs a proposal number",
        ["config", "mcp", "set-env" | "set-header"] => {
            "meta config mcp needs an MCP server name and a key"
        }
        ["config", "mcp", "set-env" | "set-header", _] => "meta config mcp needs a key",
        ["host", "add"] => "meta host add needs an address",
        ["host", "remove"] => "meta host remove needs a host name",
        ["host", "revoke"] => "meta host revoke needs a host name",
        ["agent", "create"] => "meta agent create needs an agent name",
        ["agent", "remove"] => "meta agent remove needs an agent name",
        ["service"] => "meta service needs install or uninstall",
        _ => return None,
    })
}

fn status_text(status: &api::Status) -> String {
    let mut text = format!(
        "Meta-Harness runs as process {} with T3 Code {}, configuration revision {}.",
        status.pid, status.t3_version, status.revision
    );
    if !status.reconciled {
        text.push_str(&format!(
            "\nThe harness homes or T3's settings are not reconciled with revision {}: \
             Meta-Harness tries again by itself, and approving a change is refused while \
             writing the homes fails.",
            status.revision
        ));
    }
    text
}

async fn connect(home: &Path) -> Result<remote::Host, String> {
    remote::Host::connect(home, CLIENT).await
}

fn pretty(value: &impl serde::Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|e| e.to_string())
}

fn say(text: &str) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    println!("{text}");
    Ok(())
}

fn print(value: &impl serde::Serialize) -> Result<(), String> {
    say(&pretty(value)?)
}

fn number(text: &str) -> Result<u64, String> {
    text.parse()
        .map_err(|_| format!("{text:?} is not a number."))
}

fn submission(text: &str) -> Result<Submission, serde_json::Error> {
    if text.trim_start().starts_with('[') {
        Ok(Submission {
            reviewed_import: None,
            changes: serde_json::from_str(text)?,
            sources: Default::default(),
        })
    } else {
        serde_json::from_str(text)
    }
}

async fn config(host: &remote::Host, args: &[&str]) -> Result<(), String> {
    match args {
        ["import"] => import::run(host).await,
        ["show"] => print(&host.config().await?),
        ["propose", file, summary @ ..] => {
            let text =
                std::fs::read_to_string(file).map_err(|e| format!("Could not read {file}: {e}"))?;
            let changes =
                submission(&text).map_err(|e| format!("{file} holds an invalid proposal: {e}"))?;
            let summary = summary.join(" ");
            print(&host.submit_config(&summary, &changes).await?)
        }
        ["revert", revision] => print(&host.propose_revert(number(revision)?).await?),
        ["pending"] => print(&host.pending().await?),
        ["approve", proposal] => print(&host.approve(number(proposal)?).await?),
        ["reject", proposal] => {
            let number = number(proposal)?;
            host.reject(number).await?;
            println!("{}", rejected(number));
            Ok(())
        }
        ["log"] => print(&host.log().await?),
        [
            "mcp",
            verb @ ("set-env" | "set-header"),
            server,
            key,
            flags @ ..,
        ] => {
            let kind = if *verb == "set-env" {
                ValueKind::Env
            } else {
                ValueKind::Header
            };
            let value = match flags {
                [] => pairing::value().await?,
                ["--clear"] => String::new(),
                _ => return Err(format!("unknown config command\n{USAGE}")),
            };
            let action = if value.is_empty() { "Cleared" } else { "Set" };
            host.set_value(server, kind, key, Secret::from(value))
                .await?;
            println!("{action} {key} for the MCP server {server} on this host.");
            Ok(())
        }
        _ => Err(format!("unknown config command\n{USAGE}")),
    }
}

fn value_from(input: impl std::io::BufRead, terminal: bool) -> Result<String, String> {
    use std::io::{BufRead as _, Read as _};
    let mut bytes = Vec::new();
    let mut input = input.take(64 * 1024);
    if terminal {
        input.read_until(b'\n', &mut bytes)
    } else {
        input.read_to_end(&mut bytes)
    }
    .map_err(|e| format!("Could not read the value from standard input: {e}"))?;
    let mut value =
        String::from_utf8(bytes).map_err(|_| "The value is not UTF-8 text.".to_owned())?;
    if value.ends_with('\n') {
        value.pop();
        if value.ends_with('\r') {
            value.pop();
        }
    }
    if value.is_empty() {
        return Err("No value was given. Use --clear to remove it.".into());
    }
    Ok(value)
}

fn rejected(number: u64) -> String {
    format!("Rejected proposal {number}.")
}

fn service_config(home: PathBuf) -> Result<ServiceConfig, String> {
    let program = meta_harness_launcher::this_program()?;
    Ok(ServiceConfig {
        home,
        t3: pinned_t3()?,
        liq: install::lasting_liq(&program),
        meta: program,
        acp_agents: Vec::new(),
    })
}

async fn start_service(home: &Path) -> Result<Service, String> {
    let config = service_config(home.to_owned())?;
    Service::start_if(config, || install::may_serve(home)).await
}

async fn serve(home: PathBuf) -> Result<(), String> {
    serve_until(start_service(&home).await?, &home, None, stopped()).await
}

async fn serve_until(
    mut service: Service,
    home: &Path,
    updates: Option<meta_harness_core::Updates>,
    stopped: impl Future<Output = ()>,
) -> Result<(), String> {
    let mut stopped = std::pin::pin!(stopped);
    let mut restarts = restarts::Restarts::new();
    loop {
        if let Some(updates) = updates.clone() {
            service.allow_updates(updates);
        }
        eprintln!(
            "Meta-Harness serves on {} with T3 Code {}.",
            service.url,
            t3_version()
        );
        let lost = tokio::select! {
            biased;
            () = &mut stopped => false,
            () = service.lost_t3() => true,
        };
        service.stop().await;
        if !lost {
            return Ok(());
        }
        service = tokio::select! {
            biased;
            () = &mut stopped => return Ok(()),
            started = restarts.start(|| start_service(home)) => started?,
        };
    }
}

#[cfg(unix)]
fn log_to(_log: &Path) -> Result<(), String> {
    Err("--log is for the Windows login task; launchd and systemd keep the log.".to_owned())
}

#[cfg(windows)]
fn log_to(log: &Path) -> Result<(), String> {
    use std::os::windows::io::IntoRawHandle;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|e| format!("Could not open the log {}: {e}", log.display()))?;
    let handle = file.into_raw_handle();
    unsafe {
        windows_sys::Win32::System::Console::SetStdHandle(
            windows_sys::Win32::System::Console::STD_ERROR_HANDLE,
            handle,
        );
    }
    Ok(())
}

#[cfg(unix)]
async fn stopped() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate()).expect("signals can be followed");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

#[cfg(not(unix))]
async fn stopped() {
    let _ = tokio::signal::ctrl_c().await;
}

fn pinned_t3() -> Result<PathBuf, String> {
    let t3 = match std::env::var_os("META_HARNESS_T3") {
        Some(t3) => PathBuf::from(t3),
        None => install::installed_t3()?,
    };
    existing(t3)
}

fn existing(t3: PathBuf) -> Result<PathBuf, String> {
    if t3.is_file() {
        Ok(t3)
    } else {
        Err(format!(
            "Could not start T3: no program at {}.",
            t3.display()
        ))
    }
}

fn ignore_missing(result: std::io::Result<()>) -> std::io::Result<()> {
    match result {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod testing;
