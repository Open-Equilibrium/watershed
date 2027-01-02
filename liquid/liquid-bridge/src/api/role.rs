use liquid_core::{Allows, Sensitive, Template};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTargetKind {
    Workspace,
    Area,
    Table,
    Page,
    Source,
    App,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGrant {
    pub kind: BridgeTargetKind,
    pub id: Option<String>,
    pub allows: Allows,
    pub actions: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRoleSetup {
    pub name: String,
    pub grants: Vec<BridgeGrant>,
    pub sensitive: Vec<Sensitive>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRole {
    pub id: String,
    pub setup: BridgeRoleSetup,
    pub template: Option<Template>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRoleAllows {
    pub role: String,
    pub allows: Allows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentRole {
    pub agent: String,
    pub role: String,
}
