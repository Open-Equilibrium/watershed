use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use meta_harness_launcher::{Installation, LAUNCH, Launcher, Limits};
use tokio::process::Command;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("meta: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[OsString]) -> Result<i32, String> {
    let program = std::env::current_exe()
        .and_then(|program| program.canonicalize())
        .map_err(|e| format!("Could not find this program: {e}"))?;
    let installation = Installation::of_launcher(&program)?;
    match (program.file_stem().and_then(OsStr::to_str), args) {
        (Some("meta"), [first, rest @ ..]) if first == LAUNCH => launch(installation, rest),
        (Some("meta"), [only]) if only == "serve" => launch(installation, &[]),
        (Some(name), _) => pass_on(&current(&installation, name)?, args),
        (None, _) => Err(format!("{} has no name.", program.display())),
    }
}

fn launch(installation: Installation, args: &[OsString]) -> Result<i32, String> {
    let versions = installation.clone();
    runtime().block_on(async {
        let launcher = Launcher {
            installation,
            command: |folder: &str, verb: &str| {
                let mut command = Command::new(versions.program(folder, "meta")?);
                command.args([LAUNCH, verb]).args(args);
                Ok(command)
            },
            limits: Limits::default(),
        };
        let stopped = stopped().map_err(|e| format!("Could not follow signals: {e}"))?;
        launcher.run(stopped).await
    })
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the runtime starts")
}

#[cfg(unix)]
fn stopped() -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    Ok(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
    })
}

#[cfg(not(unix))]
fn stopped() -> std::io::Result<impl Future<Output = ()>> {
    let mut interrupts = tokio::signal::windows::ctrl_c()?;
    Ok(async move {
        if interrupts.recv().await.is_none() {
            std::future::pending().await
        }
    })
}

fn current(installation: &Installation, name: &str) -> Result<PathBuf, String> {
    let state = installation
        .state()?
        .ok_or("No Meta-Harness version is installed. Install it again.")?;
    installation.program(&state.current, name)
}

#[cfg(unix)]
fn pass_on(program: &Path, args: &[OsString]) -> Result<i32, String> {
    use std::os::unix::process::CommandExt;
    let error = std::process::Command::new(program).args(args).exec();
    Err(format!("Could not start {}: {error}", program.display()))
}

#[cfg(not(unix))]
fn pass_on(program: &Path, args: &[OsString]) -> Result<i32, String> {
    runtime().block_on(async {
        let mut interrupts = tokio::signal::windows::ctrl_c()
            .map_err(|e| format!("Could not follow Ctrl-C: {e}"))?;
        let child = Command::new(program)
            .args(args)
            .spawn()
            .map_err(|e| format!("Could not start {}: {e}", program.display()))?;
        attend(child, async || interrupts.recv().await)
            .await
            .map_err(|e| e.to_string())
    })
}

#[cfg(any(test, not(unix)))]
async fn attend(
    mut child: tokio::process::Child,
    mut interrupted: impl AsyncFnMut() -> Option<()>,
) -> std::io::Result<i32> {
    const INTERRUPTED: i32 = 130;
    let before_the_child = tokio::select! {
        biased;
        heard = interrupted() => heard.is_some(),
        () = std::future::ready(()) => false,
    };
    if before_the_child {
        child.kill().await?;
        return Ok(INTERRUPTED);
    }
    let left_to_the_child = async { while interrupted().await.is_some() {} };
    let ended = tokio::select! {
        ended = child.wait() => ended,
        () = left_to_the_child => child.wait().await,
    };
    ended.map(|status| status.code().unwrap_or(1))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_interrupt_from_before_the_child_ends_it_and_a_later_one_is_left_to_it() {
        let child = || {
            let mut shell = Command::new("/bin/sh");
            shell.args(["-c", "read end; exit 5"]);
            let mut child = shell.stdin(std::process::Stdio::piped()).spawn().unwrap();
            let input = child.stdin.take().unwrap();
            (child, input)
        };
        let (early, _input) = child();
        let mut pending = vec![()];
        let ended = attend(early, async || pending.pop()).await;
        assert_eq!(ended.unwrap(), 130);
        let (late, input) = child();
        let (interrupt, mut interrupts) = tokio::sync::mpsc::unbounded_channel();
        let later = async {
            interrupt.send(()).unwrap();
            drop(input);
        };
        let attended = attend(late, async || interrupts.recv().await);
        assert_eq!(tokio::join!(attended, later).0.unwrap(), 5);
    }
}
