use std::collections::HashSet;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT};

use crate::formula::Formula;
use crate::model::{self, NAME};
use crate::role::{Allows, Scope};
use crate::store::Store;
use crate::workspace::Written;
use crate::{
    Actor, AgentProfileId, AreaId, BlockId, Capability, Changed, ChartSource, Document, Error,
    Mutation, PageId, Permission, RoleId, Sensitive, Template, Workspace, calculation, chart,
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
        | Mutation::CreateTable { area, .. } => Scope::Area(area.clone()),
        Mutation::RenameSource { source, .. }
        | Mutation::RemoveSource { source }
        | Mutation::MoveSource { source, .. }
        | Mutation::ProtectSource { source, .. }
        | Mutation::UnprotectSource { source } => Scope::Source(source.clone()),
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
        | Mutation::RevokeAgentGrant { .. } => return None,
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
        | Mutation::RemoveSource { .. } => Sensitive::Deletion,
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

impl<S: Store> Workspace<S> {
    pub(crate) fn hidden_fields(
        &mut self,
        permission: &Permission,
        database: &crate::database::Database,
    ) -> Result<Vec<crate::FieldId>, Error> {
        if matches!(permission, Permission::Owner) {
            return Ok(Vec::new());
        }
        let mut hidden = Vec::new();
        for field in database
            .fields
            .iter()
            .filter(|field| field.kind == crate::FieldKind::Formula)
        {
            let mut pending = vec![field.formula.clone()];
            let mut reads = Vec::new();
            self.formula_reads(&mut pending, &mut reads)?;
            for scope in reads {
                if !self.permission_allows(permission, &scope)?.read {
                    hidden.push(field.id.clone());
                    break;
                }
            }
        }
        Ok(hidden)
    }

    pub(crate) fn derived_reads(&mut self, mutation: &Mutation) -> Result<Vec<Scope>, Error> {
        let mut found = Vec::new();
        let mut pending = Vec::new();
        match mutation {
            Mutation::SetFieldFormula { formula, .. } => pending.push(formula.clone()),
            Mutation::AddLine { line, .. } => pending.push(line.formula.clone()),
            Mutation::SetLine { setup, .. } => pending.push(setup.formula.clone()),
            Mutation::SetChart { setup, .. } => {
                if let Some(source) = setup.source.clone() {
                    self.chart_reads(source, &mut HashSet::new(), &mut pending, &mut found)?;
                }
            }
            Mutation::BindAppConnection { table, .. }
            | Mutation::SetAppDraftConnection { table, .. }
            | Mutation::SetFieldLink {
                table: Some(table), ..
            } => found.push(Scope::Table(table.clone())),
            _ => {}
        }
        self.formula_reads(&mut pending, &mut found)?;
        Ok(found)
    }

    fn formula_reads(
        &mut self,
        pending: &mut Vec<String>,
        found: &mut Vec<Scope>,
    ) -> Result<(), Error> {
        let mut seen = HashSet::new();
        while let Some(text) = pending.pop() {
            let Ok(parsed) = Formula::parse(&text) else {
                continue;
            };
            let refs: Vec<Vec<String>> = parsed
                .references()
                .map(|reference| reference.ids().to_vec())
                .collect();
            for (link, _) in parsed.links() {
                let [table, link] = refs[*link].as_slice() else {
                    continue;
                };
                let Some(table) = BlockId::parse(table) else {
                    continue;
                };
                let Some(database) = self.database(&table)? else {
                    continue;
                };
                if let Some(target) = database
                    .fields
                    .iter()
                    .find(|field| field.id.as_str() == link)
                    .and_then(|field| field.link.clone())
                {
                    found.push(Scope::Table(target));
                }
            }
            for ids in &refs {
                match ids.as_slice() {
                    [first, second] => {
                        let chart = PageId::parse(first).zip(BlockId::parse(second));
                        match chart {
                            Some((page, block)) if self.page(&page).is_ok() => {
                                let (doc, _) = self.page(&page)?;
                                let source =
                                    chart::stored(doc, &block).and_then(|setup| setup.source);
                                found.push(Scope::Page(page));
                                if let Some(source) = source {
                                    self.chart_reads(source, &mut seen, pending, found)?;
                                }
                            }
                            _ => {
                                let Some(table) = BlockId::parse(first) else {
                                    continue;
                                };
                                if self.table_name(&table)?.is_some() {
                                    found.push(Scope::Table(table));
                                }
                            }
                        }
                    }
                    [page, block, _] => {
                        if let (Some(page), Some(block)) =
                            (PageId::parse(page), BlockId::parse(block))
                        {
                            self.calculation_reads(&page, &block, &mut seen, pending, found)?;
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn chart_reads(
        &mut self,
        source: ChartSource,
        seen: &mut HashSet<String>,
        pending: &mut Vec<String>,
        found: &mut Vec<Scope>,
    ) -> Result<(), Error> {
        match source {
            ChartSource::Table(table) => found.push(Scope::Table(table)),
            ChartSource::Calculation { page, block } => {
                self.calculation_reads(&page, &block, seen, pending, found)?;
            }
            ChartSource::Source(source) => found.push(Scope::Source(source)),
        }
        Ok(())
    }

    fn calculation_reads(
        &mut self,
        page: &PageId,
        block: &BlockId,
        seen: &mut HashSet<String>,
        pending: &mut Vec<String>,
        found: &mut Vec<Scope>,
    ) -> Result<(), Error> {
        found.push(Scope::Page(page.clone()));
        if !seen.insert(format!("{page}/{block}")) {
            return Ok(());
        }
        let (doc, _) = self.page(page)?;
        pending.extend(calculation::formulas(doc, block));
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
                let grant = self
                    .live_agent_grant(thread)?
                    .filter(|grant| grant.profile == *profile)
                    .ok_or(Error::NoGrant)?;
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
        let Some(scope) = scope_of(mutation) else {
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
                .areas()?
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
