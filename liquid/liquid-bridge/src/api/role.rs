use liquid_core::{
    Allows, AreaId, BlockId, Grant, PageId, Role, RoleId, RoleSetup, Sensitive, SourceId, Target,
    Template,
};

use super::workspace::id;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeAllows {
    pub read: bool,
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
    CanView,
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

impl BridgeSensitive {
    pub(crate) fn of(kind: Sensitive) -> Self {
        match kind {
            Sensitive::Deletion => Self::Deletion,
            Sensitive::Permission => Self::Permission,
            Sensitive::Grant => Self::Grant,
            Sensitive::Automation => Self::Automation,
        }
    }

    fn to_core(self) -> Sensitive {
        match self {
            Self::Deletion => Sensitive::Deletion,
            Self::Permission => Sensitive::Permission,
            Self::Grant => Sensitive::Grant,
            Self::Automation => Sensitive::Automation,
        }
    }
}

impl BridgeAllows {
    pub(crate) fn of(allows: Allows) -> Self {
        Self {
            read: allows.read,
            propose: allows.propose,
            apply: allows.apply,
            approve: allows.approve,
            manage: allows.manage,
        }
    }

    fn to_core(self) -> Allows {
        Allows {
            read: self.read,
            propose: self.propose,
            apply: self.apply,
            approve: self.approve,
            manage: self.manage,
        }
    }
}

impl BridgeRoleSetup {
    fn of(setup: RoleSetup) -> Self {
        Self {
            sensitive: setup
                .sensitive
                .into_iter()
                .map(BridgeSensitive::of)
                .collect(),
            name: setup.name,
            grants: setup
                .grants
                .into_iter()
                .map(|grant| {
                    let (kind, id, actions) = match grant.target {
                        Target::Workspace => (BridgeTargetKind::Workspace, None, None),
                        Target::Area(area) => {
                            (BridgeTargetKind::Area, Some(area.to_string()), None)
                        }
                        Target::Table(table) => {
                            (BridgeTargetKind::Table, Some(table.to_string()), None)
                        }
                        Target::Page(page) => {
                            (BridgeTargetKind::Page, Some(page.to_string()), None)
                        }
                        Target::Source(source) => {
                            (BridgeTargetKind::Source, Some(source.to_string()), None)
                        }
                        Target::App { app, actions } => {
                            (BridgeTargetKind::App, Some(app.to_string()), actions)
                        }
                    };
                    BridgeGrant {
                        kind,
                        id,
                        allows: BridgeAllows::of(grant.allows),
                        actions,
                    }
                })
                .collect(),
        }
    }

    pub(crate) fn to_core(&self) -> Result<RoleSetup, String> {
        Ok(RoleSetup {
            name: self.name.clone(),
            sensitive: self.sensitive.iter().map(|kind| kind.to_core()).collect(),
            grants: self
                .grants
                .iter()
                .map(|grant| {
                    Ok(Grant {
                        target: match grant.kind {
                            BridgeTargetKind::Workspace => Target::Workspace,
                            BridgeTargetKind::Area => {
                                Target::Area(id(&grant.id, AreaId::parse, "area")?)
                            }
                            BridgeTargetKind::Table => {
                                Target::Table(id(&grant.id, BlockId::parse, "table")?)
                            }
                            BridgeTargetKind::Page => {
                                Target::Page(id(&grant.id, PageId::parse, "page")?)
                            }
                            BridgeTargetKind::Source => {
                                Target::Source(id(&grant.id, SourceId::parse, "source")?)
                            }
                            BridgeTargetKind::App => Target::App {
                                app: id(&grant.id, BlockId::parse, "app")?,
                                actions: grant.actions.clone(),
                            },
                        },
                        allows: grant.allows.to_core(),
                    })
                })
                .collect::<Result<_, String>>()?,
        })
    }
}

impl BridgeRole {
    pub(crate) fn of(role: Role) -> Self {
        Self {
            id: role.id.to_string(),
            setup: BridgeRoleSetup::of(role.setup),
            template: role.template.map(|template| match template {
                Template::CanManage => BridgeTemplate::CanManage,
                Template::CanEdit => BridgeTemplate::CanEdit,
                Template::CanView => BridgeTemplate::CanView,
            }),
        }
    }
}

pub(crate) fn role_id(text: &Option<String>) -> Result<RoleId, String> {
    id(text, RoleId::parse, "role")
}
