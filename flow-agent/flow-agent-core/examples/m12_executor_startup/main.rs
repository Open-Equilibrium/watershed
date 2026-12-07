#[path = "../evidence_support/mod.rs"]
mod evidence_support;
#[path = "../evidence_support/installed_controller.rs"]
mod installed_controller;
mod report;

use evidence_support::{
    DynError, FLOW_AGENT_HOME, TempRoot, duration_ns, launch_measurement_child, parse_positive,
    write_jsonl,
};
use flow_agent_core::{
    M12ExecutorStartupMeasurement, configure_executor_path, run_m12_executor_startup,
};
use report::write_report;
use serde::{Deserialize, Serialize};
use std::{
    env,
    ffi::OsStr,
    io::{self},
    path::{Path, PathBuf},
};

const DEFAULT_WARMUPS: usize = 5;
const DEFAULT_SAMPLES: usize = 30;
const MAX_MEASUREMENT_CHILD_BYTES: usize = 256;
const MAX_CHILD_DIAGNOSTIC_BYTES: usize = 1_024;
const MEASUREMENT_CHILD_ARG: &str = "--measure-child";
const MEASUREMENT_CHILD_SCHEMA: &str = "flow-m12-executor-startup-sample-v0";
const ISOLATED_HOMES: &[(&str, &str)] = &[
    FLOW_AGENT_HOME,
    ("XDG_CONFIG_HOME", ".config"),
    #[cfg(target_os = "macos")]
    ("HOME", "home"),
];

#[derive(Clone, Debug, Eq, PartialEq)]
struct Config {
    executor: PathBuf,
    warmups: usize,
    samples: usize,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ChildMeasurement {
    schema: String,
    executor_elapsed_ns: u64,
    flow_owned_write_protection_active: bool,
}

impl ChildMeasurement {
    fn validate(self) -> Result<Self, DynError> {
        if self.schema != MEASUREMENT_CHILD_SCHEMA {
            return Err(io::Error::other("fresh measurement child schema did not match").into());
        }
        if !self.flow_owned_write_protection_active {
            return Err(io::Error::other(
                "fresh measurement child did not confirm active Flow-owned write protection",
            )
            .into());
        }
        Ok(self)
    }
}

fn measure_once() -> Result<ChildMeasurement, DynError> {
    let workspace = TempRoot::create("flow-m12-startup")?;
    let M12ExecutorStartupMeasurement {
        executor_elapsed,
        flow_owned_write_protection_active,
    } = run_m12_executor_startup(workspace.path()).map_err(io::Error::other)?;
    Ok(ChildMeasurement {
        schema: MEASUREMENT_CHILD_SCHEMA.to_owned(),
        executor_elapsed_ns: duration_ns(executor_elapsed),
        flow_owned_write_protection_active,
    })
}

fn bounded_diagnostic(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_CHILD_DIAGNOSTIC_BYTES)])
        .trim()
        .to_owned()
}

fn fresh_child_measurement(executor: &Path) -> Result<ChildMeasurement, DynError> {
    let session_root = TempRoot::create("flow-m12-startup")?;
    let output = launch_measurement_child(
        &session_root,
        &installed_controller::stage_controller(session_root.path())?,
        [OsStr::new(MEASUREMENT_CHILD_ARG), executor.as_os_str()],
        ISOLATED_HOMES,
    )?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "fresh measurement child failed: {}",
            bounded_diagnostic(&output.stderr)
        ))
        .into());
    }
    if output.stdout.is_empty() || output.stdout.len() > MAX_MEASUREMENT_CHILD_BYTES {
        return Err(io::Error::other("fresh measurement child violated its output bound").into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn parse_args<I, S>(args: I) -> Result<Config, DynError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut executor = None;
    let mut warmups = DEFAULT_WARMUPS;
    let mut samples = DEFAULT_SAMPLES;
    let mut args = args.into_iter().map(Into::into);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| io::Error::other(format!("{flag} requires a value")))?;
        match flag.as_str() {
            "--executor" => {
                if executor.is_some() {
                    return Err(io::Error::other("--executor may only be provided once").into());
                }
                let path = PathBuf::from(value);
                if !path.is_absolute() {
                    return Err(io::Error::other("--executor must be an absolute path").into());
                }
                executor = Some(path);
            }
            "--warmup" => warmups = parse_positive(&value, "--warmup")?,
            "--samples" => samples = parse_positive(&value, "--samples")?,
            _ => return Err(io::Error::other(format!("unknown argument {flag}")).into()),
        }
    }
    Ok(Config {
        executor: executor.ok_or_else(|| io::Error::other("--executor is required"))?,
        warmups,
        samples,
    })
}

fn run_main() -> Result<(), DynError> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if let [measurement_child, executor] = args.as_slice()
        && measurement_child == MEASUREMENT_CHILD_ARG
    {
        configure_executor_path(Path::new(executor)).map_err(io::Error::other)?;
        write_jsonl(&mut io::stdout().lock(), &measure_once()?)?;
        return Ok(());
    }

    let config = parse_args(args)?;
    let complete = write_report(&mut io::stdout().lock(), config)?;
    if !complete {
        return Err(io::Error::other("M1.2 Executor startup evidence was incomplete").into());
    }
    Ok(())
}

fn main() {
    if let Err(error) = run_main() {
        eprintln!("m12_executor_startup: {error}");
        std::process::exit(1);
    }
}
