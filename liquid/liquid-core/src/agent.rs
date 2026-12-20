use std::collections::HashSet;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT};

use crate::formula::Formula;
use crate::model::{self, NAME};
use crate::role::{Allows, Scope};
use crate::store::Store;
use crate::workspace::Written;
use crate::{
    Actor, AgentProfileId, AreaId, BlockId, Capability, Changed, ChartSetup, ChartSource,
    ChartValue, Document, Error, FieldId, FieldKind, Mutation, PageId, Permission, RoleId,
    Sensitive, SourceId, Template, Workspace, calculation, chart,
};

const AGENTS: &str = "agents";
const ROLE: &str = "role";

pub const LIQUID_AI: &str = "liquid-ai";

pub const OTHER_AGENTS: &str = "other-agents";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gate {
    Apply,
    Propose,
}

pub(crate) fn scope_of(mutation: &Mutation) -> Option<Scope> {
    Some(match mutation {
        Mutation::CreateArea { .. }
        | Mutation::RenameWorkspace { .. }
        | Mutation::SetWorkspaceIcon { .. }
        | Mutation::CreateAutomation { .. }
        | Mutation::SetAutomation { .. }
        | Mutation::SetAutomationOn { .. }
        | Mutation::RemoveAutomation { .. }
        | Mutation::SetAutomationRole { .. }
        | Mutation::CreateRole { .. }
        | Mutation::SetRole { .. }
        | Mutation::RemoveRole { .. }
        | Mutation::SetAgentRole { .. } => Scope::Workspace,
        Mutation::RenameArea { area, .. }
        | Mutation::CreatePage { area, .. }
        | Mutation::CreatePageFrom { area, .. }
        | Mutation::ImportMarkdown { area, .. }
        | Mutation::CreateTable { area, .. }
        | Mutation::AddRepositories { area, .. } => Scope::Area(area.clone()),
        Mutation::RenameSource { source, .. }
        | Mutation::RemoveSource { source }
        | Mutation::MoveSource { source, .. }
        | Mutation::ProtectSource { source, .. }
        | Mutation::UnprotectSource { source }
        | Mutation::ChangeRepository { source, .. }
        | Mutation::FollowRepositoryRename { source, .. }
        | Mutation::AddSourceTab { source, .. }
        | Mutation::UpdateSourceTab { source, .. }
        | Mutation::MoveSourceTab { source, .. }
        | Mutation::RemoveSourceTab { source, .. } => Scope::Source(source.clone()),
        Mutation::DeleteTable { block: table }
        | Mutation::RenameDatabase { block: table, .. }
        | Mutation::SetTableIcon { block: table, .. }
        | Mutation::AddField { block: table, .. }
        | Mutation::RenameField { block: table, .. }
        | Mutation::SetFieldFormula { block: table, .. }
        | Mutation::RemoveField { block: table, .. }
        | Mutation::SetFieldLink { block: table, .. }
        | Mutation::AddOption { block: table, .. }
        | Mutation::SetOption { block: table, .. }
        | Mutation::RemoveOption { block: table, .. }
        | Mutation::SetFieldKind { block: table, .. }
        | Mutation::SetFieldFormat { block: table, .. }
        | Mutation::AddRow { block: table, .. }
        | Mutation::RemoveRow { block: table, .. }
        | Mutation::MoveRow { block: table, .. }
        | Mutation::SetCell { block: table, .. }
        | Mutation::SetCells { block: table, .. }
        | Mutation::SetFirstCell { block: table, .. }
        | Mutation::ProtectTable { table, .. }
        | Mutation::UnprotectTable { table } => Scope::Table(table.clone()),
        Mutation::RenamePage { page, .. }
        | Mutation::SetPageIcon { page, .. }
        | Mutation::DuplicatePage { page, .. }
        | Mutation::DeletePage { page }
        | Mutation::MovePage { page, .. }
        | Mutation::AddSection { page, .. }
        | Mutation::EditSection { page, .. }
        | Mutation::BreakSection { page, .. }
        | Mutation::JoinSection { page, .. }
        | Mutation::EditText { page, .. }
        | Mutation::RemoveView { page, .. }
        | Mutation::RemoveViews { page, .. }
        | Mutation::SetTile { page, .. }
        | Mutation::MoveViews { page, .. }
        | Mutation::AddTab { page, .. }
        | Mutation::RenameTab { page, .. }
        | Mutation::SetTabLayout { page, .. }
        | Mutation::SetTabGroup { page, .. }
        | Mutation::SetTabGroupUnit { page, .. }
        | Mutation::SetTabWeek { page, .. }
        | Mutation::SetTabCards { page, .. }
        | Mutation::SetTabDate { page, .. }
        | Mutation::SetTabSort { page, .. }
        | Mutation::SetTabFilter { page, .. }
        | Mutation::SetTabTotal { page, .. }
        | Mutation::SetTabFolded { page, .. }
        | Mutation::MoveTab { page, .. }
        | Mutation::RemoveTab { page, .. }
        | Mutation::TurnIntoCode { page, .. }
        | Mutation::TurnIntoText { page, .. }
        | Mutation::TurnIntoMath { page, .. }
        | Mutation::InsertTemplate { page, .. }
        | Mutation::CopyBlock { page, .. }
        | Mutation::PasteMarkdown { page, .. }
        | Mutation::SetCodeLanguage { page, .. }
        | Mutation::AddMediaBlock { page, .. }
        | Mutation::AddWhiteboardBlock { page, .. }
        | Mutation::AddCalculationBlock { page, .. }
        | Mutation::AddChartBlock { page, .. }
        | Mutation::SetChart { page, .. }
        | Mutation::AddLine { page, .. }
        | Mutation::SetLine { page, .. }
        | Mutation::RemoveLine { page, .. }
        | Mutation::SetDrawingStyle { page, .. }
        | Mutation::EditDrawing { page, .. }
        | Mutation::AddAppView { page, .. }
        | Mutation::AddDatabaseBlock { page, .. }
        | Mutation::DuplicateTable { page, .. }
        | Mutation::AddTableView { page, .. }
        | Mutation::RenameView { page, .. }
        | Mutation::SetViewTable { page, .. }
        | Mutation::ProtectPage { page, .. }
        | Mutation::UnprotectPage { page } => Scope::Page(page.clone()),
        Mutation::AddSource { .. }
        | Mutation::CreateApp { .. }
        | Mutation::SetAppDraftFile { .. }
        | Mutation::RemoveAppDraftFile { .. }
        | Mutation::SetAppDraftCheck { .. }
        | Mutation::SetAppDraftSummary { .. }
        | Mutation::DiscardAppDraft { .. }
        | Mutation::ApplyAppDraft { .. }
        | Mutation::RestoreAppVersion { .. }
        | Mutation::BindAppConnection { .. }
        | Mutation::UnbindAppConnection { .. }
        | Mutation::SetAppDraftConnection { .. }
        | Mutation::RemoveAppDraftConnection { .. }
        | Mutation::RequestAgentGrant { .. }
        | Mutation::AllowAgentGrant { .. }
        | Mutation::DenyAgentGrant { .. }
        | Mutation::RevokeAgentGrant { .. }
        | Mutation::CreateCapabilities { .. }
        | Mutation::NewInstruction { .. }
        | Mutation::NewSkill { .. }
        | Mutation::AddSkillFile { .. }
        | Mutation::NewMcpServer { .. }
        | Mutation::RenameCapability { .. }
        | Mutation::DeleteCapability { .. }
        | Mutation::SetCodeText { .. }
        | Mutation::SetSkillDescription { .. }
        | Mutation::TakeOver { .. } => return None,
    })
}

