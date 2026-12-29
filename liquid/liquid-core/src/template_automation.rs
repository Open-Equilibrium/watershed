use std::collections::{HashMap, HashSet};

use automerge::AutoCommit;
use automerge::transaction::Transactable;

use crate::automation::{
    AUTOMATIONS, CAME_WITH, MAX_AUTOMATIONS, ON, ROLE, SETUP, encode, read, template_of,
};
use crate::liquid_template::Shipped;
use crate::model;
use crate::store::Store;
use crate::template::{AutomationPart, Copied, Kept, Names};
use crate::template_brought::Becomes;
use crate::template_file::TemplateFile;
use crate::template_read::Chosen;
use crate::workspace::{Workspace, Written};
use crate::{
    AreaId, Assign, Assignee, Automation, AutomationId, AutomationSetup, BlockId, Cell, CellInput,
    Changed, Document, Error, FieldId, Match, ModelPick, Mutation, NamedAgent, NewThread, PageId,
    Place, Step, Template, ThreadPermissions,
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
    Page(PageId, Copied, Becomes),
}

fn asked(matches: &Match) -> impl Iterator<Item = &Cell> {
    let cell = match matches {
        Match::Is(cell)
        | Match::IsNot(cell)
        | Match::Above(cell)
        | Match::Below(cell)
        | Match::AnyOf(cell)
        | Match::AllOf(cell)
        | Match::NoneOf(cell) => Some(cell),
        _ => None,
    };
    cell.into_iter()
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
                together: false,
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
        let mut open = Self::open(&self.task);
        if let Assignee::Thread(thread) = &mut open.to {
            thread.together = self.shares();
        }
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
        for condition in self.filters() {
            let asked = asked(&condition.matches);
            cells.extend(asked.map(|cell| (table, &condition.field, cell)));
        }
        for step in &self.steps {
            match &step.act {
                Step::Set { field, value } => cells.push((table, field, value)),
                Step::Change { field, add, remove } => {
                    cells.extend([(table, field, add), (table, field, remove)]);
                }
                Step::AddRow { table, cells: set } => {
                    for (field, input) in set {
                        if let CellInput::Value(cell) = input {
                            cells.push((table, field, cell));
                        }
                    }
                }
                Step::ChangeRows(change) => {
                    for filter in &change.filters {
                        cells.extend(
                            asked(&filter.matches).map(|cell| (&change.table, &filter.field, cell)),
                        );
                    }
                    for (field, given) in &change.cells {
                        if let CellInput::Value(cell) = given.input() {
                            cells.push((&change.table, field, cell));
                        }
                    }
                }
                Step::CreatePage { .. } | Step::Notify { .. } | Step::Assign(_) | Step::Fill(_) => {
                }
            }
        }
        cells
    }

    pub(crate) fn parents(&self) -> impl Iterator<Item = &PageId> {
        self.steps.iter().filter_map(|step| match &step.act {
            Step::CreatePage { parent, .. } => parent.as_ref(),
            _ => None,
        })
    }

    pub(crate) fn templates(&self) -> impl Iterator<Item = &PageId> {
        self.steps.iter().filter_map(|step| match &step.act {
            Step::CreatePage { template, .. } => Some(template),
            _ => None,
        })
    }

    fn templates_mut(&mut self) -> impl Iterator<Item = &mut PageId> {
        self.steps
            .iter_mut()
            .filter_map(|step| match &mut step.act {
                Step::CreatePage { template, .. } => Some(template),
                _ => None,
            })
    }

    fn without_places(mut self, names: &Names) -> Self {
        for step in &mut self.steps {
            if let Step::Assign(assign) = &mut step.act {
                **assign = assign.without_place();
            }
        }
        self.keep_parents(|page| names.knows(page.as_str()));
        self.outside = false;
        self
    }

    fn keep_parents(&mut self, kept: impl Fn(&PageId) -> bool) {
        for step in &mut self.steps {
            if let Step::CreatePage { parent, .. } = &mut step.act {
                *parent = parent.take().filter(&kept);
            }
        }
    }

    pub(crate) fn renamed(
        mut self,
        names: &Names,
        made: &HashMap<PageId, PageId>,
    ) -> Result<Self, Error> {
        let mut templates = Vec::new();
        for template in self.templates_mut() {
            templates.push(made.get(template).unwrap_or(template).clone());
            *template = PageId::stored("");
        }
        let text = names.within(&encode(&self)?);
        let mut renamed: Self = serde_json::from_str(&text).map_err(|_| Error::WrongKind)?;
        for (template, known) in renamed.templates_mut().zip(templates) {
            *template = known;
        }
        Ok(renamed)
    }

    pub(crate) fn beside_parents(mut self, before: &Self, home: &AreaId) -> Self {
        for (step, known) in self.steps.iter_mut().zip(&before.steps) {
            if let (Step::CreatePage { area, parent, .. }, Step::CreatePage { parent: old, .. }) =
                (&mut step.act, &known.act)
                && parent != old
            {
                area.clone_from(home);
            }
        }
        self
    }

    fn moved(&mut self, from: &AreaId, to: &AreaId) {
        for step in &mut self.steps {
            if let Step::CreatePage { area, parent, .. } = &mut step.act
                && (area == from || parent.is_some())
            {
                *area = to.clone();
            }
        }
    }
}

