use super::{
    Common, Cursor, TRANSITION_USAGE, parse_file, parse_number, parse_transition, set_once, unknown,
};
use core_script::{PhaseBlock, PhaseLoop, PhaseSubflow, RegistryBlockKind, SubflowStart};
use flow_agent_core::RuntimeError;
use std::{path::Path, sync::LazyLock};

pub(super) static USAGE: LazyLock<String> = LazyLock::new(|| {
    format!(
        concat!(
            "Usage:\n",
            "  flow create phase --id ID --name NAME --output-contract-file PATH ",
            "[--instruction-ref ID]... [--tool-ref ID]... [--phase-ref ID]... ",
            "[--result-from ID] ",
            "[--loop --loop-max-iterations N --loop-until-file PATH --end-loop] ",
            "[--subflow --subflow-ref ID (--subflow-start-llm | --subflow-start-each FIELD) ",
            "[--subflow-continue-on-error] --end-subflow]... ",
            "{}",
        ),
        TRANSITION_USAGE
    )
});

pub(super) fn parse(workspace: &Path, args: &[String]) -> Result<PhaseBlock, RuntimeError> {
    let mut cursor = Cursor::new(args);
    let mut common = Common::default();
    let mut instruction_refs = Vec::new();
    let mut tool_refs = Vec::new();
    let mut phase_refs = Vec::new();
    let mut output = None;
    let mut result_from = None;
    let mut loop_config = None;
    let mut transitions = Vec::new();
    let mut subflows = Vec::new();
    while let Some(flag) = cursor.next() {
        match flag {
            "--id" | "--name" => common.take(flag, cursor.value(flag)?.to_owned())?,
            "--instruction-ref" => instruction_refs.push(cursor.value(flag)?.to_owned()),
            "--tool-ref" => tool_refs.push(cursor.value(flag)?.to_owned()),
            "--phase-ref" => phase_refs.push(cursor.value(flag)?.to_owned()),
            "--output-contract-file" => {
                set_once(&mut output, cursor.value(flag)?.to_owned(), flag)?
            }
            "--result-from" => set_once(&mut result_from, cursor.value(flag)?.to_owned(), flag)?,
            "--loop" => set_once(&mut loop_config, parse_loop(&mut cursor)?, flag)?,
            "--transition" => transitions.push(parse_transition(&mut cursor)?),
            "--subflow" => subflows.push(parse_subflow(&mut cursor)?),
            other => return Err(unknown(other)),
        }
    }
    let identity = common.finish(RegistryBlockKind::Phase)?;
    let output_path =
        output.ok_or_else(|| RuntimeError::Usage("missing --output-contract-file".to_owned()))?;
    let output = parse_file(workspace, &output_path)?;
    let loop_config = loop_config
        .map(|loop_config| loop_config.resolve(workspace))
        .transpose()?;
    let transitions = transitions
        .into_iter()
        .map(|transition| transition.resolve(workspace))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PhaseBlock {
        identity,
        instruction_refs,
        tool_refs,
        phase_refs,
        output,
        result_from,
        loop_config,
        transitions,
        subflows,
    })
}

fn parse_subflow(cursor: &mut Cursor<'_>) -> Result<PhaseSubflow, RuntimeError> {
    cursor.expect("--subflow-ref")?;
    let flow = cursor.value("--subflow-ref")?.to_owned();
    let start = match cursor.next() {
        Some("--subflow-start-llm") => SubflowStart::Llm,
        Some("--subflow-start-each") => {
            SubflowStart::Each(cursor.value("--subflow-start-each")?.to_owned())
        }
        _ => {
            return Err(RuntimeError::Usage(
                "--subflow needs --subflow-start-llm or --subflow-start-each FIELD".to_owned(),
            ));
        }
    };
    let continue_on_error = cursor.peek() == Some("--subflow-continue-on-error");
    if continue_on_error {
        cursor.next();
    }
    cursor.expect("--end-subflow")?;
    Ok(PhaseSubflow {
        flow,
        start,
        continue_on_error,
    })
}

struct PendingPhaseLoop {
    max_iterations: u8,
    until_path: String,
}

impl PendingPhaseLoop {
    fn resolve(self, workspace: &Path) -> Result<PhaseLoop, RuntimeError> {
        Ok(PhaseLoop {
            max_iterations: self.max_iterations,
            until: parse_file(workspace, &self.until_path)?,
        })
    }
}

fn parse_loop(cursor: &mut Cursor<'_>) -> Result<PendingPhaseLoop, RuntimeError> {
    cursor.expect("--loop-max-iterations")?;
    let max_iterations = parse_number(
        cursor.value("--loop-max-iterations")?,
        "--loop-max-iterations",
    )?;
    cursor.expect("--loop-until-file")?;
    let until_path = cursor.value("--loop-until-file")?.to_owned();
    cursor.expect("--end-loop")?;
    Ok(PendingPhaseLoop {
        max_iterations,
        until_path,
    })
}