pub(crate) fn copied_scope(mutation: &Mutation) -> Option<Scope> {
    match mutation {
        Mutation::DuplicateTable { table, .. }
        | Mutation::AddTableView { table, .. }
        | Mutation::SetViewTable { table, .. } => Some(Scope::Table(table.clone())),
        Mutation::CopyBlock { source, .. }
        | Mutation::InsertTemplate {
            template: source, ..
        }
        | Mutation::CreatePageFrom {
            template: source, ..
        } => Some(Scope::Page(source.clone())),
        _ => None,
    }
}

pub fn sensitive_kind(mutation: &Mutation) -> Option<Sensitive> {
    Some(match mutation {
        Mutation::DeletePage { .. }
        | Mutation::RemoveView { .. }
        | Mutation::RemoveViews { .. }
        | Mutation::DeleteTable { .. }
        | Mutation::RemoveField { .. }
        | Mutation::RemoveOption { .. }
        | Mutation::RemoveRow { .. }
        | Mutation::RemoveSource { .. }
        | Mutation::RemoveSourceTab { .. } => Sensitive::Deletion,
        Mutation::RemoveRole { .. }
        | Mutation::SetAgentRole { .. }
        | Mutation::SetAutomationRole { .. }
        | Mutation::ProtectTable { .. }
        | Mutation::UnprotectTable { .. }
        | Mutation::ProtectPage { .. }
        | Mutation::UnprotectPage { .. }
        | Mutation::ProtectSource { .. }
        | Mutation::UnprotectSource { .. } => Sensitive::Permission,
        Mutation::CreateRole { .. } | Mutation::SetRole { .. } => Sensitive::Grant,
        Mutation::CreateAutomation { .. }
        | Mutation::SetAutomation { .. }
        | Mutation::SetAutomationOn { .. }
        | Mutation::RemoveAutomation { .. } => Sensitive::Automation,
        _ => return None,
    })
}

