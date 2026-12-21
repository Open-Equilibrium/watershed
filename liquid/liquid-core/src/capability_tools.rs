use std::collections::BTreeMap;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc, ScalarValue, Value};
use serde::{Deserialize, Serialize};

use crate::Error;
use crate::capability_rules::{check_line, refused};
use crate::model;

pub(crate) const TOOLS: &str = "tools";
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

fn switches(doc: &AutoCommit, tools: &ObjId, server: &str) -> BTreeMap<String, bool> {
    let start = format!("{server}/");
    let mut found = BTreeMap::new();
    for key in doc.keys(tools).filter(|key| key.starts_with(&start)) {
        if let Ok(Some((Value::Scalar(on), _))) = doc.get(tools, &key) {
            let on = matches!(on.as_ref(), ScalarValue::Boolean(true));
            found.insert(key[start.len()..].to_owned(), on);
        }
    }
    found
}

pub(crate) fn choice(doc: &AutoCommit, set: &ObjId, server: &str) -> ToolChoice {
    let Some(tools) = model::child(doc, set, TOOLS) else {
        return ToolChoice::All;
    };
    match model::string(doc, &tools, server).as_deref() {
        None => ToolChoice::All,
        Some(READ_ONLY) => ToolChoice::ReadOnly,
        Some(_) => ToolChoice::Selected(switches(doc, &tools, server)),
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
    let tools = match model::child(doc, set, TOOLS) {
        Some(tools) => tools,
        None => doc.put_object(set, TOOLS, ObjType::Map)?,
    };
    let nothing = BTreeMap::new();
    let (mode, on) = match wanted {
        ToolChoice::All => (None, &nothing),
        ToolChoice::ReadOnly => (Some(READ_ONLY), &nothing),
        ToolChoice::Selected(on) => (Some(SELECTED), on),
    };
    match mode {
        Some(mode) if model::string(doc, &tools, server).as_deref() != Some(mode) => {
            doc.put(&tools, server, mode)?;
        }
        None => doc.delete(&tools, server)?,
        Some(_) => {}
    }
    let held = switches(doc, &tools, server);
    for tool in held.keys().filter(|tool| !on.contains_key(*tool)) {
        doc.delete(&tools, format!("{server}/{tool}"))?;
    }
    for (tool, on) in on.iter().filter(|(tool, on)| held.get(*tool) != Some(*on)) {
        doc.put(&tools, format!("{server}/{tool}"), *on)?;
    }
    Ok(())
}
