use std::collections::{BTreeMap, HashMap};

use meta_harness_core::{Change, Proposed, from_visible, visible, visible_name};

use super::capabilities::BridgeCheck;
use super::session::{AgentHost, run};

pub struct BridgeConfigProposal {
    pub number: u64,
    pub revision: u64,
    pub digest: String,
    pub skills: Vec<BridgeProposedSkill>,
    pub other_changes: bool,
}

pub struct BridgeProposedSkill {
    pub name: String,
    pub repository: Option<String>,
    pub commit: Option<String>,
    pub license: Option<String>,
    pub before: Option<HashMap<String, String>>,
    pub after: Option<HashMap<String, String>>,
}

fn shown(files: &BTreeMap<String, String>) -> HashMap<String, String> {
    files
        .iter()
        .map(|(path, text)| (visible_name(path), visible(text).replace('\t', "<U+0009>")))
        .collect()
}

impl AgentHost {
    pub fn configuration_proposals(&self) -> Result<Vec<BridgeConfigProposal>, String> {
        let pending = run(self.host.pending())?;
        if pending.is_empty() {
            return Ok(Vec::new());
        }
        let current = run(self.host.config())?;
        let mut reviews = Vec::new();
        for proposal in pending {
            let digest = proposal.proposed.digest();
            let (changes, mut sources) = match proposal.proposed {
                Proposed::Sourced {
                    changes, sources, ..
                } => (changes, sources),
                Proposed::Changes(changes) => (changes, BTreeMap::new()),
                Proposed::Restore(_) => continue,
            };
            let mut skills = Vec::new();
            let count = changes.len();
            for change in changes {
                if let Change::Skill { name, files } = change {
                    let source = sources.remove(&name);
                    skills.push(BridgeProposedSkill {
                        before: current.blocks.skills.get(&name).map(shown),
                        after: files.as_ref().map(shown),
                        name: visible_name(&name),
                        repository: source.as_ref().map(|s| visible_name(&s.repository)),
                        commit: source.as_ref().map(|s| visible_name(&s.commit)),
                        license: source.and_then(|s| s.license.map(|v| visible_name(&v))),
                    });
                }
            }
            if !skills.is_empty() {
                reviews.push(BridgeConfigProposal {
                    number: proposal.number,
                    revision: current.revision,
                    digest,
                    other_changes: skills.len() != count,
                    skills,
                });
            }
        }
        Ok(reviews)
    }

    pub fn check_proposed_file(&self, file: String, shown: String) -> Result<BridgeCheck, String> {
        self.capabilities_check(file, from_visible(&shown), false)
    }

    pub fn decide_configuration(
        &self,
        number: u64,
        revision: u64,
        digest: String,
        allow: bool,
    ) -> Result<(), String> {
        if allow {
            run(self.host.approve_reviewed(number, revision, &digest)).map(drop)
        } else {
            run(self.host.reject(number))
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn literal_markers_remain_distinct_from_hidden_characters() {
        let raw = "<U+200B>\u{200b}\t\r\n";
        let files = super::shown(&[("SKILL.md".to_owned(), raw.to_owned())].into());
        assert_eq!(
            files["SKILL.md"],
            "<U+003C>U+200B><U+200B><U+0009><U+000D>\n"
        );
        assert_eq!(super::from_visible(&files["SKILL.md"]), raw);
    }
}
