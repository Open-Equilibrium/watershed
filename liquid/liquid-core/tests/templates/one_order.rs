use super::brought_templates::page;
use super::*;
use automerge::AutoCommit;
use liquid_core::{
    AutomationSetup, Document, JoinedRow, MemoryStore, Permission, Place, Step, Store, TabId,
    TabSetup, ViewRow, Write,
};

type Orders = Vec<(&'static str, Vec<String>)>;

struct Sheet {
    area: AreaId,
    page: PageId,
    view: ViewId,
    table: BlockId,
    title: FieldId,
    status: FieldId,
    sums: BlockId,
}

impl Sheet {
    fn of(b: &mut Board, page: &PageId) -> Self {
        let views = b.w.views(page, 0, usize::MAX).unwrap();
        let shown = |kind| views.iter().find(|view| view.kind == kind).unwrap();
        Self {
            area: b.area.clone(),
            page: page.clone(),
            view: shown(BlockKind::Database).id.clone(),
            table: shown(BlockKind::Database).block.clone(),
            title: b.title.clone(),
            status: b.status.clone(),
            sums: shown(BlockKind::Calculation).block.clone(),
        }
    }

    fn views(&self, w: &mut Workspace) -> Vec<ViewId> {
        let views = w.views(&self.page, 0, usize::MAX).unwrap();
        views.into_iter().map(|view| view.id).collect()
    }

    fn tabs(&self, w: &mut Workspace) -> Vec<(TabId, String)> {
        let view = w.view(&self.page, &self.view).unwrap().unwrap();
        let tabs = view.tabs.into_iter();
        tabs.map(|tab| (tab.id, tab.setup.name)).collect()
    }

    fn lines(&self, w: &mut Workspace) -> Vec<(LineId, String)> {
        let lines = w.calculation(&self.page, &self.sums).unwrap().unwrap();
        let lines = lines.lines.into_iter();
        lines.map(|line| (line.id, line.label)).collect()
    }

    fn below(&self, w: &mut Workspace) -> Vec<(PageId, String)> {
        let pages = w.pages(&self.area).unwrap().into_iter();
        let below = pages.filter(|entry| entry.parent.as_ref() == Some(&self.page));
        below.map(|entry| (entry.id, entry.title)).collect()
    }

    fn row(&self, w: &mut Workspace, place: Place<RowId>, name: &str) {
        let add = AddRow {
            block: self.table.clone(),
            place,
            cells: vec![(self.title.clone(), Cell::Text(name.into()))],
        };
        apply(w, add).unwrap();
    }

    fn field(&self, w: &mut Workspace, place: Place<FieldId>, name: &str) {
        let add = AddField {
            block: self.table.clone(),
            place,
            name: name.into(),
            kind: Kind::Text,
        };
        apply(w, add).unwrap();
    }

    fn tab(&self, w: &mut Workspace, after: &TabId, name: &str) {
        let setup = TabSetup {
            name: name.into(),
            ..TabSetup::of(Layout::Table)
        };
        let add = AddTab {
            page: self.page.clone(),
            view: self.view.clone(),
            after: Some(after.clone()),
            setup: Box::new(setup),
        };
        apply(w, add).unwrap();
    }

    fn line(&self, w: &mut Workspace, after: &LineId, name: &str) {
        let line = LineSetup {
            label: name.into(),
            ..LineSetup::default()
        };
        let add = AddLine {
            page: self.page.clone(),
            block: self.sums.clone(),
            after: Some(after.clone()),
            line,
        };
        apply(w, add).unwrap();
    }

    fn grow(&self, w: &mut Workspace, name: &str) -> Vec<PageId> {
        let (view, tab) = (self.views(w).pop(), self.tabs(w).pop().unwrap().0);
        let line = self.lines(w).pop().unwrap().0;
        section(w, &self.page, view.as_ref(), name);
        self.row(w, Place::Last, name);
        self.field(w, Place::Last, name);
        option(w, &self.table, &self.status, name);
        self.tab(w, &tab, name);
        self.line(w, &line, name);
        let setup = Box::new(AutomationSetup {
            outside: false,
            name: name.into(),
            trigger: Some(Trigger::RowAdded(self.table.clone())),
            conditions: Vec::new(),
            steps: vec![
                Step::AddRow {
                    table: self.table.clone(),
                    cells: Vec::new(),
                }
                .into(),
            ],
        });
        let Created::Automation(automation) = created(w, CreateAutomation { setup }) else {
            panic!("an Automation")
        };
        let on = false;
        let _ = apply(w, SetAutomationOn { automation, on });
        vec![page(w, &self.area, Some(&self.page), name)]
    }

    fn fill_gaps(&self, w: &mut Workspace) {
        for (at, view) in self.views(w).iter().enumerate() {
            section(w, &self.page, Some(view), &format!("gap {at}"));
        }
        let rows = w.rows(&self.table, &all()).unwrap().rows;
        for (at, row) in rows.into_iter().enumerate() {
            self.row(w, Place::After(row.id), &format!("gap {at}"));
        }
        let fields = w.database(&self.table).unwrap().unwrap().fields;
        for (at, field) in fields.into_iter().enumerate() {
            self.field(w, Place::After(field.id), &format!("gap {at}"));
        }
        for (at, (tab, _)) in self.tabs(w).iter().enumerate() {
            self.tab(w, tab, &format!("gap {at}"));
        }
        for (at, (line, _)) in self.lines(w).iter().enumerate() {
            self.line(w, line, &format!("gap {at}"));
        }
        let mut below = self.below(w);
        below.pop();
        for (at, (below, _)) in below.into_iter().enumerate() {
            let gap = page(w, &self.area, Some(&self.page), &format!("gap {at}"));
            let to = MovePage {
                page: gap,
                parent: Some(self.page.clone()),
                place: Place::After(below),
            };
            apply(w, to).unwrap();
        }
    }

    fn orders(&self, w: &mut Workspace) -> Orders {
        let database = w.database(&self.table).unwrap().unwrap();
        let rows = w.rows(&self.table, &all()).unwrap().rows;
        let options = database.fields.iter().flat_map(|field| &field.options);
        let automations = w.automations().unwrap().into_iter();
        let own = automations
            .filter(|known| known.setup.trigger.as_ref().map(Trigger::table) == Some(&self.table));
        vec![
            ("texts", texts(w, &self.page).concat()),
            ("tabs", self.tabs(w).into_iter().map(|tab| tab.1).collect()),
            (
                "lines",
                self.lines(w).into_iter().map(|line| line.1).collect(),
            ),
            (
                "Pages",
                self.below(w).into_iter().map(|page| page.1).collect(),
            ),
            (
                "rows",
                rows.iter()
                    .map(|row| format!("{:?}", row.cell(&self.title)))
                    .collect(),
            ),
            (
                "fields",
                database.fields.iter().map(|f| f.name.clone()).collect(),
            ),
            (
                "options",
                options.map(|option| option.name.clone()).collect(),
            ),
            ("Automations", own.map(|known| known.setup.name).collect()),
        ]
    }
}

fn joined(one: Workspace, other: Workspace, documents: &[Document]) -> Workspace {
    let [mut store, mut others] = [one.into_store(), other.into_store()];
    let read = |store: &mut MemoryStore, document: &Document| {
        AutoCommit::load(&store.chunks(document).unwrap().concat()).unwrap()
    };
    for document in documents {
        let mut doc = read(&mut store, document);
        doc.merge(&mut read(&mut others, document)).unwrap();
        let replace = Write::Replace {
            document: document.clone(),
            snapshot: doc.save(),
        };
        store.migrate(&[replace]).unwrap();
    }
    Workspace::open(store).unwrap()
}

#[test]
fn what_two_devices_put_at_one_place_keeps_its_order_in_a_template_and_its_pages() {
    for in_template in [false, true] {
        let mut b = Board::new();
        let source = match in_template {
            true => b.filled(),
            false => b.page.clone(),
        };
        let sheet = Sheet::of(&mut b, &source);
        let store = b.w.into_store();
        let mut devices = [store.clone(), store].map(|store| Workspace::open(store).unwrap());
        let mut documents = vec![
            Document::Workspace,
            Document::Area(b.area.clone()),
            Document::Page(source.clone()),
            Document::Table(sheet.table.clone()),
        ];
        for (device, w) in devices.iter_mut().enumerate() {
            for round in 0..3 {
                let below = sheet.grow(w, &format!("device {device}, {round}"));
                documents.extend(below.into_iter().map(Document::Page));
            }
        }
        let [one, other] = devices;
        b.w = joined(one, other, &documents);
        sheet.fill_gaps(&mut b.w);
        sheet.fill_gaps(&mut b.w);

        let mut expected = sheet.orders(&mut b.w);
        assert!(expected.iter().all(|(_, names)| names.len() >= 6));
        let template = match in_template {
            true => doubled(&mut b.w, &source),
            false => as_template(&mut b.w, &source),
        };
        if !in_template {
            let rows = expected.iter_mut().find(|(kind, _)| *kind == "rows");
            let counted = std::mem::take(&mut rows.unwrap().1).len();
            let mut kinds = expected.iter_mut();
            let sums = &mut kinds.find(|(kind, _)| *kind == "texts").unwrap().1[0];
            *sums = sums.replace(&format!(": {counted}"), ": 0");
        }
        let made = b.from(&template);
        for page in [template, made] {
            let copy = Sheet::of(&mut b, &page);
            assert_ne!(copy.table, sheet.table);
            assert_eq!(copy.orders(&mut b.w), expected, "{in_template}");
        }
    }
}

fn shown_together(b: &mut Board, page: &PageId) -> Vec<String> {
    let views = b.w.views(page, 0, usize::MAX).unwrap();
    let view = &views[0].id;
    let read = b.w.joined_rows(&Permission::Owner, page, view, &all());
    let rows = read.unwrap().rows;
    let name = |row: &JoinedRow| format!("{:?}", row.row.cell(&b.title));
    rows.iter().map(name).collect()
}

#[test]
fn rows_two_devices_put_at_one_place_among_several_tables_keep_their_order_in_a_template() {
    let mut b = Board::new();
    let area = b.area.clone();
    let draft = page(&mut b.w, &area, None, "Both");
    let board = as_template(&mut b.w, &draft);
    let (tickets, view) = table(&mut b.w, &board, "Tickets");
    let title = b.w.database(&tickets).unwrap().unwrap().fields[0]
        .id
        .clone();
    b.title.clone_from(&title);
    let rows: Vec<RowId> = (0..7).map(|_| common::row(&mut b.w, &tickets)).collect();
    let twin = DuplicateTable {
        page: board.clone(),
        after: Some(view.clone()),
        table: tickets.clone(),
        name: "Twin".into(),
        tabs: Vec::new(),
        id: None,
    };
    let (twin, second) = block(&mut b.w, twin);
    for (at, row) in rows.iter().enumerate() {
        for (table, name) in [(&tickets, "ticket"), (&twin, "twin")] {
            let name = Cell::Text(format!("{name} {at}"));
            set_cell(&mut b.w, table, row, &title, name);
        }
    }
    let remove = RemoveView {
        page: board.clone(),
        view: second,
    };
    apply(&mut b.w, remove).unwrap();
    let join = SetViewTables {
        page: board.clone(),
        view: view.clone(),
        tables: vec![tickets.clone(), twin.clone()],
    };
    apply(&mut b.w, join).unwrap();
    let put = |w: &mut Workspace, table: &BlockId, row: &RowId, after: (&BlockId, &RowId)| {
        let after = ViewRow {
            table: after.0.clone(),
            row: after.1.clone(),
        };
        let moved = MoveViewRow {
            page: board.clone(),
            view: view.clone(),
            block: table.clone(),
            row: row.clone(),
            place: Place::After(after),
            group: None,
            from: None,
            sub: None,
        };
        apply(w, moved).unwrap();
    };
    let store = b.w.into_store();
    let mut devices = [store.clone(), store].map(|store| Workspace::open(store).unwrap());
    for (w, table) in devices.iter_mut().zip([&tickets, &twin]) {
        for row in &rows[1..5] {
            put(w, table, row, (&tickets, &rows[0]));
        }
    }
    let [one, other] = devices;
    b.w = joined(one, other, &[Document::Page(board.clone())]);
    put(&mut b.w, &tickets, &rows[5], (&tickets, &rows[1]));
    put(&mut b.w, &tickets, &rows[6], (&twin, &rows[1]));
    put(&mut b.w, &twin, &rows[5], (&tickets, &rows[2]));
    put(&mut b.w, &twin, &rows[6], (&twin, &rows[2]));

    let expected = shown_together(&mut b, &board);
    assert_eq!(expected.len(), 14);
    for _ in 0..4 {
        let template = doubled(&mut b.w, &board);
        let made = b.from(&template);
        for page in [template, made] {
            assert_eq!(shown_together(&mut b, &page), expected);
        }
    }
}
