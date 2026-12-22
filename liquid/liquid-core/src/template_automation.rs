use automerge::AutoCommit;
use automerge::transaction::Transactable;

use crate::automation::{AUTOMATIONS, CAME_WITH, MAX_AUTOMATIONS, ON, ROLE, SETUP, encode, read};
use crate::liquid_template::Shipped;
use crate::model;
use crate::store::Store;
use crate::template::{AutomationPart, Copied, Names};
use crate::template_file::TemplateFile;
use crate::workspace::{Workspace, Written};
use crate::{
    AreaId, Assign, Assignee, AutomationId, AutomationSetup, BlockId, Cell, CellInput, Changed,
    Document, Error, FieldId, Match, ModelPick, Mutation, NamedAgent, NewThread, PageId, Place,
    Step, Template, ThreadPermissions,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stays {
    TableStays(String),
    RowsStay(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Agent,
    Project,
    Access,
}

pub(crate) enum Copying {
    File(TemplateFile),
    Page(PageId, Copied),
}

impl Assign {
    pub(crate) fn open(task: &str) -> Self {
        Self {
            host: String::new(),
            host_name: String::new(),
            to: Assignee::Thread(Box::new(NewThread {
                root: String::new(),
                project: String::new(),
                model: ModelPick::default(),
                permissions: ThreadPermissions::Supervised,
                access: None,
                ask_access: true,
            })),
            task: task.to_owned(),
            field: None,
        }
    }

    pub fn missing(&self) -> Vec<Missing> {
        match &self.to {
            Assignee::Agent(agent) if agent.id.is_empty() => vec![Missing::Agent],
            Assignee::Agent(_) => Vec::new(),
            Assignee::Thread(thread) => {
                let project = thread.root.is_empty().then_some(Missing::Project);
                let access = thread.ask_access.then_some(Missing::Access);
                project.into_iter().chain(access).collect()
            }
        }
    }

    fn without_place(&self) -> Self {
        let open = Self::open(&self.task);
        let to = match &self.to {
            Assignee::Agent(_) => Assignee::Agent(NamedAgent {
                id: String::new(),
                name: String::new(),
            }),
            Assignee::Thread(_) => open.to,
        };
        Self {
            to,
            field: self.field.clone(),
            ..open
        }
    }
}

impl AutomationSetup {
    pub fn missing(&self) -> Vec<Missing> {
        self.assigns().map(Assign::missing).unwrap_or_default()
    }

    pub(crate) fn check_complete(&self) -> Result<(), Error> {
        match self.missing().is_empty() {
            true => Ok(()),
            false => Err(Error::Refused(
                "the step does not say yet which agent, project or access it uses".into(),
            )),
        }
    }

    fn cells(&self) -> Vec<(&BlockId, &FieldId, &Cell)> {
        let Some(table) = self.trigger.as_ref().map(crate::Trigger::table) else {
            return Vec::new();
        };
        let mut cells = Vec::new();
        for condition in &self.conditions {
            if let Match::Is(cell) | Match::IsNot(cell) | Match::Above(cell) | Match::Below(cell) =
                &condition.matches
            {
                cells.push((table, &condition.field, cell));
            }
        }
        for step in &self.steps {
            match step {
                Step::Set { field, value } => cells.push((table, field, value)),
                Step::AddRow { table, cells: set } => {
                    for (field, input) in set {
                        if let CellInput::Value(cell) = input {
                            cells.push((table, field, cell));
                        }
                    }
                }
                Step::CreatePage { .. } | Step::Notify { .. } | Step::Assign(_) => {}
            }
        }
        cells
    }

    fn renamed(mut self, names: &Names) -> Result<Self, Error> {
        for step in &mut self.steps {
            match step {
                Step::Assign(assign) => **assign = assign.without_place(),
                Step::CreatePage { parent, .. } => {
                    if parent
                        .as_ref()
                        .is_some_and(|page| !names.knows(page.as_str()))
                    {
                        *parent = None;
                    }
                }
                Step::Set { .. } | Step::AddRow { .. } | Step::Notify { .. } => {}
            }
        }
        serde_json::from_str(&names.within(&encode(&self)?)).map_err(|_| Error::WrongKind)
    }

    fn moved(&mut self, from: &AreaId, to: &AreaId) {
        for step in &mut self.steps {
            if let Step::CreatePage { area, .. } = step
                && area == from
            {
                *area = to.clone();
            }
        }
    }
}

pub(crate) fn insert(
    doc: &mut AutoCommit,
    setup: &AutomationSetup,
    fields: &[(&str, &str)],
    on: bool,
) -> Result<AutomationId, Error> {
    let map = model::ensure_map(doc, AUTOMATIONS)?;
    let held = model::sorted_in(doc, &map);
    if held.len() >= MAX_AUTOMATIONS {
        return Err(Error::TooMany);
    }
    let id = AutomationId::new()?;
    let entry = model::insert_at(doc, &map, &held, Place::Last, id.as_str(), fields)?;
    doc.put(&entry, SETUP, encode(setup)?)?;
    doc.put(&entry, ON, on)?;
    Ok(id)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn stays(
        &mut self,
        setup: &AutomationSetup,
        copied: &[(BlockId, bool)],
    ) -> Result<Option<Stays>, Error> {
        let of = |table: &BlockId| copied.iter().find(|(known, _)| known == table);
        for table in setup.tables() {
            if of(table).is_none() {
                let name = self.table_name(table)?.unwrap_or_default();
                return Ok(Some(Stays::TableStays(name)));
            }
        }
        for (table, field, cell) in setup.cells() {
            if !matches!(cell, Cell::Links(rows) if !rows.is_empty()) {
                continue;
            }
            let database = self.database(table)?.ok_or(Error::NotFound)?;
            let known = database.fields.into_iter().find(|known| known.id == *field);
            if let Some((target, false)) = known.and_then(|known| known.link).as_ref().and_then(of)
            {
                let name = self.table_name(target)?.unwrap_or_default();
                return Ok(Some(Stays::RowsStay(name)));
            }
        }
        Ok(None)
    }

    pub(crate) fn automations_on(
        &mut self,
        tables: &[(BlockId, bool)],
    ) -> Result<Vec<crate::Automation>, Error> {
        let mut found = read(self.doc(&Document::Workspace)?);
        found.retain(|automation| {
            let trigger = automation.setup.trigger.as_ref();
            trigger.is_some_and(|on| tables.iter().any(|(table, _)| table == on.table()))
        });
        Ok(found)
    }

    pub(crate) fn automation_parts(
        &mut self,
        copied: &[(BlockId, bool)],
        names: &Names,
    ) -> Result<Vec<AutomationPart>, Error> {
        let mut parts = Vec::new();
        for automation in self.automations_on(copied)? {
            if self.stays(&automation.setup, copied)?.is_none() {
                parts.push(AutomationPart {
                    setup: automation.setup.renamed(names)?,
                    role: Template::kept(&automation.role),
                });
            }
        }
        Ok(parts)
    }

    pub(crate) fn write_automations(
        &mut self,
        parts: Vec<AutomationPart>,
        from: &AreaId,
        area: &AreaId,
        came_with: Option<&PageId>,
        written: &mut Written,
    ) -> Result<(), Error> {
        if parts.is_empty() {
            return Ok(());
        }
        let doc = self.doc(&Document::Workspace)?;
        for mut part in parts {
            part.setup.moved(from, area);
            let mut fields = vec![(ROLE, part.role.as_str())];
            fields.extend(came_with.map(|page| (CAME_WITH, page.as_str())));
            insert(doc, &part.setup, &fields, false)?;
        }
        written.touched.push(Document::Workspace);
        written.changed.push(Changed::Automations);
        Ok(())
    }

    pub(crate) fn write_leave_automations_off(&mut self, page: &PageId) -> Result<Written, Error> {
        self.area_of(page)?;
        let doc = self.doc(&Document::Workspace)?;
        let mut left = false;
        for automation in read(doc) {
            if automation.came_with.as_ref() == Some(page) {
                let entry =
                    model::live(doc, AUTOMATIONS, automation.id.as_str()).ok_or(Error::NotFound)?;
                doc.delete(&entry, CAME_WITH)?;
                left = true;
            }
        }
        match left {
            true => Ok(Written::new(Document::Workspace, Changed::Automations)),
            false => Err(Error::NoChange),
        }
    }

    pub(crate) fn delete_template_automations(
        &mut self,
        pages: &[PageId],
        written: &mut Written,
    ) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        let mut deleted = false;
        for automation in read(doc) {
            if automation.template.is_some_and(|own| pages.contains(&own)) {
                let entry =
                    model::live(doc, AUTOMATIONS, automation.id.as_str()).ok_or(Error::NotFound)?;
                model::mark_deleted(doc, &entry)?;
                deleted = true;
            }
        }
        if deleted {
            written.touched.push(Document::Workspace);
            written.changed.push(Changed::Automations);
        }
        Ok(())
    }

    pub(crate) fn copies(&mut self, mutation: &Mutation) -> Result<Option<Copying>, Error> {
        Ok(match mutation {
            Mutation::DuplicatePage { page, with, .. } => {
                let with = match self.template_of(page)?.as_ref() == Some(page) {
                    true => self.brought(page)?,
                    false => with.clone(),
                };
                Some(Copying::Page(page.clone(), with))
            }
            Mutation::SetTemplateTables { page, with } => {
                Some(Copying::Page(page.clone(), with.clone()))
            }
            Mutation::CreatePageFrom { template, .. }
            | Mutation::InsertTemplate { template, .. } => {
                Some(match self.template_origin(template)? {
                    Shipped::File(file) => Copying::File(file),
                    Shipped::Page(page) => {
                        let with = self.brought(&page)?;
                        Copying::Page(page, with)
                    }
                })
            }
            _ => None,
        })
    }
}