fn app_denied() -> Error {
    Error::App("the caller's Role does not allow changing that App".into())
}

fn unreadable() -> Error {
    Error::Denied {
        capability: Capability::Read,
        table: String::new(),
    }
}

enum Context {
    Row(BlockId),
    Line(PageId, BlockId),
}

enum Root {
    Table(BlockId),
    Field(BlockId, FieldId),
    Formula(Context, String),
    Chart(ChartSetup),
    Calculation(PageId, BlockId),
}

#[derive(Default)]
struct Walk {
    pending: Vec<Root>,
    seen: HashSet<String>,
    found: Vec<Scope>,
}

impl<S: Store> Workspace<S> {
    pub(crate) fn hidden_fields(
        &mut self,
        permission: &Permission,
        table: &BlockId,
        database: &crate::database::Database,
        readable: &[BlockId],
    ) -> Result<Vec<crate::FieldId>, Error> {
        if matches!(permission, Permission::Owner) {
            return Ok(Vec::new());
        }
        let mut hidden = Vec::new();
        for field in database
            .fields
            .iter()
            .filter(|field| matches!(field.kind, FieldKind::Formula | FieldKind::Link))
        {
            for scope in self.reads(Root::Field(table.clone(), field.id.clone()))? {
                if matches!(&scope, Scope::Table(known) if readable.contains(known)) {
                    continue;
                }
                if !self.permission_allows(permission, &scope)?.read {
                    hidden.push(field.id.clone());
                    break;
                }
            }
        }
        Ok(hidden)
    }

    pub(crate) fn derived_reads(&mut self, mutation: &Mutation) -> Result<Vec<Scope>, Error> {
        let root = match mutation {
            Mutation::SetFieldFormula { block, formula, .. } => {
                Root::Formula(Context::Row(block.clone()), formula.clone())
            }
            Mutation::AddLine {
                page, block, line, ..
            } => Root::Formula(
                Context::Line(page.clone(), block.clone()),
                line.formula.clone(),
            ),
            Mutation::SetLine {
                page, block, setup, ..
            } => Root::Formula(
                Context::Line(page.clone(), block.clone()),
                setup.formula.clone(),
            ),
            Mutation::SetChart { setup, .. } => Root::Chart(setup.clone()),
            Mutation::BindAppConnection { table, .. }
            | Mutation::SetAppDraftConnection { table, .. }
            | Mutation::SetFieldLink {
                table: Some(table), ..
            } => Root::Table(table.clone()),
            _ => return Ok(Vec::new()),
        };
        self.reads(root)
    }

