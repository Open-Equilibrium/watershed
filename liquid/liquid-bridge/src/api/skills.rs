use super::capabilities::{BridgeCapabilityText, BridgeSkill};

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

pub(crate) fn skills(liq: &str) -> Vec<BridgeSkill> {
    TEMPLATES
        .iter()
        .map(|template| BridgeSkill {
            name: front_matter(template, "name")
                .unwrap_or_default()
                .to_owned(),
            files: vec![BridgeCapabilityText {
                name: "SKILL.md".to_owned(),
                text: template.replace(LIQ, liq),
            }],
        })
        .collect()
}

pub(crate) fn is_ours(name: &str) -> bool {
    TEMPLATES
        .iter()
        .any(|template| front_matter(template, "name") == Some(name))
}
