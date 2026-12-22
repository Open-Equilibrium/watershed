use crate::store::Store;
use crate::workspace::{Loaded, Workspace, Written};
use crate::{
    AreaId, Assign, AutomationSetup, BlockId, Cell, Created, Error, FieldId, FieldKind, Layout,
    Mutation, OptionId, PageId, Place, Step, TabSetup, Trigger,
};

const STATUS: [(&str, u8); 5] = [
    ("Backlog", 0),
    ("Ready", 1),
    ("In progress", 2),
    ("In review", 3),
    ("Done", 4),
];
const PRIORITY: [(&str, u8); 3] = [("High", 5), ("Medium", 1), ("Low", 0)];
const EPIC_STATUS: [(&str, u8); 3] = [("Planned", 0), ("In progress", 2), ("Done", 4)];

fn first<T>(items: &[T]) -> Result<&T, Error> {
    items.first().ok_or(Error::NotFound)
}

impl<S: Store> Workspace<S> {
    fn write_part(
        &mut self,
        all: &mut Written,
        mutation: &Mutation,
    ) -> Result<Option<Created>, Error> {
        let mut written = self.write(mutation)?;
        for (document, doc) in std::mem::take(&mut written.new) {
            self.docs.insert(document, Loaded::new(doc, 0));
        }
        written.index = self.index_writes(mutation, &written, None)?;
        let created = written.created.take();
        all.absorb(written);
        Ok(created)
    }

    fn new_table(
        &mut self,
        all: &mut Written,
        area: &AreaId,
        name: &str,
        title: &str,
    ) -> Result<(BlockId, FieldId), Error> {
        let create = Mutation::CreateTable {
            area: area.clone(),
            name: name.into(),
            id: None,
        };
        let Some(Created::Table(block)) = self.write_part(all, &create)? else {
            return Err(Error::NotFound);
        };
        let database = self.database(&block)?.ok_or(Error::NotFound)?;
        let field = first(&database.fields)?.id.clone();
        let rename = Mutation::RenameField {
            block: block.clone(),
            field: field.clone(),
            name: title.into(),
        };
        self.write_part(all, &rename)?;
        Ok((block, field))
    }

    fn new_field(
        &mut self,
        all: &mut Written,
        block: &BlockId,
        name: &str,
        kind: FieldKind,
    ) -> Result<FieldId, Error> {
        let add = Mutation::AddField {
            block: block.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        };
        match self.write_part(all, &add)? {
            Some(Created::Field(field)) => Ok(field),
            _ => Err(Error::NotFound),
        }
    }

    fn new_select(
        &mut self,
        all: &mut Written,
        block: &BlockId,
        name: &str,
        options: &[(&str, u8)],
    ) -> Result<(FieldId, Vec<OptionId>), Error> {
        let field = self.new_field(all, block, name, FieldKind::Select)?;
        let mut added = Vec::new();
        for (name, color) in options {
            let add = Mutation::AddOption {
                block: block.clone(),
                field: field.clone(),
                name: (*name).into(),
                color: *color,
            };
            if let Some(Created::Option(option)) = self.write_part(all, &add)? {
                added.push(option);
            }
        }
        Ok((field, added))
    }

    pub(crate) fn write_create_tickets(
        &mut self,
        area: &AreaId,
        assign: &Assign,
        id: Option<&PageId>,
    ) -> Result<Written, Error> {
        let all = &mut Written::default();
        let create = Mutation::CreatePage {
            area: area.clone(),
            parent: None,
            title: "Ticket board".into(),
            id: id.cloned(),
        };
        let Some(Created::Page(page)) = self.write_part(all, &create)? else {
            return Err(Error::NotFound);
        };
        let (epics, _) = self.new_table(all, area, "Epics", "Name")?;
        self.new_select(all, &epics, "Status", &EPIC_STATUS)?;
        self.new_field(all, &epics, "Due", FieldKind::Date)?;

        let (block, title) = self.new_table(all, area, "Tickets", "Title")?;
        let (status, states) = self.new_select(all, &block, "Status", &STATUS)?;
        let (priority, levels) = self.new_select(all, &block, "Priority", &PRIORITY)?;
        let epic = self.new_field(all, &block, "Epic", FieldKind::Link)?;
        let link = Mutation::SetFieldLink {
            block: block.clone(),
            field: epic.clone(),
            table: Some(epics),
        };
        self.write_part(all, &link)?;
        let due = self.new_field(all, &block, "Due", FieldKind::Date)?;
        let agent = self.new_field(all, &block, "Agent", FieldKind::Agent)?;
        let button = self.new_field(all, &block, "Assign", FieldKind::Button)?;
        for (text, state, level) in [
            ("Your first ticket", &states[1], &levels[1]),
            ("An idea for later", &states[0], &levels[2]),
        ] {
            let add = Mutation::AddRow {
                block: block.clone(),
                place: Place::Last,
                cells: vec![
                    (title.clone(), Cell::Text(text.into())),
                    (status.clone(), Cell::Select(state.clone())),
                    (priority.clone(), Cell::Select(level.clone())),
                ],
            };
            self.write_part(all, &add)?;
        }

        let show = Mutation::AddTableView {
            page: page.clone(),
            after: None,
            table: block.clone(),
            title: "Tickets".into(),
            tabs: vec![
                TabSetup {
                    group: Some(status.clone()),
                    cards: Some(vec![priority, epic, agent, button.clone()]),
                    ..TabSetup::of(Layout::Board)
                },
                TabSetup::of(Layout::Table),
                TabSetup {
                    date: Some(due),
                    ..TabSetup::of(Layout::Calendar)
                },
            ],
        };
        self.write_part(all, &show)?;

        let task = format!(
            "Fix what {{{title}}} describes. Run the tests. When they pass, set {{{status}}} to \
             In review."
        );
        let automation = Mutation::CreateAutomation {
            setup: Box::new(AutomationSetup {
                name: "Assign a ticket".into(),
                trigger: Some(Trigger::Clicked(block, button)),
                conditions: Vec::new(),
                steps: vec![
                    Step::Assign(Box::new(Assign {
                        task,
                        ..assign.clone()
                    })),
                    Step::Set {
                        field: status,
                        value: Cell::Select(states[2].clone()),
                    },
                ],
            }),
        };
        self.write_part(all, &automation)?;
        let mut written = std::mem::take(all);
        written.created = Some(Created::Page(page));
        Ok(written)
    }
}
