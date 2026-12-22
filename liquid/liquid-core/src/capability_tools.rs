use std::collections::BTreeMap;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ReadDoc, ScalarValueRef, ValueRef};
use serde::{Deserialize, Serialize};

use crate::Error;
use crate::capability_rules::{check_line, refused};
use crate::capability_set::SERVERS;
use crate::model;

const WITHIN: char = '/';
const READ_ONLY: &str = "read-only";
const SELECTED: &str = "selected";
const MAX_TOOL_NAME: usize = 128;

pub const MAX_TOOLS: usize = 512;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolChoice {
    #[default]
    All,
    ReadOnly,
    Selected(BTreeMap<String, bool>),
}

fn check(choice: &ToolChoice) -> Result<(), Error> {
    let ToolChoice::Selected(tools) = choice else {
        return Ok(());
    };
    if tools.len() > MAX_TOOLS {
        return Err(refused(&format!(
            "A capability set names at most {MAX_TOOLS} tools of one MCP server."
        )));
    }
    let named = |tool: &String| check_line("A tool's name", tool, MAX_TOOL_NAME);
    tools.keys().try_for_each(named)
}

fn held(doc: &AutoCommit, set: &ObjId, server: &str) -> (Option<String>, BTreeMap<String, bool>) {
    let (mut mode, mut switches) = (None, BTreeMap::new());
    let Some(servers) = model::child(doc, set, SERVERS) else {
        return (mode, switches);
    };
    let start = format!("{server}{WITHIN}");
    let within = start.clone()..=format!("{start}{}", char::MAX);
    for entry in doc.map_range(&servers, within) {
        match (&entry.key[start.len()..], entry.value) {
            ("", ValueRef::Scalar(ScalarValueRef::Str(chosen))) => mode = Some(chosen.into_owned()),
            (tool, ValueRef::Scalar(ScalarValueRef::Boolean(on))) => {
                switches.insert(tool.to_owned(), on);
            }
            _ => {}
        }
    }
    (mode, switches)
}

pub(crate) fn choice(doc: &AutoCommit, set: &ObjId, server: &str) -> ToolChoice {
    let (mode, mut switches) = held(doc, set, server);
    match mode.as_deref() {
        None => ToolChoice::All,
        Some(READ_ONLY) => ToolChoice::ReadOnly,
        Some(_) => {
            let mut room = MAX_TOOLS;
            for first in [true, false] {
                switches.retain(|_, on| {
                    let kept = *on != first || room > 0;
                    room -= usize::from(kept && *on == first);
                    kept
                });
            }
            ToolChoice::Selected(switches)
        }
    }
}

pub(crate) fn choose(
    doc: &mut AutoCommit,
    set: &ObjId,
    server: &str,
    wanted: &ToolChoice,
) -> Result<(), Error> {
    check(wanted)?;
    if choice(doc, set, server) == *wanted {
        return Ok(());
    }
    let servers = model::child(doc, set, SERVERS).ok_or(Error::NotFound)?;
    let (chosen, switches) = held(doc, set, server);
    let nothing = BTreeMap::new();
    let (mode, on) = match wanted {
        ToolChoice::All => (None, &nothing),
        ToolChoice::ReadOnly => (Some(READ_ONLY), &nothing),
        ToolChoice::Selected(on) => (Some(SELECTED), on),
    };
    let key = |tool: &str| format!("{server}{WITHIN}{tool}");
    match mode {
        Some(mode) if chosen.as_deref() != Some(mode) => doc.put(&servers, key(""), mode)?,
        None => doc.delete(&servers, key(""))?,
        Some(_) => {}
    }
    for tool in switches.keys().filter(|tool| !on.contains_key(*tool)) {
        doc.delete(&servers, key(tool))?;
    }
    for (tool, on) in on
        .iter()
        .filter(|(tool, on)| switches.get(*tool) != Some(*on))
    {
        doc.put(&servers, key(tool), *on)?;
    }
    Ok(())
}
