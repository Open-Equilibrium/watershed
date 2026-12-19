use std::collections::BTreeMap;

use meta_harness_core::Change;

const LIQ: &str = "{{LIQ}}";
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

pub(crate) fn is_ours(name: &str) -> bool {
    TEMPLATES
        .iter()
        .any(|template| front_matter(template, "name") == Some(name))
}
