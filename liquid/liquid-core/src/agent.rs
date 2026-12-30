use std::collections::HashSet;

use automerge::ROOT;
use automerge::transaction::Transactable;

use crate::assign::known;
use crate::formula::Formula;
use crate::model::{self, NAME};
use crate::role::{Allows, Scope};
use crate::store::Store;
use crate::template_automation::Copying;
use crate::template_brought::Becomes;
use crate::workspace::Written;
use crate::{
    Actor, AgentProfileId, AreaId, AutomationSetup, BlockId, Capability, Changed, ChartEdge,
    ChartSetup, ChartSource, Document, Error, FieldId, FieldKind, Mutation, PageId, Permission,
    RoleId, Sensitive, SourceId, Step, TableChange, Template, Workspace, agent_grant, calculation,
    chart,
};

pub(crate) const AGENTS: &str = "agents";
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
        | Mutation::SetTemplateRemoved { .. }
        | Mutation::SetAgentRole { .. } => Scope::Workspace,
        Mutation::RenameArea { area, .. }
        | Mutation::CreatePage { area, .. }
        | Mutation::CreatePageFrom { area, .. }
        | Mutation::ImportMarkdown { area, .. }
        | Mutation::CreateTable { area, .. }
        | Mutation::EditTemplate { area, .. }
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
        | Mutation::SetPageTemplate { block: table, .. }
        | Mutation::AddField { block: table, .. }
        | Mutation::AddFields { block: table, .. }
        | Mutation::AddIdField { block: table, .. }
        | Mutation::SetPrefix { block: table, .. }
        | Mutation::RenameField { block: table, .. }
        | Mutation::SetFieldFormula { block: table, .. }
        | Mutation::RemoveField { block: table, .. }
        | Mutation::SetFieldLink { block: table, .. }
        | Mutation::AddOption { block: table, .. }
        | Mutation::SetOption { block: table, .. }
        | Mutation::RemoveOption { block: table, .. }
        | Mutation::SetFieldKind { block: table, .. }
        | Mutation::SetFieldAddress { block: table, .. }
        | Mutation::SetFieldFormat { block: table, .. }
        | Mutation::AddRow { block: table, .. }
        | Mutation::AddRows { block: table, .. }
        | Mutation::RemoveRow { block: table, .. }
        | Mutation::MoveRows { from: table, .. }
        | Mutation::RemoveRows { block: table, .. }
        | Mutation::SetRows { block: table, .. }
        | Mutation::MoveRow { block: table, .. }
        | Mutation::SetCell { block: table, .. }
        | Mutation::SetCells { block: table, .. }
        | Mutation::ChangeValues { block: table, .. }
        | Mutation::SetFieldSeveral { block: table, .. }
        | Mutation::SetFirstCell { block: table, .. }
        | Mutation::SetOutsideRow { block: table, .. }
        | Mutation::ProtectTable { table, .. }
        | Mutation::UnprotectTable { table } => Scope::Table(table.clone()),
        Mutation::ImportTables {
            place: Some(crate::ImportPlace::Area { area, .. }),
            ..
        } => Scope::Area(area.clone()),
        Mutation::ChangeTables { tables }
        | Mutation::ImportTables {
            place: None,
            tables,
            ..
        } => Scope::Table(tables.first()?.table.clone()),
        Mutation::CreateApp { .. }
        | Mutation::SetAppDraftFile { .. }
        | Mutation::SetAppDraftAsset { .. }
        | Mutation::RemoveAppDraftFile { .. }
        | Mutation::SetAppDraftConnection { .. }
        | Mutation::RemoveAppDraftConnection { .. }
        | Mutation::SetAppDraftCheck { .. }
        | Mutation::SetAppDraftSummary { .. }
        | Mutation::DiscardAppDraft { .. }
        | Mutation::ApplyAppDraft { .. }
        | Mutation::RestoreAppVersion { .. }
        | Mutation::BindAppConnection { .. }
        | Mutation::UnbindAppConnection { .. } => return None,
        _ => return mutation.page().cloned().map(Scope::Page),
    })
}

