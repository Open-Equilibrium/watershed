use std::collections::HashSet;
use std::fmt;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::assign::known;
use crate::model::{self, AREA, NAME, PAGES, TABLES};
use crate::source::SOURCES;
use crate::store::Store;
use crate::workspace::Written;
use crate::{
    AgentProfileId, AreaId, BlockId, Changed, Document, Error, PageEntry, PageId, Permission,
    Place, RoleId, SourceId, Workspace,
};

pub(crate) const ROLES: &str = "roles";
const GRANTS: &str = "grants";
const SENSITIVE: &str = "sensitive";
pub(crate) const PROTECTED: &str = "protected";

pub const MAX_ROLES: usize = 100;
pub const MAX_GRANTS: usize = 500;
pub const MAX_ROLE_NAME: usize = 200;

type Granted = (RoleId, Grant);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Capability {
    Read,
    Comment,
    Propose,
    Apply,
    Approve,
    Manage,
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Read => "Read",
            Self::Comment => "Comment",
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
    #[serde(default)]
    pub comment: bool,
    pub propose: bool,
    pub apply: bool,
    pub approve: bool,
    pub manage: bool,
}

impl Allows {
    pub(crate) const ALL: Self = Self {
        read: true,
        comment: true,
        propose: true,
        apply: true,
        approve: true,
        manage: true,
    };

    fn with(self, other: Self) -> Self {
        Self {
            read: self.read || other.read,
            comment: self.comment || other.comment,
            propose: self.propose || other.propose,
            apply: self.apply || other.apply,
            approve: self.approve || other.approve,
            manage: self.manage || other.manage,
        }
    }

    pub(crate) fn both(self, other: Self) -> Self {
        let suggests = |allows: Self| allows.propose || allows.apply;
        Self {
            read: self.read && other.read,
            comment: self.comment && other.comment,
            propose: suggests(self) && suggests(other),
            apply: self.apply && other.apply,
            approve: self.approve && other.approve,
            manage: self.manage && other.manage,
        }
    }

    fn within(self, limit: Self) -> bool {
        self.both(limit)
            == Self {
                propose: self.propose || self.apply,
                ..self
            }
    }

    pub fn allows(&self, capability: Capability) -> bool {
        match capability {
            Capability::Read => self.read,
            Capability::Comment => self.comment,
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
    CanComment,
    CanView,
    CanSuggest,
}

impl Template {
    const ALL: [Self; 5] = [
        Self::CanManage,
        Self::CanEdit,
        Self::CanSuggest,
        Self::CanComment,
        Self::CanView,
    ];

    pub fn id(self) -> RoleId {
        RoleId::stored(match self {
            Self::CanManage => "00000000000000000000000000000001",
            Self::CanEdit => "00000000000000000000000000000002",
            Self::CanView => "00000000000000000000000000000003",
            Self::CanComment => "00000000000000000000000000000004",
            Self::CanSuggest => "00000000000000000000000000000005",
        })
    }

    pub(crate) fn kept(role: &RoleId) -> RoleId {
        let kept = match Self::of(role) {
            Some(Self::CanManage | Self::CanEdit) => Self::CanEdit,
            Some(Self::CanSuggest) => Self::CanSuggest,
            Some(Self::CanComment) => Self::CanComment,
            Some(Self::CanView) | None => Self::CanView,
        };
        kept.id()
    }

    fn of(role: &RoleId) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|template| template.id() == *role)
    }

