use std::collections::BTreeMap;

use capability_rules::{LIQUID_SKILLS, SKILL_FILE};
use meta_harness_core::{ApplyReport, BlockState, Blocks, Change};

use super::capabilities::{BridgeCapabilityText, BridgeSkill};
use super::session::{AgentHost, run};

const LIQ: &str = "{{LIQ}}";
const TEMPLATES: [&str; 3] = [
    include_str!("../../../liquid-cli/skills/liquid-apps/SKILL.md"),
    include_str!("../../../liquid-cli/skills/liquid-tables/SKILL.md"),
    include_str!("../../../liquid-cli/skills/liquid-workspace/SKILL.md"),
];

pub(crate) fn liq_path() -> Result<String, String> {
    liquid_channel::liq_link().map(|link| link.to_string_lossy().into_owned())
}

pub(crate) fn skills(liq: &str) -> Vec<BridgeSkill> {
    LIQUID_SKILLS
        .iter()
        .zip(TEMPLATES)
        .map(|(name, template)| BridgeSkill {
            name: (*name).to_owned(),
            files: vec![BridgeCapabilityText {
                name: SKILL_FILE.to_owned(),
                text: template.replace(LIQ, liq),
            }],
        })
        .collect()
}

fn places(name: &str) -> impl Iterator<Item = &'static str> {
    let ours = LIQUID_SKILLS.iter().position(|own| *own == name);
    let template = ours.map_or("", |at| TEMPLATES[at]);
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
        let Some(text) = files.get_mut(SKILL_FILE) else {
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