pub(crate) fn copied_scope(mutation: &Mutation) -> Option<Scope> {
    match mutation {
        Mutation::DuplicateTable { table, .. }
        | Mutation::AddTableView { table, .. }
        | Mutation::SetViewTable { table, .. } => Some(Scope::Table(table.clone())),
        Mutation::CopyBlock { source, .. } => Some(Scope::Page(source.clone())),
        _ => None,
    }
}

pub fn sensitive_kind(mutation: &Mutation) -> Option<Sensitive> {
    Some(match mutation {
        Mutation::ChangeTables { tables } if tables.iter().any(|it| !it.removed.is_empty()) => {
            Sensitive::Deletion
        }
        Mutation::DeletePage { .. }
        | Mutation::RemoveView { .. }
        | Mutation::RemoveViews { .. }
        | Mutation::DeleteTable { .. }
        | Mutation::RemoveField { .. }
        | Mutation::RemoveOption { .. }
        | Mutation::RemoveRow { .. }
        | Mutation::MoveRows { .. }
        | Mutation::RemoveRows { .. }
        | Mutation::RemoveSource { .. }
        | Mutation::SetTemplateRemoved { .. }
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

pub(crate) fn unreadable() -> Error {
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
    Chart(PageId, ChartSetup),
    Calculation(PageId, BlockId),
}

#[derive(Default)]
struct Walk {
    pending: Vec<Root>,
    seen: HashSet<String>,
    found: Vec<Scope>,
    gone: Vec<String>,
}

impl Walk {
    fn of(found: Vec<Scope>) -> Self {
        Self {
            found,
            ..Self::default()
        }
    }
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
            let root = Root::Field(table.clone(), field.id.clone());
            if self.hides(permission, root, readable)? {
                hidden.push(field.id.clone());
            }
        }
        Ok(hidden)
    }

    pub(crate) fn hidden_values(
        &mut self,
        permission: &Permission,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Vec<String>, Error> {
        if matches!(permission, Permission::Owner) {
            return Ok(Vec::new());
        }
        let mut hidden = Vec::new();
        for formula in self.value_formulas(page, block)? {
            let context = Context::Line(page.clone(), block.clone());
            if self.hides(permission, Root::Formula(context, formula.clone()), &[])? {
                hidden.push(formula);
            }
        }
        Ok(hidden)
    }

    fn hides(
        &mut self,
        permission: &Permission,
        root: Root,
        readable: &[BlockId],
    ) -> Result<bool, Error> {
        let walk = self.walk(vec![root])?;
        self.withholds(permission, walk, readable)
    }

    fn withholds(
        &mut self,
        permission: &Permission,
        walk: Walk,
        readable: &[BlockId],
    ) -> Result<bool, Error> {
        for scope in walk.found {
            let given = matches!(&scope, Scope::Table(known) if readable.contains(known));
            if !given && !self.reads_scope(permission, &scope)? {
                return Ok(true);
            }
        }
        for gone in walk.gone {
            if !self.could_read(permission, &gone)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn derived_reads(&mut self, mutation: &Mutation) -> Result<Walk, Error> {
        let root = match mutation {
            Mutation::ChangeTables { tables } => return self.change_reads(tables),
            Mutation::ImportTables { made, tables, .. } => {
                let is_made = |id: &str| made.iter().any(|(made, _)| made.as_str() == id);
                let mut walk = self.change_reads(tables)?;
                walk.found
                    .retain(|scope| !matches!(scope, Scope::Table(it) if is_made(it.as_str())));
                walk.gone.retain(|id| !is_made(id));
                return Ok(walk);
            }
            Mutation::PasteTable { change, .. } => {
                return self.change_reads(std::slice::from_ref(change));
            }
            Mutation::SetViewTables { page, view, tables } => {
                let known = self
                    .view(page, view)?
                    .map_or_else(Vec::new, |view| view.tables().to_vec());
                let changed = known.iter().chain(tables);
                let changed =
                    changed.filter(|table| known.contains(table) != tables.contains(table));
                return self.walk(changed.cloned().map(Root::Table).collect());
            }
            Mutation::JoinField { table, .. } | Mutation::JoinValue { table, .. } => {
                Root::Table(table.clone())
            }
            Mutation::SetPageTemplate {
                template: Some(template),
                ..
            } => return Ok(Walk::of(vec![Scope::Page(template.clone())])),
            Mutation::SetFieldFormula {
                block,
                field,
                formula,
            } => {
                let known = Root::Field(block.clone(), field.clone());
                let given = Root::Formula(Context::Row(block.clone()), formula.clone());
                return self.walk(vec![known, given]);
            }
            Mutation::SetFieldLink {
                block,
                field,
                table,
            } => {
                let known = Root::Field(block.clone(), field.clone());
                let given = table.iter().cloned().map(Root::Table);
                return self.walk(given.chain([known]).collect());
            }
            Mutation::SetPrefix { block, field, .. }
            | Mutation::RenameField { block, field, .. }
            | Mutation::RemoveField { block, field }
            | Mutation::AddOption { block, field, .. }
            | Mutation::SetOption { block, field, .. }
            | Mutation::RemoveOption { block, field, .. }
            | Mutation::SetFieldKind { block, field, .. }
            | Mutation::SetFieldAddress { block, field, .. }
            | Mutation::SetFieldSeveral { block, field, .. }
            | Mutation::SetFieldFormat { block, field, .. } => {
                Root::Field(block.clone(), field.clone())
            }
            Mutation::AddTableBlock { fields, .. } => {
                let targets = fields.iter().filter_map(|field| field.table.clone());
                return self.walk(targets.map(Root::Table).collect());
            }
            Mutation::AddFields { block, fields } => {
                let targets = fields.iter().filter_map(|field| field.table.clone());
                let formulas = fields.iter().filter_map(|field| field.formula.clone());
                let row = |formula| Root::Formula(Context::Row(block.clone()), formula);
                let roots = targets.map(Root::Table).chain(formulas.map(row));
                return self.walk(roots.collect());
            }
            Mutation::AddLine {
                page, block, line, ..
            }
            | Mutation::SetLine {
                page,
                block,
                setup: line,
                ..
            } => Root::Formula(
                Context::Line(page.clone(), block.clone()),
                line.formula.clone(),
            ),
            Mutation::SetChart { page, setup, .. } => Root::Chart(page.clone(), setup.clone()),
            Mutation::BindAppConnection { table, .. }
            | Mutation::SetAppDraftConnection { table, .. } => Root::Table(table.clone()),
            Mutation::CreateAutomation { setup } | Mutation::SetAutomation { setup, .. } => {
                let Some(trigger) = &setup.trigger else {
                    return Ok(Walk::default());
                };
                let of_row = |field: &FieldId| Root::Field(trigger.table().clone(), field.clone());
                let mut roots: Vec<Root> = setup
                    .filters()
                    .map(|condition| of_row(&condition.field))
                    .collect();
                for step in &setup.steps {
                    match &step.act {
                        crate::Step::Fill(fill) => roots.extend(fill.read.iter().map(of_row)),
                        crate::Step::ChangeRows(change) => {
                            let table = &change.table;
                            let filters = change.filters.iter();
                            let filters = filters
                                .map(|filter| Root::Field(table.clone(), filter.field.clone()));
                            roots.push(Root::Table(table.clone()));
                            roots.extend(filters.chain(change.reads().map(of_row)));
                        }
                        _ => {}
                    }
                }
                return self.walk(roots);
            }
            _ => return Ok(Walk::default()),
        };
        self.walk(vec![root])
    }

    fn change_reads(&mut self, tables: &[TableChange]) -> Result<Walk, Error> {
        let mut roots = Vec::new();
        for change in tables {
            for field in &change.fields {
                if !field.added {
                    roots.push(Root::Field(change.table.clone(), field.field.clone()));
                }
                roots.extend(field.link.clone().map(Root::Table));
                let context = Context::Row(change.table.clone());
                roots.push(Root::Formula(context, field.formula.clone()));
            }
        }
        self.walk(roots)
    }

    fn walk(&mut self, pending: Vec<Root>) -> Result<Walk, Error> {
        let mut walk = Walk {
            pending,
            ..Walk::default()
        };
        while let Some(root) = walk.pending.pop() {
            match root {
                Root::Table(table) => self.table_scope(table, &mut walk)?,
                Root::Field(table, field) => self.field_reads(table, field, &mut walk)?,
                Root::Formula(context, text) => self.formula_reads(&context, &text, &mut walk)?,
                Root::Chart(page, setup) => self.chart_reads(&page, setup, &mut walk)?,
                Root::Calculation(page, block) => self.calculation_reads(page, block, &mut walk)?,
            }
        }
        Ok(walk)
    }

    fn table_scope(&mut self, table: BlockId, walk: &mut Walk) -> Result<(), Error> {
        match self.table_name(&table)? {
            Some(_) => walk.found.push(Scope::Table(table)),
            None => walk.gone.push(table.to_string()),
        }
        Ok(())
    }

    fn source_scope(&mut self, source: SourceId, walk: &mut Walk) -> Result<(), Error> {
        match known(self.area_of_source(&source))? {
            Some(_) => walk.found.push(Scope::Source(source)),
            None => walk.gone.push(source.to_string()),
        }
        Ok(())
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
            walk.gone.push(table.to_string());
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
        let refs: Vec<_> = formula
            .references()
            .map(|reference| reference.ids())
            .collect();
        let targets: HashSet<usize> = formula.links().iter().map(|(_, target)| *target).collect();
        for (holder_at, target_at) in formula.links() {
            let holder = match refs[*holder_at] {
                [table, link] => BlockId::parse(table).map(|table| (table, link.as_str())),
                [link] => match context {
                    Context::Row(table) => Some((table.clone(), link.as_str())),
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
            if let (Some(target), [field]) = (target, refs[*target_at]) {
                walk.pending
                    .push(Root::Field(target, FieldId::stored(field)));
            }
        }
        for (at, ids) in refs.into_iter().enumerate() {
            if targets.contains(&at) {
                continue;
            }
            match ids {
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
        if let (Some(page), Some(block)) = (PageId::parse(first), BlockId::parse(second))
            && let Some((doc, _)) = known(self.page(&page))?
            && let Some(setup) = chart::stored(doc, &block)
        {
            if self.page_scope(&page, walk)? {
                walk.pending.push(Root::Chart(page, setup));
            }
            return Ok(());
        }
        if let Some(table) = BlockId::parse(first) {
            walk.pending
                .push(Root::Field(table, FieldId::stored(second)));
        }
        match SourceId::parse(first) {
            Some(source) => self.source_scope(source, walk),
            None => Ok(()),
        }
    }

    fn page_scope(&mut self, page: &PageId, walk: &mut Walk) -> Result<bool, Error> {
        walk.found.push(Scope::Page(page.clone()));
        self.page_lives(page)
    }

    pub(crate) fn hides_chart(
        &mut self,
        permission: &Permission,
        page: &PageId,
        setup: ChartSetup,
    ) -> Result<bool, Error> {
        self.hides(permission, Root::Chart(page.clone(), setup), &[])
    }

    fn chart_reads(
        &mut self,
        page: &PageId,
        setup: ChartSetup,
        walk: &mut Walk,
    ) -> Result<(), Error> {
        let edges = [&setup.from, &setup.to].map(ChartEdge::field);
        if edges.iter().any(Option::is_some)
            && let Some((table, _)) = self.row_of(page)?
        {
            for field in edges.into_iter().flatten() {
                walk.pending.push(Root::Field(table.clone(), field.clone()));
            }
        }
        match &setup.source {
            None => {}
            Some(ChartSource::Table(table)) => {
                self.table_scope(table.clone(), walk)?;
                let value = setup.value.field();
                let filtered = setup.filters.iter().map(|filter| &filter.field);
                for field in setup.group.iter().chain(value).chain(filtered) {
                    walk.pending.push(Root::Field(table.clone(), field.clone()));
                }
                for home in self.counted_homes(table, &setup)? {
                    self.table_scope(home, walk)?;
                }
            }
            Some(ChartSource::Source(source)) => self.source_scope(source.clone(), walk)?,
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
        if !walk.seen.insert(format!("calculation {page} {block}")) {
            return Ok(());
        }
        let Some((doc, _)) = known(self.page(&page))? else {
            walk.gone.push(page.to_string());
            return Ok(());
        };
        let formulas = calculation::formulas(doc, &block);
        if !self.page_scope(&page, walk)? {
            return Ok(());
        }
        for formula in formulas {
            walk.pending.push(Root::Formula(
                Context::Line(page.clone(), block.clone()),
                formula,
            ));
        }
        Ok(())
    }
}

impl<S: Store> Workspace<S> {
    pub fn agent_roles(&mut self) -> Result<Vec<(AgentProfileId, RoleId)>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let mut listed: Vec<_> = model::sorted(doc, AGENTS)
            .into_iter()
            .filter_map(|entry| {
                let role = RoleId::stored(entry.get(ROLE)?);
                Some((AgentProfileId::new(entry.id), role))
            })
            .collect();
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
        let role = model::live(doc, AGENTS, profile.as_str())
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
        let map = model::top(doc, AGENTS)?;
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
                host,
                thread,
                ..
            } if *for_person == *self.owner() => {
                let grant = self
                    .live_agent_grant(&agent_grant::key(host, thread))?
                    .ok_or(Error::NoGrant)?;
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
        let mut sensitive = |role| Ok::<_, Error>(self.role(role)?.setup.sensitive.contains(&kind));
        match permission {
            Permission::Owner => Ok(false),
            Permission::Role(role) => sensitive(role),
            Permission::Agent {
                role, grant_role, ..
            } => Ok(sensitive(role)? || sensitive(grant_role)?),
        }
    }

    pub(crate) fn holds_back(
        &mut self,
        permission: &Permission,
        mutation: &Mutation,
    ) -> Result<bool, Error> {
        match sensitive_kind(mutation) {
            Some(kind) => self.sensitive_in(permission, kind),
            None if crate::loss::may_lose(mutation) => {
                Ok(self.sensitive_in(permission, Sensitive::Deletion)? && self.loses(mutation)?)
            }
            None => Ok(false),
        }
    }

    pub(crate) fn gate(
        &mut self,
        permission: &Permission,
        mutation: &Mutation,
    ) -> Result<Gate, Error> {
        if let (true, Some(page)) = (mutation.comments(), mutation.page()) {
            return self.comment_gate(permission, mutation, page);
        }
        let scopes = self.scopes_of(mutation)?;
        if scopes.is_empty() {
            let mut gate = self.app_gate(permission, mutation)?;
            if let Some(page) = mutation.page()
                && self.row_of(page)?.is_some()
                && self.scope_gate(permission, &Scope::Page(page.clone()))? == Gate::Propose
            {
                gate = Gate::Propose;
            }
            self.check_derived_reads(permission, mutation)?;
            return Ok(gate);
        }
        if matches!(mutation, Mutation::SetOutsideRow { .. }) {
            return Err(Error::NotAllowed);
        }
        let mut gate = Gate::Apply;
        for scope in &scopes {
            if self.scope_gate(permission, scope)? == Gate::Propose {
                gate = Gate::Propose;
            }
        }
        if let Mutation::MoveRows { .. } = mutation {
            self.check_named(permission, mutation)?;
            gate = Gate::Propose;
        }
        if let Some(copied) = copied_scope(mutation)
            && !self.permission_allows(permission, &copied)?.read
        {
            return Err(unreadable());
        }
        self.check_derived_reads(permission, mutation)?;
        let automations = match permission {
            Permission::Owner => false,
            _ => match self.copies(mutation)? {
                Some(copying) => self.check_copied(permission, copying)?,
                None => false,
            },
        };
        let sensitive = self.holds_back(permission, mutation)?;
        let needs_person = self.needs_person(mutation)?;
        let by_agent = matches!(permission, Permission::Agent { .. });
        if by_agent {
            self.check_choices(mutation)?;
        }
        if needs_person && matches!(mutation, Mutation::SetAutomationOn { on: true, .. }) {
            return Err(Error::NotAllowed);
        }
        Ok(
            if sensitive || needs_person || automations || by_agent && mutation.sets_automation() {
                Gate::Propose
            } else {
                gate
            },
        )
    }

    fn comment_gate(
        &mut self,
        permission: &Permission,
        mutation: &Mutation,
        page: &PageId,
    ) -> Result<Gate, Error> {
        let scope = Scope::Page(page.clone());
        let allows = self.permission_allows(permission, &scope)?;
        if !allows.read || !allows.comment {
            return Err(Error::Denied {
                capability: Capability::Comment,
                table: if allows.read {
                    self.scope_name(&scope)?
                } else {
                    String::new()
                },
            });
        }
        match mutation {
            Mutation::AddComment { .. } | Mutation::ResolveComment { .. } => Ok(Gate::Apply),
            _ => Err(Error::NotAllowed),
        }
    }

    fn scope_gate(&mut self, permission: &Permission, scope: &Scope) -> Result<Gate, Error> {
        let allows = self.permission_allows(permission, scope)?;
        if allows.apply {
            return Ok(Gate::Apply);
        }
        if allows.propose {
            return Ok(Gate::Propose);
        }
        Err(Error::Denied {
            capability: Capability::Apply,
            table: if allows.read {
                self.scope_name(scope)?
            } else {
                String::new()
            },
        })
    }

    pub(crate) fn scope_of(&mut self, mutation: &Mutation) -> Result<Option<Scope>, Error> {
        if let Mutation::SetCodeText { .. } = mutation {
            return Ok(self.capabilities_area()?.map(Scope::Area));
        }
        Ok(scope_of(mutation))
    }

    pub(crate) fn scopes_of(&mut self, mutation: &Mutation) -> Result<Vec<Scope>, Error> {
        let mut scopes: Vec<Scope> = self.scope_of(mutation)?.into_iter().collect();
        for table in mutation.also_writes() {
            let scope = Scope::Table(table.clone());
            if !scopes.is_empty() && !scopes.contains(&scope) {
                scopes.push(scope);
            }
        }
        Ok(scopes)
    }

    fn check_derived_reads(
        &mut self,
        permission: &Permission,
        mutation: &Mutation,
    ) -> Result<(), Error> {
        let walk = self.derived_reads(mutation)?;
        match self.withholds(permission, walk, &[])? {
            true => Err(unreadable()),
            false => Ok(()),
        }
    }

    pub(crate) fn reads_automation(
        &mut self,
        permission: &Permission,
        setup: &AutomationSetup,
    ) -> Result<bool, Error> {
        let setup = Box::new(setup.clone());
        let mut walk = self.derived_reads(&Mutation::CreateAutomation {
            setup: setup.clone(),
        })?;
        for table in setup.tables() {
            self.table_scope(table.clone(), &mut walk)?;
        }
        for step in &setup.steps {
            if let Step::CreatePage {
                template,
                area,
                parent,
                row,
                ..
            } = &step.act
            {
                let shipped = crate::liquid_template::title_of(template).is_some();
                for page in parent.iter().chain((!shipped).then_some(template)) {
                    match known(self.area_of(page))? {
                        Some(_) => walk.found.push(Scope::Page(page.clone())),
                        None => walk.gone.push(page.to_string()),
                    }
                }
                walk.found.extend((!row).then(|| Scope::Area(area.clone())));
            }
        }
        Ok(!self.withholds(permission, walk, &[])?)
    }

    pub(crate) fn reads_scope(
        &mut self,
        permission: &Permission,
        scope: &Scope,
    ) -> Result<bool, Error> {
        let allows = known(self.permission_allows(permission, scope))?;
        Ok(allows.is_some_and(|allows| allows.read))
    }

    pub(crate) fn check_copied(
        &mut self,
        permission: &Permission,
        copying: Copying,
    ) -> Result<bool, Error> {
        let (page, with, becomes) = match copying {
            Copying::File(file) => return Ok(file.brings_automations()),
            Copying::Page(page, with, becomes) => (page, with, becomes),
        };
        let mut proposes = false;
        if let Becomes::Same(template) = &becomes {
            for scope in self.staying_scopes(template)? {
                proposes |= self.scope_gate(permission, &scope)? == Gate::Propose;
            }
        }
        let mut scopes = vec![Scope::Page(page.clone())];
        if with.pages {
            let area = self.area_of(&page)?;
            scopes.extend(self.branch(&area, &page)?.into_iter().map(Scope::Page));
        }
        let tables = self.copied_tables(&with)?;
        scopes.extend(tables.into_iter().map(|(table, _)| Scope::Table(table)));
        let parts = self.read_definition(
            &page,
            &with,
            crate::template_read::Threads::LeftOut,
            PageId::new()?,
            &becomes,
        )?;
        let stays = parts.stays.automations.iter();
        let stays = stays.filter_map(|(_, setup)| setup.as_ref());
        let named = parts
            .automations
            .iter()
            .map(|part| &part.setup)
            .chain(stays);
        let named = named.flat_map(crate::AutomationSetup::templates);
        let named = named.map(PageId::to_string).collect::<Vec<_>>();
        for id in parts.outside.iter().chain(&parts.sources).chain(&named) {
            match self.scope_named(id)? {
                Some(scope) => scopes.push(scope),
                None if self.lies_withheld(permission, id)? => return Err(unreadable()),
                None => {}
            }
        }
        for scope in scopes {
            if !self.permission_allows(permission, &scope)?.read {
                return Err(unreadable());
            }
        }
        self.all_stay_in_template(&parts.outside, becomes.within())?;
        proposes |= !parts.automations.is_empty() || !parts.stays.automations.is_empty();
        proposes |= self.sensitive_in(permission, Sensitive::Deletion)?
            && !self.apps_without_view(&parts.stays)?.is_empty();
        Ok(proposes)
    }

    fn staying_scopes(&mut self, template: &PageId) -> Result<Vec<Scope>, Error> {
        let own = self.brought(template)?;
        let pages = self.pages_copied(template, &own)?.into_iter();
        let tables = self.copied_tables(&own)?.into_iter();
        let tables = tables.map(|(table, _)| Scope::Table(table));
        Ok(pages.map(Scope::Page).chain(tables).collect())
    }

    fn scope_named(&mut self, id: &str) -> Result<Option<Scope>, Error> {
        let (table, page, source) = (
            BlockId::stored(id),
            PageId::stored(id),
            SourceId::stored(id),
        );
        if self.table_name(&table)?.is_some() {
            return Ok(Some(Scope::Table(table)));
        }
        if self.any_table_name(&table).is_some() {
            return Ok(None);
        }
        let page_in = known(self.area_of(&page));
        if matches!(page_in, Ok(Some(_))) {
            return Ok(Some(Scope::Page(page)));
        }
        if known(self.area_of_source(&source))?.is_some() {
            return Ok(Some(Scope::Source(source)));
        }
        page_in.map(|_| None)
    }

    fn app_gate(&mut self, permission: &Permission, mutation: &Mutation) -> Result<Gate, Error> {
        let allowed = match mutation {
            Mutation::SetAppDraftFile { block, .. }
            | Mutation::SetAppDraftAsset { block, .. }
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
                    && self
                        .permission_allows(permission, &Scope::Page(page.clone()))?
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

    pub(crate) fn draft_gate(
        &mut self,
        permission: &Permission,
        block: &BlockId,
    ) -> Result<Gate, Error> {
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
            Scope::Page(page) => match self.row_of(page)? {
                Some((table, _)) => self.table_name(&table)?.unwrap_or_default(),
                None => self
                    .any_page(page)
                    .map_or_else(String::new, |(_, title)| title),
            },
            Scope::Table(table) => self.table_name(table)?.unwrap_or_default(),
            Scope::Source(source) => self.any_source_name(source).unwrap_or_default(),
        })
    }
}
