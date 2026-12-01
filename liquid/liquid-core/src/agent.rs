use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT};

use crate::model::{self, NAME};
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::Written;
use crate::{
    Actor, AgentProfileId, Capability, Changed, Document, Error, Mutation, Permission, RoleId,
    Sensitive, Template, Workspace,
};

const AGENTS: &str = "agents";
const ROLE: &str = "role";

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
        | Mutation::UnbindAppConnection { .. } => return None,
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

pub(crate) fn sensitive_kind(mutation: &Mutation) -> Option<Sensitive> {
    Some(match mutation {
        Mutation::DeletePage { .. }
        | Mutation::RemoveView { .. }
        | Mutation::RemoveViews { .. }
        | Mutation::DeleteTable { .. }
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

fn top(doc: &mut AutoCommit) -> Result<ObjId, Error> {
    match model::child(doc, &ROOT, AGENTS) {
        Some(map) => Ok(map),
        None => Ok(doc.put_object(ROOT, AGENTS, ObjType::Map)?),
    }
}

impl<S: Store> Workspace<S> {
    pub fn agent_roles(&mut self) -> Result<Vec<(AgentProfileId, RoleId)>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(doc, &ROOT, AGENTS) else {
            return Ok(Vec::new());
        };
        Ok(model::sorted_in(doc, &map)
            .into_iter()
            .filter_map(|listed| {
                let role = RoleId::stored(listed.get(ROLE)?);
                Some((AgentProfileId::new(listed.id), role))
            })
            .collect())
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
            } if *for_person == *self.owner() => Ok(Permission::Role(self.agent_role(profile)?)),
            _ => self.permit(actor),
        }
    }

    pub(crate) fn gate(&mut self, role: &RoleId, mutation: &Mutation) -> Result<Gate, Error> {
        let scope = scope_of(mutation).ok_or(Error::NotAllowed)?;
        let allows = self.scope_allows(role, &scope)?;
        if !allows.apply && !allows.propose {
            return Err(Error::Denied {
                capability: Capability::Apply,
                table: self.scope_name(&scope)?,
            });
        }
        if let Some(copied) = copied_scope(mutation)
            && !self.scope_allows(role, &copied)?.read
        {
            return Err(Error::Denied {
                capability: Capability::Read,
                table: self.scope_name(&copied)?,
            });
        }
        let sensitive = match sensitive_kind(mutation) {
            Some(kind) => self.role(role)?.setup.sensitive.contains(&kind),
            None => false,
        };
        Ok(if allows.apply && !sensitive {
            Gate::Apply
        } else {
            Gate::Propose
        })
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
