use meta_harness_core::{
    CapabilitySet, HostSets, InstructionSource, ServerVersion, SetChoice,
    Sets, ThreadSet, ThreadTools, ToolChanges, Versions,
};

use super::{Mirror, fitting, mirrors, same_fields};
use crate::api::skills::names;
use crate::api::thread_tools::{
    BridgeFollowedSets, BridgeHostSet, BridgeHostSets, BridgeInstructionSource, BridgeServerVersion, BridgeSetChoice, BridgeSetChoiceKind, BridgeSetEntry,
    BridgeThreadSetKind, BridgeThreadTools, BridgeToolChanges, BridgeToolSwitch, BridgeVersions,
};
use crate::given::given;

same_fields! {
    BridgeToolChanges = ToolChanges { skills, servers }
}

mirrors! {
    (set: CapabilitySet) -> BridgeHostSet {
        id, name,
        skills: set.skills.into_iter().collect(),
        servers: set.servers.into_iter().collect(),
        switched_off: set.switched_off.into_iter().collect(),
    }
    (set: BridgeHostSet) -> CapabilitySet {
        id, name,
        skills: set.skills.into_iter().collect(),
        servers: set.servers.into_iter().collect(),
        switched_off: set.switched_off.into_iter().collect(),
    }
    (sets: Sets) -> BridgeHostSets {
        default_set: sets.default, sets,
        skills: sets.skill_ids.mirror(),
        servers: sets.server_ids.mirror(),
        liquid_skills: names().map(str::to_owned).collect(),
    }
    (sets: BridgeHostSets) -> Sets {
        default: sets.default_set, sets,
        skill_ids: sets.skills.mirror(),
        server_ids: sets.servers.mirror(),
        sent: None,
    }
    (held: HostSets) -> BridgeFollowedSets {
        workspace: held.follows.map(|follows| follows.workspace),
        sets: held.sets.mirror(),
    }
    (entry: (String, String)) -> BridgeSetEntry { name: entry.0, id: entry.1 }
    (switch: (String, bool)) -> BridgeToolSwitch { name: switch.0, enabled: switch.1 }
    (source: InstructionSource) -> BridgeInstructionSource { origin, name, changed }
    (found: (String, ServerVersion)) -> BridgeServerVersion {
        server: found.0,
        package: found.1.package,
        current: found.1.current,
        latest: found.1.latest,
        newer: found.1.newer,
        released_ms: fitting(found.1.released_ms),
        checked_ms: fitting(found.1.checked_ms),
        error: found.1.error,
    }
    (versions: Versions) -> BridgeVersions { check, servers }
}

impl Mirror<(String, String)> for BridgeSetEntry {
    fn mirror(self) -> (String, String) {
        (self.name, self.id)
    }
}

impl Mirror<(String, bool)> for BridgeToolSwitch {
    fn mirror(self) -> (String, bool) {
        (self.name, self.enabled)
    }
}

impl Mirror<BridgeThreadTools> for ThreadTools {
    fn mirror(self) -> BridgeThreadTools {
        let (kind, set_id) = match self.set {
            ThreadSet::None => (BridgeThreadSetKind::NoSet, None),
            ThreadSet::Id(id) => (BridgeThreadSetKind::OneSet, Some(id)),
            ThreadSet::Custom => (BridgeThreadSetKind::Custom, None),
        };
        BridgeThreadTools {
            kind,
            set_id,
            changes: self.changes.mirror(),
            pending: self.pending,
            reaches_lost: self.reaches_lost,
        }
    }
}

impl BridgeSetChoice {
    pub(crate) fn no_set() -> Self {
        Self {
            kind: BridgeSetChoiceKind::NoSet,
            id: None,
        }
    }

    pub(crate) fn to_core(&self) -> Result<SetChoice, String> {
        Ok(match self.kind {
            BridgeSetChoiceKind::DefaultSet => SetChoice::Default,
            BridgeSetChoiceKind::NoSet => SetChoice::None,
            BridgeSetChoiceKind::OneSet => SetChoice::Id(given(&self.id, "set")?),
        })
    }
}
