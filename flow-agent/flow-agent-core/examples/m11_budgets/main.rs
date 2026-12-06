mod contract;
#[path = "../evidence_support/mod.rs"]
mod evidence_support;
mod report;

use evidence_support::{
    DynError, FLOW_AGENT_HOME, TempRoot, duration_ns, launch_measurement_child, parse_positive,
    write_jsonl,
};
use flow_agent_core::{
    M11_BUDGET_WORKLOADS, M11BudgetOutcome, M11BudgetWorkload, run_m11_budget_workload,
};
use report::write_report;
use serde::{Deserialize, Serialize};
use std::{env, io};

const DEFAULT_WARMUPS: usize = 5;
const DEFAULT_SAMPLES: usize = 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Config {
    warmups: usize,
    samples: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
struct RssMeasurement {
    supported: bool,
    peak_growth_bytes: Option<u64>,
    retained_growth_bytes: Option<u64>,
}

#[derive(Deserialize, Serialize)]
struct ChildMeasurement {
    elapsed_ns: u64,
    operations: u64,
    input_bytes: u64,
    output_bytes: u64,
    checksum: u64,
    rss: RssMeasurement,
}

fn unsupported_rss() -> RssMeasurement {
    RssMeasurement {
        supported: false,
        peak_growth_bytes: None,
        retained_growth_bytes: None,
    }
}

#[cfg(target_os = "linux")]
fn current_rss_observation() -> (Option<u64>, Option<u64>) {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return (None, None);
    };
    let field_bytes = |field| {
        status.lines().find_map(|line| {
            let value = line.strip_prefix(field)?.split_whitespace().next()?;
            value.parse::<u64>().ok()?.checked_mul(1024)
        })
    };
    (field_bytes("VmHWM:"), field_bytes("VmRSS:"))
}

#[cfg(not(target_os = "linux"))]
fn current_rss_observation() -> (Option<u64>, Option<u64>) {
    (None, None)
}

fn measure_workload(
    workload: &M11BudgetWorkload,
    iteration: usize,
) -> Result<ChildMeasurement, DynError> {
    let temp = TempRoot::create("flow-m11-budget")?;
    let (_, baseline_retained) = current_rss_observation();
    let outcome =
        run_m11_budget_workload(workload.id, temp.path(), iteration).map_err(io::Error::other)?;
    let (post_high_water, post_retained) = current_rss_observation();
    let rss = match (baseline_retained, post_high_water) {
        (Some(baseline), Some(high_water)) if high_water >= baseline => RssMeasurement {
            supported: true,
            peak_growth_bytes: Some(high_water - baseline),
            retained_growth_bytes: post_retained.map(|retained| retained.saturating_sub(baseline)),
        },
        _ => unsupported_rss(),
    };
    Ok(child_measurement(outcome, rss))
}

fn child_measurement(outcome: M11BudgetOutcome, rss: RssMeasurement) -> ChildMeasurement {
    ChildMeasurement {
        elapsed_ns: duration_ns(outcome.elapsed),
        operations: outcome.operations,
        input_bytes: outcome.input_bytes,
        output_bytes: outcome.output_bytes,
        checksum: outcome.checksum,
        rss,
    }
}

fn fresh_child_measurement(
    workload: &M11BudgetWorkload,
    iteration: usize,
) -> Result<ChildMeasurement, DynError> {
    let session_root = TempRoot::create("flow-m11-budget")?;
    let iteration = iteration.to_string();
    let output = launch_measurement_child(
        &session_root,
        &env::current_exe()?,
        ["--measure-child", workload.name(), &iteration],
        &[FLOW_AGENT_HOME],
    )?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "fresh child for {} failed: {}",
            workload.name(),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
        .into());
    }
    serde_json::from_slice(&output.stdout).map_err(Into::into)
}

fn parse_args<I, S>(args: I) -> Result<Config, DynError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut config = Config {
        warmups: DEFAULT_WARMUPS,
        samples: DEFAULT_SAMPLES,
    };
    let mut args = args.into_iter().map(Into::into);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| io::Error::other(format!("{flag} requires a value")))?;
        match flag.as_str() {
            "--warmup" => config.warmups = parse_positive(&value, "--warmup")?,
            "--samples" => config.samples = parse_positive(&value, "--samples")?,
            _ => return Err(io::Error::other(format!("unknown argument {flag}")).into()),
        }
    }
    Ok(config)
}

fn run_main() -> Result<(), DynError> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.first().is_some_and(|arg| arg == "--measure-child") {
        if args.len() != 3 {
            return Err(io::Error::other(
                "--measure-child requires one workload and one iteration",
            )
            .into());
        }
        let workload = M11_BUDGET_WORKLOADS
            .iter()
            .find(|workload| workload.name() == args[1])
            .ok_or_else(|| io::Error::other("unknown child workload"))?;
        let iteration = args[2]
            .parse::<usize>()
            .map_err(|_| io::Error::other("child iteration must be an integer"))?;
        let measurement = measure_workload(workload, iteration)?;
        write_jsonl(&mut io::stdout().lock(), &measurement)?;
        return Ok(());
    }

    let config = parse_args(args)?;
    let complete = write_report(&mut io::stdout().lock(), config)?;
    if !complete {
        return Err(io::Error::other("M1.1 performance evidence is incomplete").into());
    }
    Ok(())
}

fn main() {
    if let Err(error) = run_main() {
        eprintln!("m11_budgets: {error}");
        std::process::exit(1);
    }
}
