use meta_harness_core::{
    CapabilitySet, HostSets, InstructionOrigin, InstructionSource, ServerTool, ServerTools,
    ServerVersion, SetChoice, Sets, ThreadSet, ThreadTools, ToolChanges, Versions,
};

use super::{Mirror, fitting, mirrors, same_fields, same_kinds};
use crate::api::capability_sets::{BridgeToolChoice, BridgeToolMode};
use crate::api::skills::names;
use crate::api::thread_tools::{
    BridgeFollowedSets, BridgeHostSet, BridgeHostSets, BridgeInstructionOrigin,
    BridgeInstructionSource, BridgeServerTool, BridgeServerTools, BridgeServerVersion,
    BridgeSetChoice, BridgeSetChoiceKind, BridgeSetEntry, BridgeThreadSetKind, BridgeThreadTools,
    BridgeToolChanges, BridgeToolSwitch, BridgeVersions,
};
use crate::given::given;

same_kinds! {
    BridgeInstructionOrigin = InstructionOrigin { EveryAgent, Project, Agent }
}

same_fields! {
    BridgeToolChanges = ToolChanges { skills, servers }
}

mirrors! {
    (set: CapabilitySet) -> BridgeHostSet {
        id, name,
        skills: set.skills.into_iter().collect(),
        servers: set.servers.into_iter().collect(),
        tools: set.tools.mirror(),
    }
    (set: BridgeHostSet) -> CapabilitySet {
        id, name,
        skills: set.skills.into_iter().collect(),
        servers: set.servers.into_iter().collect(),
        tools: set.tools.mirror(),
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
    (tool: ServerTool) -> BridgeServerTool { name, description, reads }
    (seen: (String, ServerTools)) -> BridgeServerTools {
        server: seen.0,
        tools: seen.1.tools.mirror(),
        signs_in: seen.1.signs_in,
        seen_ms: seen.1.seen_ms.mirror(),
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

macro_rules! tool_choices {
    ($($core:path),*) => {$(
        impl<S: Mirror<String>> Mirror<BridgeToolChoice> for (S, $core) {
            fn mirror(self) -> BridgeToolChoice {
                use $core as Choice;
                let (mode, tools) = match self.1 {
                    Choice::All => (BridgeToolMode::All, Vec::new()),
                    Choice::ReadOnly => (BridgeToolMode::ReadOnly, Vec::new()),
                    Choice::Selected(tools) => (BridgeToolMode::Selected, tools.mirror()),
                };
                BridgeToolChoice {
                    server: self.0.mirror(),
                    mode,
                    tools,
                }
            }
        }

        impl Mirror<(String, $core)> for BridgeToolChoice {
            fn mirror(self) -> (String, $core) {
                use $core as Choice;
                let choice = match self.mode {
                    BridgeToolMode::All => Choice::All,
                    BridgeToolMode::ReadOnly => Choice::ReadOnly,
                    BridgeToolMode::Selected => Choice::Selected(self.tools.mirror()),
                };
                (self.server, choice)
            }
        }
    )*};
}

tool_choices!(liquid_core::ToolChoice, meta_harness_core::ToolChoice);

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
