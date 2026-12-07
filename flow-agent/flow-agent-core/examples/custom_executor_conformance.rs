#[path = "evidence_support/installed_controller.rs"]
mod installed_controller;
#[path = "evidence_support/temp_root.rs"]
mod temp_root;

use temp_root::TempRoot;

use std::{
    env,
    error::Error,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
};

const ADVISORY: &str = "Advisory only: passing does not certify compatibility, policy equivalence, security, or operations.";
const CHILD_ARG: &str = "--conformance-child";
const MAX_CHILD_DIAGNOSTIC_BYTES: usize = 1_024;
const TEMP_ROOT_PREFIX: &str = "flow-custom-executor-conformance";
type DynError = Box<dyn Error + Send + Sync>;

fn parse_args<I, S>(args: I) -> Result<PathBuf, DynError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args = args.into_iter().map(Into::into).collect::<Vec<_>>();
    let [flag, executor] = args.as_slice() else {
        return Err(io::Error::other(
            "usage: custom_executor_conformance --executor <absolute-path>",
        )
        .into());
    };
    if flag != "--executor" {
        return Err(io::Error::other(
            "usage: custom_executor_conformance --executor <absolute-path>",
        )
        .into());
    }
    let executor = PathBuf::from(executor);
    if !executor.is_absolute() {
        return Err(io::Error::other("--executor must be an absolute path").into());
    }
    Ok(executor)
}

fn run_with(
    executor: &Path,
    mut output: impl Write,
    check: impl FnOnce(&Path) -> Result<(), DynError>,
) -> Result<(), DynError> {
    writeln!(output, "{ADVISORY}")?;
    check(executor)?;
    writeln!(
        output,
        "Custom Executor observable protocol conformance: PASS"
    )?;
    Ok(())
}

fn bounded_diagnostic(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_CHILD_DIAGNOSTIC_BYTES)])
        .trim()
        .to_owned()
}

fn run_isolated_check(executor: &Path) -> Result<(), DynError> {
    let session = TempRoot::create(TEMP_ROOT_PREFIX)?;
    let workspace = session.path().join("workspace");
    fs::create_dir(&workspace)?;
    let child = isolated_child_command(session.path(), executor, &workspace)?.output()?;
    if !child.status.success() {
        return Err(io::Error::other(format!(
            "isolated conformance child failed: {}",
            bounded_diagnostic(&child.stderr)
        ))
        .into());
    }
    Ok(())
}

fn isolated_child_command(
    session: &Path,
    executor: &Path,
    workspace: &Path,
) -> io::Result<Command> {
    let mut command = Command::new(installed_controller::stage_controller(session)?);
    command
        .arg(CHILD_ARG)
        .arg(executor)
        .arg(workspace)
        .env("FLOW_AGENT_HOME", session.join(".flow"))
        .env("XDG_CONFIG_HOME", session.join(".config"));
    #[cfg(target_os = "macos")]
    command.env("HOME", session.join("home"));
    Ok(command)
}

fn run_child_with(
    executor: &Path,
    workspace: &Path,
    ensure_host: impl FnOnce() -> Result<(), DynError>,
    configure: impl FnOnce(&Path) -> Result<(), DynError>,
    check: impl FnOnce(&Path) -> Result<(), DynError>,
) -> Result<(), DynError> {
    ensure_host()?;
    configure(executor)?;
    check(workspace)
}

fn run_child(executor: &Path, workspace: &Path) -> Result<(), DynError> {
    run_child_with(
        executor,
        workspace,
        || {
            flow_agent_core::ensure_m12_executor_host()
                .map_err(|error| io::Error::other(error).into())
        },
        |path| {
            flow_agent_core::configure_executor_path(path)
                .map(|_| ())
                .map_err(|error| io::Error::other(error).into())
        },
        |root| {
            flow_agent_core::run_m12_executor_startup(root)
                .map(|_| ())
                .map_err(|error| io::Error::other(error).into())
        },
    )
}

fn run_main() -> Result<(), DynError> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if let [child_arg, executor, workspace] = args.as_slice()
        && child_arg == CHILD_ARG
    {
        return run_child(Path::new(executor), Path::new(workspace));
    }
    let executor = parse_args(args)?;
    run_with(&executor, io::stdout().lock(), run_isolated_check)
}

fn main() {
    if let Err(error) = run_main() {
        eprintln!("custom_executor_conformance: {error}");
        std::process::exit(1);
    }
}
