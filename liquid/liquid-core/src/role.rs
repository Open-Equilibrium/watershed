use std::fmt;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::model::{self, AREA, NAME, PAGES, SORT, TABLES};
use crate::source::SOURCES;
use crate::store::Store;
use crate::workspace::Written;
use crate::{
    AreaId, BlockId, Changed, Document, Error, PageId, Permission, RoleId, SourceId, Workspace,
};

const ROLES: &str = "roles";
const GRANTS: &str = "grants";
const SENSITIVE: &str = "sensitive";
pub(crate) const PROTECTED: &str = "protected";

pub const MAX_ROLES: usize = 100;
pub const MAX_GRANTS: usize = 500;
pub const MAX_ROLE_NAME: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Capability {
    Read,
    Propose,
    Apply,
    Approve,
    Manage,
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Read => "Read",
            Self::Propose => "Propose",
            Self::Apply => "Apply",
            Self::Approve => "Approve",
            Self::Manage => "Manage",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allows {
    pub read: bool,
    pub propose: bool,
    pub apply: bool,
    pub approve: bool,
    pub manage: bool,
}

impl Allows {
    pub(crate) const ALL: Self = Self {
        read: true,
        propose: true,
        apply: true,
        approve: true,
        manage: true,
    };

    fn with(self, other: Self) -> Self {
        Self {
            read: self.read || other.read,
            propose: self.propose || other.propose,
            apply: self.apply || other.apply,
            approve: self.approve || other.approve,
            manage: self.manage || other.manage,
        }
    }

    pub(crate) fn both(self, other: Self) -> Self {
        Self {
            read: self.read && other.read,
            propose: self.propose && other.propose,
            apply: self.apply && other.apply,
            approve: self.approve && other.approve,
            manage: self.manage && other.manage,
        }
    }

    pub fn allows(&self, capability: Capability) -> bool {
        match capability {
            Capability::Read => self.read,
            Capability::Propose => self.propose,
            Capability::Apply => self.apply,
            Capability::Approve => self.approve,
            Capability::Manage => self.manage,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Workspace,
    Area(AreaId),
    Table(BlockId),
    Page(PageId),
    Source(SourceId),
    App {
        app: BlockId,
        actions: Option<Vec<String>>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sensitive {
    Deletion,
    Permission,
    Grant,
    Automation,
}

impl Sensitive {
    pub const ALL: [Self; 4] = [
        Self::Deletion,
        Self::Permission,
        Self::Grant,
        Self::Automation,
    ];
}

fn every_sensitive() -> Vec<Sensitive> {
    Sensitive::ALL.into()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub target: Target,
    pub allows: Allows,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleSetup {
    pub name: String,
    pub grants: Vec<Grant>,
    #[serde(default = "every_sensitive")]
    pub sensitive: Vec<Sensitive>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Template {
    CanManage,
    CanEdit,
    CanView,
}

impl Template {
    const ALL: [Self; 3] = [Self::CanManage, Self::CanEdit, Self::CanView];

    pub fn id(self) -> RoleId {
        RoleId::stored(match self {
            Self::CanManage => "00000000000000000000000000000001",
            Self::CanEdit => "00000000000000000000000000000002",
            Self::CanView => "00000000000000000000000000000003",
        })
    }

    fn of(role: &RoleId) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|template| template.id() == *role)
    }

    fn setup(self) -> RoleSetup {
        let (name, allows) = match self {
            Self::CanManage => ("Can manage", Allows::ALL),
            Self::CanEdit => (
                "Can edit",
                Allows {
                    read: true,
                    apply: true,
                    ..Allows::default()
                },
            ),
            Self::CanView => (
                "Can view",
                Allows {
                    read: true,
                    ..Allows::default()
                },
            ),
        };
        RoleSetup {
            name: name.into(),
            grants: vec![Grant {
                target: Target::Workspace,
                allows,
            }],
            sensitive: Sensitive::ALL.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Role {
    pub id: RoleId,
    pub setup: RoleSetup,
    pub template: Option<Template>,
    readable: bool,
}

fn stored(doc: &AutoCommit, map: &ObjId, role: &str) -> Option<(RoleSetup, bool)> {
    let entry = model::live_in(doc, map, role)?;
    let grants: Option<Vec<Grant>> =
        model::string(doc, &entry, GRANTS).and_then(|json| serde_json::from_str(&json).ok());
    let readable = grants.is_some();
    let sensitive = model::string(doc, &entry, SENSITIVE)
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_else(every_sensitive);
    Some((
        RoleSetup {
            name: model::string(doc, &entry, NAME)?,
            grants: grants.unwrap_or_default(),
            sensitive,
        },
        readable,
    ))
}

pub(crate) fn read(doc: &AutoCommit) -> Vec<Role> {
    let map = model::child(doc, &ROOT, ROLES);
    let mut roles: Vec<Role> = Template::ALL
        .into_iter()
        .map(|template| {
            let (setup, readable) = map
                .as_ref()
                .and_then(|map| stored(doc, map, template.id().as_str()))
                .unwrap_or_else(|| (template.setup(), true));
            Role {
                id: template.id(),
                setup,
                template: Some(template),
                readable,
            }
        })
        .collect();
    if let Some(map) = map {
        for listed in model::sorted_in(doc, &map) {
            let id = RoleId::stored(&listed.id);
            if Template::of(&id).is_some() {
                continue;
            }
            if let Some((setup, readable)) = stored(doc, &map, &listed.id) {
                roles.push(Role {
                    id,
                    setup,
                    template: None,
                    readable,
                });
            }
        }
    }
    roles
}

fn top(doc: &mut AutoCommit) -> Result<ObjId, Error> {
    match model::child(doc, &ROOT, ROLES) {
        Some(map) => Ok(map),
        None => Ok(doc.put_object(ROOT, ROLES, ObjType::Map)?),
    }
}

fn put(doc: &mut AutoCommit, role: &RoleId, setup: &RoleSetup) -> Result<(), Error> {
    let map = top(doc)?;
    let grants = serde_json::to_string(&setup.grants).map_err(|_| Error::WrongKind)?;
    let sensitive = serde_json::to_string(&setup.sensitive).map_err(|_| Error::WrongKind)?;
    let entry = match model::live_in(doc, &map, role.as_str()) {
        Some(entry) => entry,
        None => {
            let siblings = model::sorted_in(doc, &map);
            let last = siblings.last().map(|entry| entry.id.as_str());
            let sort = model::sort_after(&siblings, last)?;
            model::insert_in(doc, &map, role.as_str(), &[(SORT, &sort)])?
        }
    };
    doc.put(&entry, NAME, setup.name.as_str())?;
    doc.put(&entry, GRANTS, grants)?;
    doc.put(&entry, SENSITIVE, sensitive)?;
    Ok(())
}

fn written() -> Written {
    Written::new(Document::Workspace, Changed::Roles)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Workspace,
    Area(AreaId),
    Page(PageId),
    Table(BlockId),
    Source(SourceId),
}

impl Scope {
    pub(crate) fn target(&self) -> Target {
        match self {
            Self::Workspace => Target::Workspace,
            Self::Area(area) => Target::Area(area.clone()),
            Self::Page(page) => Target::Page(page.clone()),
            Self::Table(table) => Target::Table(table.clone()),
            Self::Source(source) => Target::Source(source.clone()),
        }
    }
}

fn manages(role: &Role) -> bool {
    role.template == Some(Template::CanManage) && role.readable
}

fn protected_in(doc: &AutoCommit, map: &str, id: &str) -> bool {
    model::entry(doc, map, id).is_some_and(|entry| entry.get(PROTECTED) == Some("true"))
}

fn guarded(role: &Role, area: &AreaId, own: &Target, protected: bool) -> Allows {
    let inherited = inherited(role, area);
    let own = role
        .setup
        .grants
        .iter()
        .filter(|grant| grant.target == *own)
        .fold(Allows::default(), |all, grant| all.with(grant.allows));
    if protected {
        Allows {
            read: inherited.read,
            ..Allows::default()
        }
        .with(own)
    } else {
        inherited.with(own)
    }
}

fn inherited(role: &Role, area: &AreaId) -> Allows {
    role.setup
        .grants
        .iter()
        .filter(|grant| match &grant.target {
            Target::Workspace => true,
            Target::Area(granted) => granted == area,
            Target::Table(_) | Target::Page(_) | Target::Source(_) | Target::App { .. } => false,
        })
        .fold(Allows::default(), |all, grant| all.with(grant.allows))
}

impl<S: Store> Workspace<S> {
    pub fn roles(&mut self) -> Result<Vec<Role>, Error> {
        Ok(read(self.doc(&Document::Workspace)?))
    }

    pub(crate) fn role(&mut self, role: &RoleId) -> Result<Role, Error> {
        self.roles()?
            .into_iter()
            .find(|found| found.id == *role)
            .ok_or(Error::NotFound)
    }

    pub fn allows(&mut self, role: &RoleId, table: &BlockId) -> Result<Allows, Error> {
        let role = self.role(role)?;
        if manages(&role) {
            return Ok(Allows::ALL);
        }
        let doc = self.doc(&Document::Workspace)?;
        let entry = model::live(doc, TABLES, table.as_str()).ok_or(Error::NotFound)?;
        let area = AreaId::stored(&model::string(doc, &entry, AREA).unwrap_or_default());
        let protected = matches!(
            doc.get(&entry, PROTECTED)?,
            Some((automerge::Value::Scalar(value), _))
                if value.as_ref() == &automerge::ScalarValue::Boolean(true)
        );
        Ok(guarded(
            &role,
            &area,
            &Target::Table(table.clone()),
            protected,
        ))
    }

    pub fn allows_page(&mut self, role: &RoleId, page: &PageId) -> Result<Allows, Error> {
        let role = self.role(role)?;
        if manages(&role) {
            return Ok(Allows::ALL);
        }
        let area = self.area_of(page)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        let protected = protected_in(doc, PAGES, page.as_str());
        Ok(guarded(
            &role,
            &area,
            &Target::Page(page.clone()),
            protected,
        ))
    }

    pub fn allows_source(&mut self, role: &RoleId, source: &SourceId) -> Result<Allows, Error> {
        let role = self.role(role)?;
        if manages(&role) {
            return Ok(Allows::ALL);
        }
        let area = self.area_of_source(source)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        let protected = protected_in(doc, SOURCES, source.as_str());
        Ok(guarded(
            &role,
            &area,
            &Target::Source(source.clone()),
            protected,
        ))
    }

    pub(crate) fn scope_allows(&mut self, role: &RoleId, scope: &Scope) -> Result<Allows, Error> {
        match scope {
            Scope::Workspace => {
                let role = self.role(role)?;
                if manages(&role) {
                    return Ok(Allows::ALL);
                }
                Ok(role
                    .setup
                    .grants
                    .iter()
                    .filter(|grant| grant.target == Target::Workspace)
                    .fold(Allows::default(), |all, grant| all.with(grant.allows)))
            }
            Scope::Area(area) => self.allows_area(role, area),
            Scope::Page(page) => self.allows_page(role, page),
            Scope::Table(table) => self.allows(role, table),
            Scope::Source(source) => self.allows_source(role, source),
        }
    }

    pub fn allows_area(&mut self, role: &RoleId, area: &AreaId) -> Result<Allows, Error> {
        let role = self.role(role)?;
        if role.template == Some(Template::CanManage) && role.readable {
            return Ok(Allows::ALL);
        }
        Ok(inherited(&role, area))
    }

    pub(crate) fn app_allows(
        &mut self,
        permission: &Permission,
        area: &AreaId,
        app: &BlockId,
        action: Option<&str>,
    ) -> Result<Allows, Error> {
        match permission {
            Permission::Owner => Ok(Allows::ALL),
            Permission::Role(role) => self.role_app_allows(role, area, app, action),
            Permission::Agent {
                role,
                grant_role,
                area: only,
            } => {
                if only.as_ref().is_some_and(|only| only != area) {
                    return Ok(Allows::default());
                }
                Ok(self
                    .role_app_allows(role, area, app, action)?
                    .both(self.role_app_allows(grant_role, area, app, action)?))
            }
        }
    }

    fn role_app_allows(
        &mut self,
        role: &RoleId,
        area: &AreaId,
        app: &BlockId,
        action: Option<&str>,
    ) -> Result<Allows, Error> {
        let role = self.role(role)?;
        if role.template == Some(Template::CanManage) && role.readable {
            return Ok(Allows::ALL);
        }
        let inherited = inherited(&role, area);
        let own: Vec<(Allows, &Option<Vec<String>>)> = role
            .setup
            .grants
            .iter()
            .filter_map(|grant| match &grant.target {
                Target::App {
                    app: target,
                    actions,
                } if target == app => Some((grant.allows, actions)),
                _ => None,
            })
            .collect();
        let names = |actions: &Option<Vec<String>>| {
            action.is_some_and(|name| {
                actions
                    .as_ref()
                    .is_none_or(|listed| listed.iter().any(|known| known == name))
            })
        };
        Ok(Allows {
            read: inherited.read || own.iter().any(|(allows, _)| allows.read),
            apply: inherited.apply
                || own
                    .iter()
                    .any(|(allows, actions)| allows.apply && names(actions)),
            ..Allows::default()
        })
    }

    fn check_role(&mut self, setup: &RoleSetup) -> Result<(), Error> {
        if setup.name.chars().count() > MAX_ROLE_NAME {
            return Err(Error::TooLong);
        }
        if setup.grants.len() > MAX_GRANTS {
            return Err(Error::TooMany);
        }
        let areas = self.areas()?;
        for grant in &setup.grants {
            match &grant.target {
                Target::Workspace => {}
                Target::Area(area) => {
                    if !areas.iter().any(|known| known.id == *area) {
                        return Err(Error::NotFound);
                    }
                }
                Target::Table(table) => {
                    self.table_doc(table)?;
                }
                Target::Page(page) => {
                    self.area_of(page)?;
                }
                Target::Source(source) => {
                    self.area_of_source(source)?;
                    let read_only = Allows {
                        read: true,
                        ..Allows::default()
                    };
                    if grant.allows != read_only && grant.allows != Allows::default() {
                        return Err(Error::WrongKind);
                    }
                }
                Target::App { .. } => {}
            }
        }
        Ok(())
    }

    pub(crate) fn write_create_role(&mut self, setup: &RoleSetup) -> Result<Written, Error> {
        self.check_role(setup)?;
        if self.roles()?.len() >= MAX_ROLES + Template::ALL.len() {
            return Err(Error::TooMany);
        }
        let role = RoleId::new()?;
        put(self.doc(&Document::Workspace)?, &role, setup)?;
        let mut written = written();
        written.created = Some(crate::Created::Role(role));
        Ok(written)
    }

    pub(crate) fn write_set_role(
        &mut self,
        role: &RoleId,
        setup: &RoleSetup,
    ) -> Result<Written, Error> {
        if Template::of(role) == Some(Template::CanManage) {
            return Err(Error::NotAllowed);
        }
        self.role(role)?;
        self.check_role(setup)?;
        put(self.doc(&Document::Workspace)?, role, setup)?;
        Ok(written())
    }

    pub(crate) fn write_remove_role(&mut self, role: &RoleId) -> Result<Written, Error> {
        if Template::of(role).is_some()
            || self
                .automations()?
                .iter()
                .any(|automation| automation.role == *role)
            || self
                .agent_roles()?
                .iter()
                .any(|(_, assigned)| assigned == role)
        {
            return Err(Error::NotAllowed);
        }
        self.role(role)?;
        let doc = self.doc(&Document::Workspace)?;
        let map = top(doc)?;
        let entry = model::live_in(doc, &map, role.as_str()).ok_or(Error::NotFound)?;
        model::mark_deleted(doc, &entry)?;
        Ok(written())
    }

    pub(crate) fn write_protect(
        &mut self,
        scope: &Scope,
        kept: &[RoleId],
    ) -> Result<Written, Error> {
        let own = scope.target();
        for role in self.roles()? {
            let others = role
                .setup
                .grants
                .iter()
                .filter(|grant| grant.target != own)
                .count();
            if kept.contains(&role.id)
                && role.template != Some(Template::CanManage)
                && others >= MAX_GRANTS
            {
                return Err(Error::TooMany);
            }
        }
        self.set_protected(scope, false)?;
        let mut snapshots = Vec::new();
        for role in self.roles()? {
            if role.template == Some(Template::CanManage) {
                continue;
            }
            let allows = if kept.contains(&role.id) {
                let allows = self.scope_allows(&role.id, scope)?;
                Some(match scope {
                    Scope::Source(_) => Allows {
                        read: allows.read,
                        ..Allows::default()
                    },
                    _ => allows,
                })
            } else {
                None
            };
            snapshots.push((role, allows));
        }
        for role in kept {
            self.role(role)?;
        }
        let doc = self.doc(&Document::Workspace)?;
        for (role, allows) in snapshots {
            let had = role.setup.grants.iter().any(|grant| grant.target == own);
            if allows.is_none() && !had {
                continue;
            }
            let mut setup = role.setup;
            setup.grants.retain(|grant| grant.target != own);
            if let Some(allows) = allows {
                setup.grants.push(Grant {
                    target: own.clone(),
                    allows,
                });
            }
            put(doc, &role.id, &setup)?;
        }
        let mut written = self.set_protected(scope, true)?;
        written.touched.push(Document::Workspace);
        written.changed.push(Changed::Roles);
        Ok(written)
    }

    pub(crate) fn write_unprotect(&mut self, scope: &Scope) -> Result<Written, Error> {
        self.set_protected(scope, false)
    }

    pub(crate) fn carry_page_protection(
        &mut self,
        area: &AreaId,
        page: &PageId,
        table: &BlockId,
    ) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        for mut role in read(doc) {
            let Some(allows) = role
                .setup
                .grants
                .iter()
                .filter(|grant| grant.target == Target::Page(page.clone()))
                .map(|grant| grant.allows)
                .reduce(Allows::with)
            else {
                continue;
            };
            if role.setup.grants.len() >= MAX_GRANTS {
                return Err(Error::TooMany);
            }
            role.setup.grants.push(Grant {
                target: Target::Table(table.clone()),
                allows,
            });
            put(doc, &role.id, &role.setup)?;
        }
        if protected_in(
            self.doc(&Document::Area(area.clone()))?,
            PAGES,
            page.as_str(),
        ) {
            self.set_protected(&Scope::Table(table.clone()), true)?;
        }
        Ok(())
    }

    fn set_protected(&mut self, scope: &Scope, protected: bool) -> Result<Written, Error> {
        match scope {
            Scope::Table(table) => {
                let doc = self.doc(&Document::Workspace)?;
                let entry = model::live(doc, TABLES, table.as_str()).ok_or(Error::NotFound)?;
                doc.put(&entry, PROTECTED, protected)?;
                Ok(Written::new(Document::Workspace, Changed::Tables))
            }
            Scope::Page(page) => {
                let area = self.area_of(page)?;
                let doc = self.doc(&Document::Area(area.clone()))?;
                let entry = model::live(doc, PAGES, page.as_str()).ok_or(Error::NotFound)?;
                doc.put(&entry, PROTECTED, protected)?;
                Ok(Written::new(
                    Document::Area(area.clone()),
                    Changed::Pages(area),
                ))
            }
            Scope::Source(source) => {
                let area = self.area_of_source(source)?;
                let doc = self.doc(&Document::Area(area.clone()))?;
                let map = model::child(doc, &ROOT, SOURCES).ok_or(Error::NotFound)?;
                let entry = model::live_in(doc, &map, source.as_str()).ok_or(Error::NotFound)?;
                doc.put(&entry, PROTECTED, protected)?;
                Ok(Written::new(
                    Document::Area(area.clone()),
                    Changed::Pages(area),
                ))
            }
            Scope::Workspace | Scope::Area(_) => Err(Error::NotAllowed),
        }
    }

    pub(crate) fn grants_left(
        &mut self,
        gone: &[Target],
        written: &mut Written,
    ) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        let mut touched = false;
        for mut role in read(doc) {
            if !role
                .setup
                .grants
                .iter()
                .any(|grant| gone.contains(&grant.target))
            {
                continue;
            }
            role.setup
                .grants
                .retain(|grant| !gone.contains(&grant.target));
            put(doc, &role.id, &role.setup)?;
            touched = true;
        }
        if touched {
            written.touched.push(Document::Workspace);
            written.changed.push(Changed::Roles);
        }
        Ok(())
    }
}
