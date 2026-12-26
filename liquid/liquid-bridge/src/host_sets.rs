use std::collections::BTreeMap;

use capability_rules::{LIQUID_SKILLS, is_liquid_skill};
use liquid_core::{BlockId, CapabilityExport, PageId, SetId, TakenSet, TakenSets};

use crate::api::capability_sets::BridgeSetLeft;
use crate::api::thread_tools::{BridgeHostSet, BridgeHostSets, BridgeSetEntry};
use crate::mirror::Mirror;

pub(crate) fn host_sets(export: &CapabilityExport) -> BridgeHostSets {
    BridgeHostSets {
        default_set: export.default_set.clone(),
        sets: export.sets.clone().mirror(),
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
