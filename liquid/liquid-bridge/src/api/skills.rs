use std::collections::BTreeMap;

use meta_harness_core::{Blocks, Change, Proposal, Proposed};

use crate::api::session::{AgentHost, run};

const ADD: &str = "Add Liquid's agent skills";
const UPDATE: &str = "Update Liquid's agent skills";
const LIQ: &str = "{{LIQ}}";
const TEMPLATES: [&str; 3] = [
    include_str!("../../../liquid-cli/skills/liquid-workspace/SKILL.md"),
    include_str!("../../../liquid-cli/skills/liquid-tables/SKILL.md"),
    include_str!("../../../liquid-cli/skills/liquid-apps/SKILL.md"),
];

pub fn liquid_skills_install() -> Result<(), String> {
    let Ok(host) = AgentHost::connect(None) else {
        return Ok(());
    };
    install_with(&host, &liq_path()?)
}

pub(crate) fn liq_path() -> Result<String, String> {
    liquid_channel::liq_link().map(|link| link.to_string_lossy().into_owned())
}

fn front_matter<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut lines = text.lines();
    if lines.next() != Some("---") {
        return None;
    }
    lines
        .take_while(|line| *line != "---")
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
}

pub(crate) fn skills(liq: &str) -> Vec<Change> {
    TEMPLATES
        .iter()
        .map(|template| Change::Skill {
            name: front_matter(template, "name")
                .unwrap_or_default()
                .to_owned(),
            files: Some(BTreeMap::from([(
                "SKILL.md".to_owned(),
                template.replace(LIQ, liq),
            )])),
        })
        .collect()
}

fn changes_names(changes: &[Change]) -> impl Iterator<Item = &str> {
    changes.iter().filter_map(|change| match change {
        Change::Skill { name, .. } => Some(name.as_str()),
        _ => None,
    })
}

pub(crate) fn is_ours(name: &str) -> bool {
    TEMPLATES
        .iter()
        .any(|template| front_matter(template, "name") == Some(name))
}

fn ours(proposal: &Proposal) -> bool {
    let Proposed::Changes(changes) = &proposal.proposed else {
        return false;
    };
    let installer = proposal.summary == ADD || proposal.summary == UPDATE;
    installer
        && !changes.is_empty()
        && changes_names(changes).count() == changes.len()
        && changes_names(changes).all(is_ours)
}

fn current(installed: &Blocks, expected: &[Change]) -> bool {
    expected.iter().all(|change| match change {
        Change::Skill { name, files } => installed.skills.get(name) == files.as_ref(),
        _ => true,
    })
}

fn pending_ours(host: &AgentHost) -> Result<Vec<Proposal>, String> {
    Ok(run(host.host.pending())?.into_iter().filter(ours).collect())
}

pub(crate) fn install_with(host: &AgentHost, liq: &str) -> Result<(), String> {
    let changes = skills(liq);
    let wanted = Proposed::Changes(changes.clone());
    let installed = run(host.host.config())?.blocks;
    let up_to_date = current(&installed, &changes);
    let mut filed = None;
    for proposal in pending_ours(host)? {
        if !up_to_date && filed.is_none() && proposal.proposed == wanted {
            filed = Some(proposal.number);
        } else {
            run(host.host.reject(proposal.number))?;
        }
    }
    if up_to_date {
        return Ok(());
    }
    let number = match filed {
        Some(number) => number,
        None => {
            let summary = if changes_names(&changes).any(|name| installed.skills.contains_key(name))
            {
                UPDATE
            } else {
                ADD
            };
            run(host.host.propose(summary, changes.clone()))?
        }
    };
    match run(host.host.approve(number)) {
        Ok(_) => Ok(()),
        Err(error) => match run(host.host.config()) {
            Ok(now) if current(&now.blocks, &changes) => Ok(()),
            _ => Err(error),
        },
    }
}
