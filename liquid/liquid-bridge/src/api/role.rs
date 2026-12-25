#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeAllows {
    pub read: bool,
    pub comment: bool,
    pub propose: bool,
    pub apply: bool,
    pub approve: bool,
    pub manage: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTargetKind {
    Workspace,
    Area,
    Table,
    Page,
    Source,
    App,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSensitive {
    Deletion,
    Permission,
    Grant,
    Automation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGrant {
    pub kind: BridgeTargetKind,
    pub id: Option<String>,
    pub allows: BridgeAllows,
    pub actions: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRoleSetup {
    pub name: String,
    pub grants: Vec<BridgeGrant>,
    pub sensitive: Vec<BridgeSensitive>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTemplate {
    CanManage,
    CanEdit,
    CanComment,
    CanView,
    CanSuggest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRole {
    pub id: String,
    pub setup: BridgeRoleSetup,
    pub template: Option<BridgeTemplate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRoleAllows {
    pub role: String,
    pub allows: BridgeAllows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAgentRole {
    pub agent: String,
    pub role: String,
}
