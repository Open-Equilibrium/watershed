use liquid_core::{Grant, Role, RoleSetup, Target};

use super::{Mirror, mirrors};
use crate::api::role::{BridgeGrant, BridgeRole, BridgeRoleSetup, BridgeTargetKind};
use crate::given::{each, given};

mirrors! {
    (role: Role) -> BridgeRole { id, setup, template }
    (setup: RoleSetup) -> BridgeRoleSetup { name, grants, sensitive }
}

impl Mirror<BridgeGrant> for Grant {
    fn mirror(self) -> BridgeGrant {
        let (kind, id, actions) = match self.target {
            Target::Workspace => (BridgeTargetKind::Workspace, None, None),
            Target::Area(area) => (BridgeTargetKind::Area, Some(area.mirror()), None),
            Target::Table(table) => (BridgeTargetKind::Table, Some(table.mirror()), None),
            Target::Page(page) => (BridgeTargetKind::Page, Some(page.mirror()), None),
            Target::Source(source) => (BridgeTargetKind::Source, Some(source.mirror()), None),
            Target::App { app, actions } => (BridgeTargetKind::App, Some(app.mirror()), actions),
        };
        BridgeGrant {
            kind,
            id,
            allows: self.allows,
            actions,
        }
    }
}

impl BridgeRoleSetup {
    pub(crate) fn to_core(&self) -> Result<RoleSetup, String> {
        Ok(RoleSetup {
            name: self.name.clone(),
            sensitive: self.sensitive.clone(),
            grants: each(&self.grants, |grant| {
                Ok(Grant {
                    target: match grant.kind {
                        BridgeTargetKind::Workspace => Target::Workspace,
                        BridgeTargetKind::Area => Target::Area(given(&grant.id, "area")?),
                        BridgeTargetKind::Table => Target::Table(given(&grant.id, "table")?),
                        BridgeTargetKind::Page => Target::Page(given(&grant.id, "page")?),
                        BridgeTargetKind::Source => Target::Source(given(&grant.id, "source")?),
                        BridgeTargetKind::App => Target::App {
                            app: given(&grant.id, "app")?,
                            actions: grant.actions.clone(),
                        },
                    },
                    allows: grant.allows,
                })
            })?,
        })
    }
}