    fn reads(&mut self, root: Root) -> Result<Vec<Scope>, Error> {
        let mut walk = Walk {
            pending: vec![root],
            ..Walk::default()
        };
        while let Some(root) = walk.pending.pop() {
            match root {
                Root::Table(table) => self.table_scope(table, &mut walk)?,
                Root::Field(table, field) => self.field_reads(table, field, &mut walk)?,
                Root::Formula(context, text) => self.formula_reads(&context, &text, &mut walk)?,
                Root::Chart(setup) => self.chart_reads(setup, &mut walk)?,
                Root::Calculation(page, block) => self.calculation_reads(page, block, &mut walk)?,
            }
        }
        Ok(walk.found)
    }

    fn table_scope(&mut self, table: BlockId, walk: &mut Walk) -> Result<(), Error> {
        if self.table_name(&table)?.is_some() {
            walk.found.push(Scope::Table(table));
        }
        Ok(())
    }

    fn source_scope(&mut self, source: SourceId, walk: &mut Walk) {
        if self.area_of_source(&source).is_ok() {
            walk.found.push(Scope::Source(source));
        }
    }

    fn field_reads(
        &mut self,
        table: BlockId,
        field: FieldId,
        walk: &mut Walk,
    ) -> Result<(), Error> {
        if !walk.seen.insert(format!("field {table} {field}")) {
            return Ok(());
        }
        let Some(database) = self.database(&table)? else {
            return Ok(());
        };
        walk.found.push(Scope::Table(table.clone()));
        let Some(known) = database.fields.iter().find(|known| known.id == field) else {
            return Ok(());
        };
        match known.kind {
            FieldKind::Formula => walk
                .pending
                .push(Root::Formula(Context::Row(table), known.formula.clone())),
            FieldKind::Link => {
                if let Some(target) = known.link.clone() {
                    self.table_scope(target, walk)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn formula_reads(
        &mut self,
        context: &Context,
        text: &str,
        walk: &mut Walk,
    ) -> Result<(), Error> {
        let Ok(formula) = Formula::parse(text) else {
            return Ok(());
        };
        let refs: Vec<Vec<String>> = formula
            .references()
            .map(|reference| reference.ids().to_vec())
            .collect();
        let targets: HashSet<usize> = formula.links().iter().map(|(_, target)| *target).collect();
        for (holder_at, target_at) in formula.links() {
            let holder = match refs[*holder_at].as_slice() {
                [table, link] => BlockId::parse(table).map(|table| (table, link.clone())),
                [link] => match context {
                    Context::Row(table) => Some((table.clone(), link.clone())),
                    Context::Line(..) => None,
                },
                _ => None,
            };
            let Some((table, link)) = holder else {
                continue;
            };
            let Some(database) = self.database(&table)? else {
                continue;
            };
            let target = database
                .fields
                .iter()
                .find(|known| known.id.as_str() == link)
                .filter(|known| known.kind == FieldKind::Link)
                .and_then(|known| known.link.clone());
            if let (Some(target), [field]) = (target, refs[*target_at].as_slice()) {
                walk.pending
                    .push(Root::Field(target, FieldId::stored(field)));
            }
        }
        for (at, ids) in refs.iter().enumerate() {
            if targets.contains(&at) {
                continue;
            }
            match ids.as_slice() {
                [field] => {
                    if let Context::Row(table) = context {
                        walk.pending
                            .push(Root::Field(table.clone(), FieldId::stored(field)));
                    }
                }
                [first, second] => self.pair_reads(first, second, walk)?,
                [page, block, _] => {
                    if let (Some(page), Some(block)) = (PageId::parse(page), BlockId::parse(block))
                    {
                        walk.pending.push(Root::Calculation(page, block));
                    }
                }
                _ => {}
            }
        }
        if let Context::Line(page, block) = context
            && formula.above()
        {
            walk.pending
                .push(Root::Calculation(page.clone(), block.clone()));
        }
        Ok(())
    }

    fn pair_reads(&mut self, first: &str, second: &str, walk: &mut Walk) -> Result<(), Error> {
        let page = PageId::parse(first).filter(|page| self.page(page).is_ok());
        if let Some(page) = page {
            let (doc, _) = self.page(&page)?;
            if let Some(block) = BlockId::parse(second)
                && let Some(setup) = chart::stored(doc, &block)
            {
                walk.found.push(Scope::Page(page));
                walk.pending.push(Root::Chart(setup));
            }
        } else if let Some(source) =
            SourceId::parse(first).filter(|source| self.area_of_source(source).is_ok())
        {
            walk.found.push(Scope::Source(source));
        } else if let Some(table) = BlockId::parse(first) {
            walk.pending
                .push(Root::Field(table, FieldId::stored(second)));
        }
        Ok(())
    }

    fn chart_reads(&mut self, setup: ChartSetup, walk: &mut Walk) -> Result<(), Error> {
        match &setup.source {
            None => {}
            Some(ChartSource::Table(table)) => {
                self.table_scope(table.clone(), walk)?;
                let value = match &setup.value {
                    ChartValue::Count => None,
                    ChartValue::Sum(field) | ChartValue::Average(field) => Some(field),
                };
                for field in setup.group.iter().chain(value) {
                    walk.pending.push(Root::Field(table.clone(), field.clone()));
                }
            }
            Some(ChartSource::Source(source)) => self.source_scope(source.clone(), walk),
            Some(ChartSource::Calculation { page, block }) => walk
                .pending
                .push(Root::Calculation(page.clone(), block.clone())),
        }
        Ok(())
    }

    fn calculation_reads(
        &mut self,
        page: PageId,
        block: BlockId,
        walk: &mut Walk,
    ) -> Result<(), Error> {
        if !walk.seen.insert(format!("calculation {page} {block}")) || self.page(&page).is_err() {
            return Ok(());
        }
        walk.found.push(Scope::Page(page.clone()));
        let (doc, _) = self.page(&page)?;
        for formula in calculation::formulas(doc, &block) {
            walk.pending.push(Root::Formula(
                Context::Line(page.clone(), block.clone()),
                formula,
            ));
        }
        Ok(())
    }
}

fn top(doc: &mut AutoCommit) -> Result<ObjId, Error> {
    match model::child(doc, &ROOT, AGENTS) {
        Some(map) => Ok(map),
        None => Ok(doc.put_object(ROOT, AGENTS, ObjType::Map)?),
    }
}

impl<S: Store> Workspace<S> {
    pub fn agent_roles(&mut self) -> Result<Vec<(AgentProfileId, RoleId)>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let mut listed: Vec<(AgentProfileId, RoleId)> = model::child(doc, &ROOT, AGENTS)
            .map_or_else(Vec::new, |map| {
                model::sorted_in(doc, &map)
                    .into_iter()
                    .filter_map(|entry| {
                        let role = RoleId::stored(entry.get(ROLE)?);
                        Some((AgentProfileId::new(entry.id), role))
                    })
                    .collect()
            });
        for profile in [LIQUID_AI, OTHER_AGENTS].map(AgentProfileId::new) {
            if !listed.iter().any(|(known, _)| *known == profile) {
                let role = self.agent_role(&profile)?;
                listed.push((profile, role));
            }
        }
        Ok(listed)
    }

    pub(crate) fn agent_role(&mut self, profile: &AgentProfileId) -> Result<RoleId, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let role = model::child(doc, &ROOT, AGENTS)
            .and_then(|map| model::live_in(doc, &map, profile.as_str()))
            .and_then(|entry| model::string(doc, &entry, ROLE));
        Ok(role.map_or_else(|| Template::CanEdit.id(), |role| RoleId::stored(&role)))
    }

    pub(crate) fn write_set_agent_role(
        &mut self,
        profile: &AgentProfileId,
        role: &RoleId,
    ) -> Result<Written, Error> {
        self.role(role)?;
        let doc = self.doc(&Document::Workspace)?;
        let map = top(doc)?;
        let entry = match model::live_in(doc, &map, profile.as_str()) {
            Some(entry) => entry,
            None => model::insert_in(doc, &map, profile.as_str(), &[])?,
        };
        doc.put(&entry, ROLE, role.as_str())?;
        Ok(Written::new(Document::Workspace, Changed::Roles))
    }

    pub(crate) fn authority(&mut self, actor: &Actor) -> Result<Permission, Error> {
        match actor {
            Actor::Agent {
                profile,
                for_person,
                thread,
            } if *for_person == *self.owner() => {
                let grant = self.live_agent_grant(thread)?.ok_or(Error::NoGrant)?;
                if grant.profile != *profile {
                    return Err(Error::NotAllowed);
                }
                Ok(Permission::Agent {
                    role: self.agent_role(profile)?,
                    grant_role: grant.role.ok_or(Error::NoGrant)?,
                    area: grant.area,
                })
            }
            _ => self.permit(actor),
        }
    }

    pub(crate) fn permission_allows(
        &mut self,
        permission: &Permission,
        scope: &Scope,
    ) -> Result<Allows, Error> {
        match permission {
            Permission::Owner => Ok(Allows::ALL),
            Permission::Role(role) => self.scope_allows(role, scope),
            Permission::Agent {
                role,
                grant_role,
                area,
            } => {
                if let Some(area) = area
                    && self.scope_area(scope)?.as_ref() != Some(area)
                {
                    return Ok(Allows::default());
                }
                Ok(self
                    .scope_allows(role, scope)?
                    .both(self.scope_allows(grant_role, scope)?))
            }
        }
    }

    fn scope_area(&mut self, scope: &Scope) -> Result<Option<AreaId>, Error> {
        Ok(match scope {
            Scope::Workspace => None,
            Scope::Area(area) => Some(area.clone()),
            Scope::Page(page) => Some(self.area_of(page)?),
            Scope::Table(table) => {
                let doc = self.doc(&Document::Workspace)?;
                let entry =
                    model::live(doc, model::TABLES, table.as_str()).ok_or(Error::NotFound)?;
                Some(AreaId::stored(
                    &model::string(doc, &entry, model::AREA).unwrap_or_default(),
                ))
            }
            Scope::Source(source) => Some(self.area_of_source(source)?),
        })
    }

    pub(crate) fn sensitive_in(
        &mut self,
        permission: &Permission,
        kind: Sensitive,
    ) -> Result<bool, Error> {
        let roles: Vec<&RoleId> = match permission {
            Permission::Owner => return Ok(false),
            Permission::Role(role) => vec![role],
            Permission::Agent {
                role, grant_role, ..
            } => vec![role, grant_role],
        };
        for role in roles {
            if self.role(role)?.setup.sensitive.contains(&kind) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn gate(
        &mut self,
        permission: &Permission,
        mutation: &Mutation,
    ) -> Result<Gate, Error> {
        let Some(scope) = self.scope_of(mutation)? else {
            let gate = self.app_gate(permission, mutation)?;
            self.check_derived_reads(permission, mutation)?;
            return Ok(gate);
        };
        let allows = self.permission_allows(permission, &scope)?;
        if !allows.apply && !allows.propose {
            return Err(Error::Denied {
                capability: Capability::Apply,
                table: self.denied_name(permission, &scope)?,
            });
        }
        if let Some(copied) = copied_scope(mutation)
            && !self.permission_allows(permission, &copied)?.read
        {
            return Err(unreadable());
        }
        self.check_derived_reads(permission, mutation)?;
        let sensitive = match sensitive_kind(mutation) {
            Some(kind) => self.sensitive_in(permission, kind)?,
            None => false,
        };
        Ok(if allows.apply && !sensitive {
            Gate::Apply
        } else {
            Gate::Propose
        })
    }

    pub(crate) fn scope_of(&mut self, mutation: &Mutation) -> Result<Option<Scope>, Error> {
        if let Mutation::SetCodeText { .. } = mutation {
            return Ok(self.capabilities_area()?.map(Scope::Area));
        }
        Ok(scope_of(mutation))
    }

    fn check_derived_reads(
        &mut self,
        permission: &Permission,
        mutation: &Mutation,
    ) -> Result<(), Error> {
        for scope in self.derived_reads(mutation)? {
            if !self.permission_allows(permission, &scope)?.read {
                return Err(unreadable());
            }
        }
        Ok(())
    }

    fn denied_name(&mut self, permission: &Permission, scope: &Scope) -> Result<String, Error> {
        Ok(if self.permission_allows(permission, scope)?.read {
            self.scope_name(scope)?
        } else {
            String::new()
        })
    }

    fn app_gate(&mut self, permission: &Permission, mutation: &Mutation) -> Result<Gate, Error> {
        let allowed = match mutation {
            Mutation::SetAppDraftFile { block, .. }
            | Mutation::RemoveAppDraftFile { block, .. }
            | Mutation::SetAppDraftConnection { block, .. }
            | Mutation::RemoveAppDraftConnection { block, .. }
            | Mutation::SetAppDraftCheck { block, .. }
            | Mutation::SetAppDraftSummary { block, .. } => {
                return self.draft_gate(permission, block);
            }
            Mutation::CreateApp { page, .. } => {
                let area = self.area_of(page)?;
                self.permission_allows(permission, &Scope::Area(area))?
                    .apply
            }
            Mutation::DiscardAppDraft { block, .. } => {
                let area = self.app_area(block)?;
                self.app_allows(permission, &area, block, None)?.apply
            }
            _ => return Err(Error::NotAllowed),
        };
        if allowed {
            Ok(Gate::Apply)
        } else {
            Err(app_denied())
        }
    }

    fn draft_gate(&mut self, permission: &Permission, block: &BlockId) -> Result<Gate, Error> {
        let mut scopes = vec![Scope::Area(self.app_area(block)?)];
        scopes.extend(
            self.app_views(block)?
                .into_iter()
                .map(|(_, page)| Scope::Page(page)),
        );
        let mut gate = None;
        for scope in &scopes {
            let allows = self.permission_allows(permission, scope)?;
            if allows.apply {
                return Ok(Gate::Apply);
            }
            if allows.propose {
                gate = Some(Gate::Propose);
            }
        }
        gate.ok_or_else(app_denied)
    }

    pub(crate) fn scope_name(&mut self, scope: &Scope) -> Result<String, Error> {
        Ok(match scope {
            Scope::Workspace => {
                let doc = self.doc(&Document::Workspace)?;
                model::string(doc, &ROOT, NAME).unwrap_or_default()
            }
            Scope::Area(area) => self
                .all_areas()?
                .into_iter()
                .find(|known| known.id == *area)
                .map_or_else(String::new, |known| known.name),
            Scope::Page(page) => self
                .any_page(page)
                .map_or_else(String::new, |(_, title)| title),
            Scope::Table(table) => self.table_name(table)?.unwrap_or_default(),
            Scope::Source(source) => self.any_source_name(source).unwrap_or_default(),
        })
    }
}
