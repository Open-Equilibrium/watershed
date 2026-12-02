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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSkillsOffer {
    pub number: i64,
    pub summary: String,
    pub skills: Vec<BridgeSkill>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSkill {
    pub name: String,
    pub description: String,
    pub content: String,
}

pub fn liquid_skills_offer() -> Result<Option<BridgeSkillsOffer>, String> {
    let Ok(host) = AgentHost::connect(None) else {
        return Ok(None);
    };
    offer_with(&host, &liq_path()?)
}

pub fn liquid_skills_approve(number: i64) -> Result<(), String> {
    let host = AgentHost::connect(None)?;
    approve_with(&host, &liq_path()?, number)
}

fn liq_path() -> Result<String, String> {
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

fn skills(liq: &str) -> Vec<(BridgeSkill, Change)> {
    TEMPLATES
        .iter()
        .map(|template| {
            let name = front_matter(template, "name")
                .unwrap_or_default()
                .to_owned();
            let description = front_matter(template, "description")
                .unwrap_or_default()
                .to_owned();
            let text = template.replace(LIQ, liq);
            let change = Change::Skill {
                name: name.clone(),
                files: Some(BTreeMap::from([("SKILL.md".to_owned(), text.clone())])),
            };
            (
                BridgeSkill {
                    name,
                    description,
                    content: text,
                },
                change,
            )
        })
        .collect()
}

fn changes_names(changes: &[Change]) -> impl Iterator<Item = &str> {
    changes.iter().filter_map(|change| match change {
        Change::Skill { name, .. } => Some(name.as_str()),
        _ => None,
    })
}

fn is_ours(name: &str) -> bool {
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

fn withdraw(host: &AgentHost, proposals: &[Proposal]) -> Result<(), String> {
    for proposal in proposals {
        run(host.host.reject(proposal.number))?;
    }
    Ok(())
}

fn number_of(number: u64) -> Result<i64, String> {
    i64::try_from(number).map_err(|error| error.to_string())
}

pub(crate) fn offer_with(host: &AgentHost, liq: &str) -> Result<Option<BridgeSkillsOffer>, String> {
    let (shown, changes): (Vec<BridgeSkill>, Vec<Change>) = skills(liq).into_iter().unzip();
    let installed = run(host.host.config())?.blocks;
    let pending = pending_ours(host)?;
    if current(&installed, &changes) {
        withdraw(host, &pending)?;
        return Ok(None);
    }
    let wanted = Proposed::Changes(changes.clone());
    if let Some(proposal) = pending.iter().find(|proposal| proposal.proposed == wanted) {
        return Ok(Some(BridgeSkillsOffer {
            number: number_of(proposal.number)?,
            summary: proposal.summary.clone(),
            skills: shown,
        }));
    }
    withdraw(host, &pending)?;
    let summary = if changes_names(&changes).any(|name| installed.skills.contains_key(name)) {
        UPDATE
    } else {
        ADD
    };
    let number = run(host.host.propose(summary, changes))?;
    Ok(Some(BridgeSkillsOffer {
        number: number_of(number)?,
        summary: summary.to_owned(),
        skills: shown,
    }))
}

pub(crate) fn approve_with(host: &AgentHost, liq: &str, number: i64) -> Result<(), String> {
    let number = u64::try_from(number).map_err(|error| error.to_string())?;
    let wanted = Proposed::Changes(skills(liq).into_iter().map(|(_, change)| change).collect());
    let shown = pending_ours(host)?
        .into_iter()
        .any(|proposal| proposal.number == number && proposal.proposed == wanted);
    if !shown {
        return Err("Liquid's agent skills changed since they were shown, so nothing was installed. Review them again.".to_owned());
    }
    run(host.host.approve(number)).map(drop)
}
