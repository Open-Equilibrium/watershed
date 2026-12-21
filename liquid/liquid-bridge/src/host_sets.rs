use liquid_core::{CapabilityExport, ExportedSet};
use meta_harness_core::visible_name;

use crate::api::skills::names;
use crate::api::thread_tools::{BridgeHostSet, BridgeHostSets};
use crate::mirror::Mirror;

const MAX_NAME: usize = 64;

fn cut(name: &str, most: usize) -> &str {
    name[..name.floor_char_boundary(most)].trim()
}

fn taken_name(name: &str) -> String {
    let shown = |c: &char| visible_name(c.encode_utf8(&mut [0; 4])) == c.to_string();
    let plain: String = name.chars().filter(shown).collect();
    match cut(plain.trim(), MAX_NAME) {
        "" => "Set".to_owned(),
        name => name.to_owned(),
    }
}

fn unlike(name: String, taken: &[BridgeHostSet]) -> String {
    let is_free = |name: &String| {
        let name = name.to_lowercase();
        taken.iter().all(|set| set.name.to_lowercase() != name)
    };
    let numbered = (2..).map(|number| {
        let end = format!(" {number}");
        cut(&name, MAX_NAME - end.len()).to_owned() + &end
    });
    std::iter::once(name.clone())
        .chain(numbered)
        .find(is_free)
        .unwrap_or_default()
}

pub(crate) fn host_sets(export: &CapabilityExport) -> BridgeHostSets {
    let mut sets = Vec::new();
    for ExportedSet {
        id,
        name,
        skills,
        servers,
    } in export.sets.clone()
    {
        sets.push(BridgeHostSet {
            id,
            name: unlike(taken_name(&name), &sets),
            skills: skills.into_iter().collect(),
            servers: servers.into_iter().collect(),
        });
    }
    BridgeHostSets {
        default_set: export.default_set.clone(),
        sets,
        skills: export.skill_ids.clone().mirror(),
        servers: export.server_ids.clone().mirror(),
        liquid_skills: names().map(str::to_owned).collect(),
    }
}