    fn setup(self) -> RoleSetup {
        let name = match self {
            Self::CanManage => "Can manage",
            Self::CanEdit => "Can edit",
            Self::CanComment => "Can comment",
            Self::CanView => "Can view",
            Self::CanSuggest => "Can suggest",
        };
        let allows = if self == Self::CanManage {
            Allows::ALL
        } else {
            Allows {
                read: true,
                comment: self != Self::CanView,
                propose: self == Self::CanSuggest,
                apply: self == Self::CanEdit,
                ..Allows::default()
            }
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

fn read_role(doc: &AutoCommit, id: RoleId) -> Option<Role> {
    let template = Template::of(&id);
    let (setup, readable) = model::child(doc, &ROOT, ROLES)
        .and_then(|map| stored(doc, &map, id.as_str()))
        .or_else(|| Some((template?.setup(), true)))?;
    Some(Role {
        id,
        setup,
        template,
        readable,
    })
}

pub(crate) fn read(doc: &AutoCommit) -> Vec<Role> {
    let custom = model::sorted(doc, ROLES)
        .into_iter()
        .map(|entry| RoleId::stored(&entry.id))
        .filter(|id| Template::of(id).is_none());
    Template::ALL
        .into_iter()
        .map(Template::id)
        .chain(custom)
        .filter_map(|id| read_role(doc, id))
        .collect()
}

fn put(doc: &mut AutoCommit, role: &RoleId, setup: &RoleSetup) -> Result<(), Error> {
    let map = model::top(doc, ROLES)?;
    let grants = serde_json::to_string(&setup.grants).map_err(|_| Error::WrongKind)?;
    let sensitive = serde_json::to_string(&setup.sensitive).map_err(|_| Error::WrongKind)?;
    let entry = match model::live_in(doc, &map, role.as_str()) {
        Some(entry) => entry,
        None => model::insert_under(doc, &map, role.as_str(), None, Place::Last, &[])?,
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

pub(crate) struct Protection {
    protected: bool,
    grants: Vec<(Allows, RoleId)>,
}

impl Protection {
    pub(crate) fn owner_only() -> Self {
        Self {
            protected: true,
            grants: Vec::new(),
        }
    }
}

fn direct(role: &Role, target: &Target) -> Option<Allows> {
    role.setup
        .grants
        .iter()
        .filter(|grant| grant.target == *target)
        .map(|grant| grant.allows)
        .reduce(Allows::with)
}

fn app_within(
    (app, actions, allows): (&BlockId, Option<&[String]>, Allows),
    everywhere: Allows,
    limit: &Role,
) -> bool {
    let same =
        |grant: &&Grant| matches!(&grant.target, Target::App { app: known, .. } if known == app);
    let limits: Vec<&Grant> = limit.setup.grants.iter().filter(same).collect();
    let reads = everywhere.read || limits.iter().any(|grant| grant.allows.read);
    if allows.read && !reads {
        return false;
    }
    if everywhere.apply || !allows.apply {
        return true;
    }
    let mut named: HashSet<&str> = HashSet::new();
    for grant in limits.iter().filter(|grant| grant.allows.apply) {
        match &grant.target {
            Target::App { actions: None, .. } => return true,
            Target::App {
                actions: Some(names),
                ..
            } => named.extend(names.iter().map(String::as_str)),
            _ => {}
        }
    }
    actions.is_some_and(|names| names.iter().all(|name| named.contains(name.as_str())))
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

fn within(role: &Role, area: &AreaId, protected: bool, target: &Target) -> Allows {
    let mut allows = inherited(role, area);
    if protected {
        allows = Allows {
            read: allows.read,
            ..Allows::default()
        };
    }
    allows.with(direct(role, target).unwrap_or_default())
}

fn givers(permission: &Permission) -> (Vec<&RoleId>, Option<&AreaId>) {
    match permission {
        Permission::Owner => (Vec::new(), None),
        Permission::Role(role) => (vec![role], None),
        Permission::Agent {
            role,
            grant_role,
            area,
        } => (vec![role, grant_role], area.as_ref()),
    }
}

impl<S: Store> Workspace<S> {
    pub fn roles(&mut self) -> Result<Vec<Role>, Error> {
        Ok(read(self.doc(&Document::Workspace)?))
    }

    pub(crate) fn role(&mut self, role: &RoleId) -> Result<Role, Error> {
        read_role(self.doc(&Document::Workspace)?, role.clone()).ok_or(Error::NotFound)
    }

    pub fn allows(&mut self, role: &RoleId, table: &BlockId) -> Result<Allows, Error> {
        self.scope_allows(role, &Scope::Table(table.clone()))
    }

    pub fn allows_area(&mut self, role: &RoleId, area: &AreaId) -> Result<Allows, Error> {
        self.scope_allows(role, &Scope::Area(area.clone()))
    }

    pub(crate) fn scope_allows(&mut self, role: &RoleId, scope: &Scope) -> Result<Allows, Error> {
        if let Scope::Page(page) = scope
            && let Some(table) = self.table_of_row_page(page)?
        {
            return self.scope_allows(role, &Scope::Table(table));
        }
        let role = self.role(role)?;
        if manages(&role) {
            return Ok(Allows::ALL);
        }
        let (area, protected) = match scope {
            Scope::Workspace => return Ok(direct(&role, &Target::Workspace).unwrap_or_default()),
            Scope::Area(area) => return Ok(inherited(&role, area)),
            Scope::Table(table) => {
                let doc = self.doc(&Document::Workspace)?;
                let entry = model::live(doc, TABLES, table.as_str()).ok_or(Error::NotFound)?;
                let area = AreaId::stored(&model::string(doc, &entry, AREA).unwrap_or_default());
                let protected = matches!(
                    doc.get(&entry, PROTECTED)?,
                    Some((automerge::Value::Scalar(value), _))
                        if value.as_ref() == &automerge::ScalarValue::Boolean(true)
                );
                (area, protected)
            }
            Scope::Page(page) => {
                let area = self.area_of(page)?;
                let doc = self.doc(&Document::Area(area.clone()))?;
                (area, protected_in(doc, PAGES, page.as_str()))
            }
            Scope::Source(source) => {
                let area = self.area_of_source(source)?;
                let doc = self.doc(&Document::Area(area.clone()))?;
                (area, protected_in(doc, SOURCES, source.as_str()))
            }
        };
        Ok(within(&role, &area, protected, &scope.target()))
    }

    pub(crate) fn could_read(
        &mut self,
        permission: &Permission,
        gone: &str,
    ) -> Result<bool, Error> {
        let (given, only) = givers(permission);
        let stood = self.stood(gone)?;
        if let Some(only) = only
            && stood.as_ref().is_none_or(|(area, _)| area != only)
        {
            return Ok(false);
        }
        for role in given {
            let Some(role) = known(self.role(role))? else {
                return Ok(false);
            };
            let allows = match &stood {
                Some((area, target)) => within(&role, area, false, target),
                None => direct(&role, &Target::Workspace).unwrap_or_default(),
            };
            if !manages(&role) && !allows.read {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) fn lies_withheld(
        &mut self,
        permission: &Permission,
        id: &str,
    ) -> Result<bool, Error> {
        Ok(self.stood(id)?.is_some() && !self.could_read(permission, id)?)
    }

    fn stood(&mut self, id: &str) -> Result<Option<(AreaId, Target)>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let tables = model::child(doc, &ROOT, TABLES);
        if let Some(entry) = tables.and_then(|tables| model::child(doc, &tables, id)) {
            let area = AreaId::stored(&model::string(doc, &entry, AREA).unwrap_or_default());
            return Ok(Some((area, Target::Table(BlockId::stored(id)))));
        }
        if let Some(area) = self.area_holding(SOURCES, id)? {
            return Ok(Some((area, Target::Source(SourceId::stored(id)))));
        }
        let page = PageId::stored(id);
        if let Some(area) = self.area_holding(PAGES, id)? {
            return Ok(Some((area, Target::Page(page))));
        }
        let lies = known(self.page(&page))?.is_some();
        if !lies {
            return Ok(None);
        }
        match known(self.table_of_row_page(&page))?.flatten() {
            Some(table) => self.stood(table.as_str()),
            None => Ok(None),
        }
    }

    pub(crate) fn reads_pages(
        &mut self,
        permission: &Permission,
        area: &AreaId,
    ) -> Result<impl Fn(&PageEntry) -> bool + use<S>, Error> {
        let (given, only) = givers(permission);
        let roles = given
            .into_iter()
            .map(|role| self.role(role))
            .collect::<Result<Vec<Role>, Error>>()?;
        let here = only.is_none_or(|only| only == area);
        let area = area.clone();
        Ok(move |page: &PageEntry| {
            here && roles.iter().all(|role| {
                let target = Target::Page(page.id.clone());
                manages(role) || within(role, &area, page.protected, &target).read
            })
        })
    }

    pub fn roles_within(&mut self, agent: &AgentProfileId) -> Result<Vec<RoleId>, Error> {
        let own = self.agent_role(agent)?;
        let own = self.role(&own)?;
        let mut within = Vec::new();
        for role in self.roles()? {
            if role.id == own.id || self.is_within(&role, &own)? {
                within.push(role.id);
            }
        }
        Ok(within)
    }

    fn is_within(&mut self, role: &Role, limit: &Role) -> Result<bool, Error> {
        if manages(limit) || manages(role) {
            return Ok(manages(limit));
        }
        let applies = role.setup.grants.iter().any(|grant| grant.allows.apply);
        let holds = |kind| role.setup.sensitive.contains(kind);
        if applies && !limit.setup.sensitive.iter().all(holds) {
            return Ok(false);
        }
        let everywhere = direct(limit, &Target::Workspace).unwrap_or_default();
        for grant in &role.setup.grants {
            let scope = match &grant.target {
                Target::Workspace => Scope::Workspace,
                Target::Area(area) => Scope::Area(area.clone()),
                Target::Table(table) => Scope::Table(table.clone()),
                Target::Page(page) => Scope::Page(page.clone()),
                Target::Source(source) => Scope::Source(source.clone()),
                Target::App { app, actions } => {
                    if app_within((app, actions.as_deref(), grant.allows), everywhere, limit) {
                        continue;
                    }
                    return Ok(false);
                }
            };
            let allowed = match self.scope_allows(&limit.id, &scope) {
                Err(Error::NotFound) => continue,
                allowed => allowed?,
            };
            if !self.scope_allows(&role.id, &scope)?.within(allowed) {
                return Ok(false);
            }
        }
        Ok(true)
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
        if manages(&role) {
            return Ok(Allows::ALL);
        }
        let inherited = inherited(&role, area);
        let mut allows = Allows {
            read: inherited.read,
            apply: inherited.apply,
            ..Allows::default()
        };
        for grant in &role.setup.grants {
            if let Target::App {
                app: target,
                actions,
            } = &grant.target
                && target == app
            {
                allows.read |= grant.allows.read;
                allows.apply |= grant.allows.apply
                    && action.is_some_and(|name| {
                        actions
                            .as_ref()
                            .is_none_or(|names| names.iter().any(|known| known == name))
                    });
            }
        }
        Ok(allows)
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
                    if self.table_of_row_page(page)?.is_some() {
                        return Err(Error::Refused(crate::row_page::FIXED.into()));
                    }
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
            || self.automations()?.iter().any(|automation| {
                let access = automation.setup.assigns().and_then(crate::Assign::access);
                automation.role == *role || access.is_some_and(|access| access.role == *role)
            })
            || self
                .agent_roles()?
                .iter()
                .any(|(_, assigned)| assigned == role)
        {
            return Err(Error::NotAllowed);
        }
        self.role(role)?;
        let doc = self.doc(&Document::Workspace)?;
        let map = model::top(doc, ROLES)?;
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
        let roles = self.roles()?;
        for role in &roles {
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
        for role in roles {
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
        let held = self.page_protection(area, page)?;
        self.protect_as(&Scope::Table(table.clone()), &held)?;
        Ok(())
    }

    pub(crate) fn page_protection(
        &mut self,
        area: &AreaId,
        page: &PageId,
    ) -> Result<Protection, Error> {
        let doc = self.doc(&Document::Area(area.clone()))?;
        let protected = protected_in(doc, PAGES, page.as_str());
        self.protection(&Target::Page(page.clone()), protected)
    }

    fn protection(&mut self, target: &Target, protected: bool) -> Result<Protection, Error> {
        let roles = read(self.doc(&Document::Workspace)?);
        let allows = |role: Role| Some((direct(&role, target)?, role.id));
        Ok(Protection {
            protected,
            grants: roles.into_iter().filter_map(allows).collect(),
        })
    }

    pub(crate) fn table_protection(&mut self, table: &BlockId) -> Result<Protection, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let protected = protected_in(doc, TABLES, table.as_str());
        self.protection(&Target::Table(table.clone()), protected)
    }

    pub(crate) fn protect_as(
        &mut self,
        scope: &Scope,
        held: &Protection,
    ) -> Result<Written, Error> {
        let mut written = Written::default();
        let doc = self.doc(&Document::Workspace)?;
        for (allows, role) in &held.grants {
            let mut setup = read_role(doc, role.clone()).ok_or(Error::NotFound)?.setup;
            if setup.grants.len() >= MAX_GRANTS {
                return Err(Error::TooMany);
            }
            setup.grants.push(Grant {
                target: scope.target(),
                allows: *allows,
            });
            put(doc, role, &setup)?;
            written = Written::new(Document::Workspace, Changed::Roles);
        }
        if held.protected {
            written.absorb(self.set_protected(scope, true)?);
        }
        Ok(written)
    }

    pub(crate) fn set_protected(
        &mut self,
        scope: &Scope,
        protected: bool,
    ) -> Result<Written, Error> {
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

    pub(crate) fn unread_grants(&mut self) -> Result<Vec<Granted>, Error> {
        Ok(self.grants_unread()?.0)
    }

    pub(crate) fn refuse_unread_grants(&mut self, before: &[Granted]) -> Result<(), Error> {
        let (after, unread) = self.grants_unread()?;
        match unread {
            Some(error) if after.iter().any(|grant| !before.contains(grant)) => Err(error),
            _ => Ok(()),
        }
    }

    fn grants_unread(&mut self) -> Result<(Vec<Granted>, Option<Error>), Error> {
        let mut unread = None;
        for area in self.all_areas()? {
            unread = self.held(&Document::Area(area.id)).err().or(unread);
        }
        let mut found = Vec::new();
        if unread.is_none() {
            return Ok((found, unread));
        }
        for role in read(self.doc(&Document::Workspace)?) {
            for grant in role.setup.grants {
                let held = match &grant.target {
                    Target::Page(page) => self.area_with(page).is_ok(),
                    Target::Source(source) => self.area_holding(SOURCES, source.as_str()).is_ok(),
                    _ => true,
                };
                if !held {
                    found.push((role.id.clone(), grant));
                }
            }
        }
        Ok((found, unread))
    }

    pub(crate) fn grants_left(
        &mut self,
        gone: &[Target],
        written: &mut Written,
    ) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        let mut touched = false;
        for mut role in read(doc) {
            let before = role.setup.grants.len();
            role.setup
                .grants
                .retain(|grant| !gone.contains(&grant.target));
            if before == role.setup.grants.len() {
                continue;
            }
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