impl Automation {
    pub(crate) fn part(
        self,
        area: AreaId,
        names: &Names,
        made: &HashMap<PageId, PageId>,
    ) -> Result<AutomationPart, Error> {
        Ok(AutomationPart {
            area,
            setup: self.setup.without_places(names).renamed(names, made)?,
            role: Template::kept(&self.role),
        })
    }
}

pub(crate) fn insert(
    doc: &mut AutoCommit,
    setup: &AutomationSetup,
    fields: &[(&str, &str)],
    on: bool,
) -> Result<AutomationId, Error> {
    let map = model::top(doc, AUTOMATIONS)?;
    let held = model::Siblings::read(doc, &map, |_| true);
    if held.living.len() >= MAX_AUTOMATIONS {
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
        copied: &[(BlockId, Kept)],
    ) -> Result<Option<Stays>, Error> {
        for table in setup.tables() {
            if Kept::of(copied, table).is_none() {
                let name = self.table_name(table)?.unwrap_or_default();
                return Ok(Some(Stays::TableStays(name)));
            }
        }
        for (table, field, cell) in setup.cells() {
            let Cell::Links(rows) = cell else { continue };
            let database = self.database(table)?.ok_or(Error::NotFound)?;
            let known = database.fields.into_iter().find(|known| known.id == *field);
            let Some(target) = known.and_then(|known| known.link) else {
                continue;
            };
            if Kept::of(copied, &target).is_some_and(|kept| !rows.iter().all(|row| kept.keeps(row)))
            {
                let name = self.table_name(&target)?.unwrap_or_default();
                return Ok(Some(Stays::RowsStay(name)));
            }
        }
        Ok(None)
    }

    pub(crate) fn without_left_rows(
        &mut self,
        mut setup: AutomationSetup,
        names: &Names,
    ) -> Result<AutomationSetup, Error> {
        let mut left = HashSet::new();
        for page in setup.parents() {
            if let Some((table, row)) = self.row_of(page)? {
                let (table, _) = self.living(&table, &row)?;
                if !names.keeps_rows(table.as_str()) {
                    left.insert(page.clone());
                }
            }
        }
        setup.keep_parents(|page| !left.contains(page));
        Ok(setup)
    }

    pub(crate) fn automations_copied(
        &mut self,
        chosen: &Chosen,
    ) -> Result<Vec<(Automation, Option<Stays>)>, Error> {
        let mut found = Vec::new();
        for automation in read(self.doc(&Document::Workspace)?) {
            let copied = match automation.template {
                Some(_) => &chosen.own,
                None => &chosen.all,
            };
            let trigger = automation.setup.trigger.as_ref().map(crate::Trigger::table);
            let starts = trigger.is_some_and(|table| Kept::of(copied, table).is_some());
            let uses = |(table, _): &_| automation.setup.tables().any(|used| used == table);
            if starts && chosen.tables.iter().any(uses) {
                let stays = self.stays(&automation.setup, copied)?;
                found.push((automation, stays));
            }
        }
        Ok(found)
    }

    pub(crate) fn write_automations(
        &mut self,
        parts: Vec<AutomationPart>,
        area: &AreaId,
        came_with: Option<&PageId>,
        written: &mut Written,
    ) -> Result<(), Error> {
        if parts.is_empty() {
            return Ok(());
        }
        let doc = self.doc(&Document::Workspace)?;
        for mut part in parts {
            part.setup.moved(&part.area, area);
            let mut fields = vec![(ROLE, part.role.as_str())];
            if template_of(doc, &part.setup).is_none() {
                fields.extend(came_with.map(|page| (CAME_WITH, page.as_str())));
            }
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

    pub(crate) fn rename_automations(
        &mut self,
        staying: &[(AutomationId, Option<AutomationSetup>)],
    ) -> Result<Written, Error> {
        if staying.is_empty() {
            return Ok(Written::default());
        }
        let doc = self.doc(&Document::Workspace)?;
        for (automation, setup) in staying {
            let entry =
                model::live(doc, AUTOMATIONS, automation.as_str()).ok_or(Error::NotFound)?;
            match setup {
                Some(setup) => doc.put(&entry, SETUP, encode(setup)?)?,
                None => model::mark_deleted(doc, &entry)?,
            }
        }
        Ok(Written::new(Document::Workspace, Changed::Automations))
    }

    pub(crate) fn copies(&mut self, mutation: &Mutation) -> Result<Option<Copying>, Error> {
        Ok(match mutation {
            Mutation::DuplicatePage {
                page,
                template,
                with,
                ..
            } => {
                let (with, becomes) = self.duplicated(page, *template, with)?;
                Some(Copying::Page(page.clone(), with, becomes))
            }
            Mutation::SetTemplateTables { page, with } => {
                let mut all = self.brought(page)?;
                all.add(with);
                let becomes = Becomes::Same(page.clone());
                Some(Copying::Page(page.clone(), all, becomes))
            }
            Mutation::CreatePageFrom {
                template, parent, ..
            } => {
                let within = self.template_above(parent.as_ref())?;
                Some(self.copies_of(template, within, false)?)
            }
            Mutation::InsertTemplate { page, template, .. } => {
                Some(self.copies_onto(page, template)?)
            }
            _ => None,
        })
    }

    pub(crate) fn copies_onto(
        &mut self,
        page: &PageId,
        template: &PageId,
    ) -> Result<Copying, Error> {
        let within = self.template_of(page)?;
        let row = self.row_of(page)?.is_some();
        self.copies_of(template, within, row)
    }

    pub(crate) fn copies_of(
        &mut self,
        template: &PageId,
        within: Option<PageId>,
        row: bool,
    ) -> Result<Copying, Error> {
        let origin = self.template_origin(template)?;
        self.copying(origin, within, row)
    }

    pub(crate) fn copying(
        &mut self,
        origin: Shipped,
        within: Option<PageId>,
        row: bool,
    ) -> Result<Copying, Error> {
        Ok(match origin {
            Shipped::File(file) => Copying::File(file),
            Shipped::Page(page) => {
                let with = match row {
                    true => self.shown_with(&page, within.as_ref())?,
                    false => self.brought(&page)?,
                };
                Copying::Page(page, with, Becomes::Page(within))
            }
        })
    }
}
