use std::collections::BTreeMap;

use meta_harness_core::{ApplyReport, BlockState, Blocks, Change};

use super::capabilities::{BridgeCapabilityText, BridgeSkill};
use super::session::{AgentHost, run};

const LIQ: &str = "{{LIQ}}";
const SKILL: &str = "SKILL.md";
const TEMPLATES: [&str; 3] = [
    include_str!("../../../liquid-cli/skills/liquid-workspace/SKILL.md"),
    include_str!("../../../liquid-cli/skills/liquid-tables/SKILL.md"),
    include_str!("../../../liquid-cli/skills/liquid-apps/SKILL.md"),
];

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

pub(crate) fn skills(liq: &str) -> Vec<BridgeSkill> {
    TEMPLATES
        .iter()
        .zip(names())
        .map(|(template, name)| BridgeSkill {
            name: name.to_owned(),
            files: vec![BridgeCapabilityText {
                name: SKILL.to_owned(),
                text: template.replace(LIQ, liq),
            }],
        })
        .collect()
}

pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    TEMPLATES
        .iter()
        .filter_map(|template| front_matter(template, "name"))
}

pub(crate) fn is_ours(name: &str) -> bool {
    names().any(|own| own == name)
}

fn places(name: &str) -> impl Iterator<Item = &'static str> {
    let ours = |template: &&&str| front_matter(template, "name") == Some(name);
    let template = TEMPLATES.iter().find(ours).copied().unwrap_or_default();
    let spans = template.split("`\"{{LIQ}}\"").skip(1);
    spans.map(|rest| {
        let alone = usize::from(rest.starts_with('`'));
        let end = rest[alone..].find(['`', '\n']);
        end.map_or(rest, |end| &rest[..=alone + end])
    })
}

pub(crate) struct LiqPaths(Option<[String; 2]>);

impl LiqPaths {
    pub(crate) fn of(host: &AgentHost) -> Result<Self, String> {
        if host.linked.is_none() {
            return Ok(Self(None));
        }
        let there = run(host.host.status())?.liq;
        there.map_or(Ok(Self(None)), |there| {
            Ok(Self::between(&liq_path()?, &there))
        })
    }

    pub(crate) fn between(here: &str, there: &str) -> Self {
        Self(Some([here.to_owned(), there.to_owned()]))
    }

    fn skill(&self, name: &str, files: &mut BTreeMap<String, String>, to_host: bool) {
        let Some([here, there]) = &self.0 else {
            return;
        };
        let (from, to) = if to_host {
            (here, there)
        } else {
            (there, here)
        };
        let Some(text) = files.get_mut(SKILL) else {
            return;
        };
        for rest in places(name) {
            let [from, to] = [from, to].map(|liq| format!("`\"{liq}\"{rest}"));
            *text = text.replace(&from, &to);
        }
    }

    fn blocks(&self, mut blocks: Blocks, to_host: bool) -> Blocks {
        for (name, files) in &mut blocks.skills {
            self.skill(name, files, to_host);
        }
        blocks
    }

    fn change(&self, change: &mut Change, to_host: bool) {
        if let Change::Skill {
            name,
            files: Some(files),
        } = change
        {
            self.skill(name, files, to_host);
        }
    }

    pub(crate) fn sent(&self, blocks: Blocks) -> Blocks {
        self.blocks(blocks, true)
    }

    pub(crate) fn read(&self, blocks: Blocks) -> Blocks {
        self.blocks(blocks, false)
    }

    pub(crate) fn sent_change(&self, mut change: Change) -> Change {
        self.change(&mut change, true);
        change
    }

    pub(crate) fn read_report(&self, mut report: ApplyReport) -> ApplyReport {
        for block in &mut report.blocks {
            if let BlockState::Differs(change) = &mut block.state {
                self.change(change, false);
            }
        }
        report
    }
}
