use std::collections::BTreeMap;

use capability_rules::{
    LIQUID_SKILLS, MAX_NAME, MAX_TOOLS, ToolChoice, is_liquid_skill, is_tool_name,
};
use liquid_core::{
    BlockId, CapabilityExport, ExportedSet, PageId, SetId, TakenSet, TakenSets, cut_name, unlike,
};
use meta_harness_core::visible_name;

use crate::api::capability_sets::BridgeSetLeft;
use crate::api::thread_tools::{BridgeHostSet, BridgeHostSets, BridgeSetEntry};
use crate::mirror::Mirror;

fn taken_name(name: &str) -> String {
    let shown = |c: &char| visible_name(c.encode_utf8(&mut [0; 4])) == c.to_string();
    let plain: String = name.chars().filter(shown).collect();
    match cut_name(plain.trim(), MAX_NAME) {
        "" => "Set".to_owned(),
        name => name.to_owned(),
    }
}

fn taken_choice(choice: ToolChoice) -> ToolChoice {
    let ToolChoice::Selected(tools) = choice else {
        return choice;
    };
    let mut tools: Vec<_> = tools.into_iter().collect();
    tools.retain(|(tool, _)| is_tool_name(tool));
    tools.sort_by_key(|(_, on)| !on);
    tools.truncate(MAX_TOOLS);
    ToolChoice::Selected(tools.into_iter().collect())
}

pub(crate) fn host_sets(export: &CapabilityExport) -> BridgeHostSets {
    let mut sets: Vec<BridgeHostSet> = Vec::new();
    for ExportedSet {
        id,
        name,
        skills,
        servers,
        tools,
    } in export.sets.clone()
    {
        let taken = |name: &str| sets.iter().any(|set| set.name.to_lowercase() == name);
        let name = unlike(&taken_name(&name), MAX_NAME, taken);
        sets.push(BridgeHostSet {
            id,
            name,
            skills: skills.into_iter().collect(),
            servers: servers.into_iter().collect(),
            tools: (tools.into_iter())
                .map(|(server, choice)| (server, taken_choice(choice)).mirror())
                .collect(),
        });
    }
    BridgeHostSets {
        default_set: export.default_set.clone(),
        sets,
        skills: export.skill_ids.clone().mirror(),
        servers: export.server_ids.clone().mirror(),
        liquid_skills: LIQUID_SKILLS.map(str::to_owned).into(),
    }
}

fn known_ids<T>(entries: &[BridgeSetEntry], read: fn(&str) -> Option<T>) -> BTreeMap<String, T> {
    let read = |entry: &BridgeSetEntry| Some((entry.name.clone(), read(&entry.id)?));
    entries.iter().filter_map(read).collect()
}

pub(crate) fn taken_sets(held: &BridgeHostSets) -> TakenSets {
    let set = |set: &BridgeHostSet| {
        Some(TakenSet {
            id: SetId::parse(&set.id)?,
            name: set.name.clone(),
            skills: set.skills.iter().cloned().collect(),
            servers: set.servers.iter().cloned().collect(),
            tools: set.tools.clone().mirror(),
        })
    };
    TakenSets {
        default: held.default_set.as_deref().and_then(SetId::parse),
        sets: held.sets.iter().filter_map(set).collect(),
        skill_ids: known_ids(&held.skills, PageId::parse),
        server_ids: known_ids(&held.servers, BlockId::parse),
    }
}

pub(crate) fn left_out<S, M>(
    held: BridgeHostSets,
    taken: &TakenSets,
    skills: &BTreeMap<String, S>,
    servers: &BTreeMap<String, M>,
) -> Vec<BridgeSetLeft> {
    let usable = |id: &str| (taken.sets.iter()).any(|set| set.id.as_str() == id && set.is_usable());
    let mut left = Vec::new();
    for set in held.sets {
        let name = set.name;
        if !usable(&set.id) {
            left.push(BridgeSetLeft { name, entry: None });
            continue;
        }
        let skills = (set.skills.into_iter())
            .filter(|entry| !is_liquid_skill(entry) && !skills.contains_key(entry));
        let servers = (set.servers.into_iter()).filter(|entry| !servers.contains_key(entry));
        left.extend(skills.chain(servers).map(|entry| BridgeSetLeft {
            name: name.clone(),
            entry: Some(entry),
        }));
    }
    left
}
