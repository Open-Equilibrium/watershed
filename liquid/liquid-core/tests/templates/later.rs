use std::collections::{HashMap, HashSet, VecDeque};

use super::*;
use liquid_core::{AutomationSetup, CellInput, Permission, Step};

const APP: &str = r#"import { app, query, table, text, connection } from "liquid:app";

const habits = table("Habits", { name: text() });

export default app({
  tables: { habits },
  connections: { tickets: connection() },
  queries: { count: query((db) => db.table("tickets").list().length) },
  actions: {},
});
"#;

fn ids(text: &str) -> Vec<String> {
    text.split(|letter: char| !letter.is_ascii_hexdigit())
        .filter(|run| run.len() == 32)
        .map(str::to_owned)
        .collect()
}

#[derive(Default)]
struct Told {
    text: String,
    numbers: HashMap<String, String>,
    next: VecDeque<String>,
}

impl Told {
    fn add(&mut self, known: &HashSet<String>, piece: &str) {
        let mut piece = piece.to_owned();
        for id in ids(&piece) {
            if known.contains(&id) {
                continue;
            }
            let number = format!("#{}", self.numbers.len());
            let number = self.numbers.entry(id.clone()).or_insert_with(|| {
                self.next.push_back(id.clone());
                number
            });
            piece = piece.replace(&id, number);
        }
        self.text.push_str(&piece);
        self.text.push('\n');
    }
}

struct World {
    b: Board,
    people: BlockId,
    app: BlockId,
}

impl World {
    fn new() -> Self {
        let (mut w, area, page) = app_workspace();
        let mut b = Board::on(w, area, page);
        let (area, page) = (b.area.clone(), b.page.clone());
        let (tickets, epics) = (b.tickets.clone(), b.epics.clone());
        w = b.w;
        let (app, _) = create_app(&mut w, &page, APP);
        let bind = BindAppConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "tickets".into(),
            table: tickets.clone(),
        };
        apply(&mut w, bind).unwrap();
        let habits = table_id(&mut w, "Habits");
        let people = table_in_area(&mut w, &area, "People");
        let mut link = |from: &BlockId, name: &str, to: &BlockId| {
            let made = field(&mut w, from, name, Kind::Link);
            let set = SetFieldLink {
                block: from.clone(),
                field: made.clone(),
                table: Some(to.clone()),
            };
            apply(&mut w, set).unwrap();
            made
        };
        let first = link(&epics, "First ticket", &tickets);
        link(&epics, "Lead", &people);
        let works = link(&people, "Works on", &tickets);
        link(&people, "Habit", &habits);
        let ticket = w.rows(&tickets, &all()).unwrap().rows[0].id.clone();
        let person = row(&mut w, &people);
        let linked = || Cell::Links(vec![ticket.clone()]);
        set_cell(&mut w, &people, &person, &works, linked());
        set_cell(&mut w, &epics, &b.first_epic, &first, linked());
        let about = w.row_page(&tickets, &ticket).unwrap();
        show(&mut w, &about, &epics);
        show(&mut w, &about, &tickets);
        let counted = ChartSource::Table(people.clone());
        let counted = common::chart(&mut w, &about, counted, ChartValue::Count);
        let met = w.row_page(&people, &person).unwrap();
        for page in [&page, &met] {
            link_to(&mut w, page, &about);
        }
        let last = w.views(&page, 0, usize::MAX).unwrap().pop();
        let over = AddTableView {
            page: page.clone(),
            after: last.map(|view| view.id),
            table: people.clone(),
            title: "All three".into(),
            tabs: Vec::new(),
        };
        let (_, view) = block(&mut w, over);
        for tables in [
            vec![people.clone(), epics.clone(), tickets.clone()],
            vec![people.clone(), tickets.clone()],
        ] {
            let choose = SetViewTables {
                page: page.clone(),
                view: view.clone(),
                tables,
            };
            apply(&mut w, choose).unwrap();
        }
        let views = w.views(&page, 0, usize::MAX).unwrap();
        let chart = views.into_iter().find(|view| view.kind == BlockKind::Chart);
        let chart = chart.unwrap().block;
        let formulas = [
            format!("COUNTA({{{tickets}.{}}})", b.title),
            format!("SUM({{{page}.{chart}}})"),
            format!("SUM({{{about}.{counted}}})"),
        ];
        for (at, formula) in formulas.into_iter().enumerate() {
            let made = field(&mut w, &epics, &format!("Formula {at}"), Kind::Formula);
            let set = SetFieldFormula {
                block: epics.clone(),
                field: made,
                formula,
            };
            apply(&mut w, set).unwrap();
        }
        let report = common::page(&mut w, &area, "Report");
        let report = page_of(created(
            &mut w,
            DuplicatePage {
                id: None,
                page: report,
                template: true,
                with: Copied::default(),
            },
        ));
        let add = |table: &BlockId, cells| Step::AddRow {
            table: table.clone(),
            cells,
        };
        let to_epic = vec![(
            b.epic.clone(),
            CellInput::Value(Cell::Links(vec![b.first_epic.clone()])),
        )];
        let automations = [
            ("tickets alone", &tickets, add(&tickets, Vec::new())),
            ("both", &tickets, add(&epics, Vec::new())),
            ("people link an epic", &people, add(&tickets, to_epic)),
            (
                "epics make a page",
                &epics,
                Step::CreatePage {
                    template: report,
                    area: area.clone(),
                    parent: Some(page.clone()),
                    title: None,
                    row: false,
                },
            ),
        ];
        for (name, table, step) in automations {
            let setup = AutomationSetup {
                name: name.into(),
                trigger: Some(Trigger::RowAdded(table.clone())),
                conditions: Vec::new(),
                steps: vec![step.into()],
                outside: false,
            };
            let setup = Box::new(setup);
            created(&mut w, CreateAutomation { setup });
        }
        b.w = w;
        Self { b, people, app }
    }

    fn block(&mut self, page: &PageId, kind: &BlockKind, block: &BlockId) -> String {
        let w = &mut self.b.w;
        match kind {
            BlockKind::Section => format!("{:?}", w.section(page, block).unwrap()),
            BlockKind::Chart => format!("{:?}", w.chart(page, block).unwrap().unwrap().setup),
            BlockKind::Calculation => format!("{:?}", w.calculation(page, block).unwrap()),
            BlockKind::App => format!("{:?}", w.app(page, block).unwrap().connections),
            _ => String::new(),
        }
    }

    fn tell_page(&mut self, told: &mut Told, page: &PageId, known: &HashSet<String>) {
        told.add(known, page.as_str());
        for view in self.b.w.views(page, 0, usize::MAX).unwrap() {
            let content = self.block(page, &view.kind, &view.block);
            let tabs: Vec<_> = view.tabs.iter().map(|tab| &tab.setup).collect();
            let (kind, title, block) = (&view.kind, &view.title, &view.block);
            told.add(known, &format!("{kind:?} {title} {block} {tabs:?}"));
            told.add(known, &format!("{:?}", view.tables()));
            if view.joined.is_some() {
                let w = &mut self.b.w;
                let shown = w.joined_tables(&Permission::Owner, page, &view.id).unwrap();
                for column in shown.columns {
                    let of = column.members.iter().map(|member| &member.table);
                    let of: Vec<_> = of.collect();
                    told.add(
                        known,
                        &format!("{} {of:?} {}", column.field.name, column.shown),
                    );
                }
            }
            told.add(known, &content);
        }
    }

    fn told(&mut self, template: &PageId, known: &HashSet<String>) -> String {
        let mut told = Told::default();
        let mut pages = vec![template.clone()];
        while let Some(page) = pages.pop() {
            self.tell_page(&mut told, &page, known);
            pages.extend(self.b.children(&page).into_iter().map(|(page, _)| page));
        }
        let mut automations = self.b.w.automations().unwrap();
        automations.retain(|automation| automation.template.as_ref() == Some(template));
        automations.sort_by(|a, b| a.setup.name.cmp(&b.setup.name));
        for automation in automations {
            told.add(known, &format!("{:?} {}", automation.setup, automation.on));
        }
        while let Some(id) = told.next.pop_front() {
            let table = BlockId::parse(&id).unwrap();
            if let Some(database) = self.b.w.database(&table).unwrap() {
                told.add(
                    known,
                    &format!("{table} {} {:?}", database.name, database.fields),
                );
                for row in self.b.w.rows(&table, &all()).unwrap().rows {
                    let cells: Vec<_> = database.fields.iter().map(|f| row.cell(&f.id)).collect();
                    told.add(known, &format!("{} {cells:?}", row.id));
                    if row.page {
                        let page = self.b.w.row_page(&table, &row.id).unwrap();
                        self.tell_page(&mut told, &page, known);
                    }
                }
            }
        }
        let apps = self.b.w.apps().unwrap().into_iter();
        let apps = apps.filter(|app| {
            known.contains(app.id.as_str()) || told.numbers.contains_key(app.id.as_str())
        });
        let mut apps: Vec<_> = apps.collect();
        apps.sort_by_key(|app| told.numbers.get(app.id.as_str()).cloned());
        for app in apps {
            told.add(known, &format!("{} {} {}", app.id, app.name, app.page));
        }
        let preview = self.b.w.template_preview(template).unwrap();
        let mut tables: Vec<_> = preview.tables.into_iter().map(|own| own.name).collect();
        tables.sort();
        told.add(known, &format!("{tables:?}"));
        told.text
    }

    fn known(&mut self) -> HashSet<String> {
        let page = self.b.page.clone();
        let mut known: HashSet<String> = HashSet::new();
        let mut pages = vec![page, self.b.guide.clone()];
        for table in self.b.w.tables().unwrap() {
            pages.extend(self.b.w.written_row_pages(&table.id).unwrap());
            known.insert(table.id.to_string());
            let database = self.b.w.database(&table.id).unwrap();
            known.extend(ids(&format!("{database:?}")));
            let rows = self.b.w.rows(&table.id, &all()).unwrap().rows;
            known.extend(rows.into_iter().map(|row| row.id.to_string()));
        }
        for page in pages {
            known.insert(page.to_string());
            for view in self.b.w.views(&page, 0, usize::MAX).unwrap() {
                known.insert(view.block.to_string());
                known.extend(ids(&self.block(&page, &view.kind, &view.block)));
            }
        }
        for automation in self.b.w.automations().unwrap() {
            known.extend(ids(&format!("{:?}", automation.setup)));
        }
        known.insert(self.b.area.to_string());
        known
    }

    fn part(&self, at: usize, rows: bool) -> Copied {
        let tables = [&self.b.tickets, &self.b.epics, &self.people];
        match tables.get(at) {
            Some(table) => copied(&[(table, rows)], false),
            None => Copied {
                apps: copied(&[(&self.app, rows)], false).tables,
                ..Copied::default()
            },
        }
    }

    fn change(&mut self, template: &PageId, with: Copied) -> Applied {
        let page = template.clone();
        apply(&mut self.b.w, SetTemplateTables { page, with }).unwrap()
    }
}

fn joined(parts: Vec<Copied>, pages: bool) -> Copied {
    let mut whole = Copied {
        pages,
        ..Copied::default()
    };
    for part in parts {
        whole.tables.extend(part.tables);
        whole.apps.extend(part.apps);
    }
    whole
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005) + 1;
        (self.0 >> 33) as usize % end
    }
}

#[test]
fn choosing_copies_later_gives_what_choosing_them_at_once_gives() {
    let mut world = World::new();
    let known = world.known();
    let mut dice = Dice(7);
    for round in 0..12 {
        let mut chosen = Vec::new();
        for part in 0..4 {
            match dice.below(4) {
                0 => {}
                rows => chosen.push((part, rows > 1)),
            }
        }
        let parts = |world: &World, chosen: &[(usize, bool)]| {
            let part = |(at, rows): &(usize, bool)| world.part(*at, *rows);
            chosen.iter().map(part).collect::<Vec<_>>()
        };
        let at_once = joined(parts(&world, &chosen), true);
        let at_once = world.b.save(at_once);
        for at in (1..chosen.len()).rev() {
            chosen.swap(at, dice.below(at + 1));
        }
        let first = dice.below(chosen.len() + 1);
        let start = joined(parts(&world, &chosen[..first]), true);
        let later = world.b.save(start);
        let mut rest = &chosen[first..];
        while !rest.is_empty() {
            let (now, then) = rest.split_at(1 + dice.below(rest.len()));
            let before = world.told(&later, &known);
            let with = joined(parts(&world, now), false);
            let changed = world.change(&later, with.clone());
            if round % 4 == 0 {
                world.b.w.revert(&owner(), &[changed.action]).unwrap();
                assert_eq!(world.told(&later, &known), before, "undo of {now:?}");
                world.change(&later, with);
            }
            rest = then;
        }
        let expected = world.told(&at_once, &known);
        let got = world.told(&later, &known);
        assert_eq!(got, expected, "{chosen:?}, the first {first} at once");
        for page in [at_once, later] {
            apply(&mut world.b.w, DeletePage { page }).unwrap();
        }
    }
}

#[test]
fn links_to_rows_a_template_in_a_template_leaves_out_are_left_out_too() {
    let mut world = World::new();
    let template = world.b.save(world.part(0, true));
    let (epics, area) = (world.b.epics.clone(), world.b.area.clone());
    let own = world.b.shown(&template, BlockKind::Database);
    let create = CreatePage {
        table: None,
        id: None,
        area,
        parent: Some(template),
        title: "Part".into(),
    };
    let part = page_of(created(&mut world.b.w, create));
    for table in [&own, &epics] {
        let show = AddTableView {
            page: part.clone(),
            after: None,
            table: table.clone(),
            title: String::new(),
            tabs: Vec::new(),
        };
        apply(&mut world.b.w, show).unwrap();
    }
    let fields = world.b.w.database(&epics).unwrap().unwrap().fields;
    let first = fields
        .into_iter()
        .find(|field| field.name == "First ticket");
    let first = first.unwrap().id;
    for (rows, left) in [(true, 1), (false, 0)] {
        let save = DuplicatePage {
            id: None,
            page: part.clone(),
            template: true,
            with: copied(&[(&own, rows), (&epics, true)], false),
        };
        let nested = page_of(created(&mut world.b.w, save));
        let views = world.b.w.views(&nested, 0, usize::MAX).unwrap();
        let mut copies = views.into_iter().map(|view| view.block);
        let epics =
            copies.find(|table| world.b.w.database(table).unwrap().unwrap().name == "Epics");
        let cells = world.b.cells(&epics.unwrap(), &first);
        let linked = cells.iter().filter(|cell| matches!(cell, Cell::Links(_)));
        assert_eq!(linked.count(), left, "{cells:?}");
    }
}

#[test]
fn what_the_template_changed_stays_when_another_table_joins_it() {
    let mut world = World::new();
    let start = joined(vec![world.part(0, true), world.part(3, true)], true);
    let template = world.b.save(start);
    let own = world.b.shown(&template, BlockKind::Database);
    let title = world.b.title.clone();
    let row = common::row(&mut world.b.w, &own);
    let text = Cell::Text("Only in the template".into());
    set_cell(&mut world.b.w, &own, &row, &title, text.clone());
    apply(
        &mut world.b.w,
        ProtectTable {
            table: own,
            roles: Vec::new(),
        },
    )
    .unwrap();
    let with = world.part(1, true);
    world.change(&template, with.clone());
    let own = world.b.shown(&template, BlockKind::Database);
    assert!(world.b.cells(&own, &title).contains(&text));
    let epics = world.b.linked(&own).unwrap();
    assert_ne!(epics, world.b.epics);
    let entries = world.b.w.every_table().unwrap();
    let guarded: Vec<_> = entries
        .iter()
        .filter(|entry| entry.protected && entry.template.is_some())
        .map(|entry| entry.id.clone())
        .collect();
    assert_eq!(guarded, std::slice::from_ref(&own), "it stays protected");
    let again = SetTemplateTables {
        page: template.clone(),
        with: copied(&[(&own, true)], false),
    };
    assert_eq!(apply(&mut world.b.w, again).unwrap_err(), Error::NotAllowed);
}

#[test]
fn what_leads_to_a_row_of_the_template_still_does_when_another_table_joins_it() {
    let mut world = World::new();
    let template = world.b.save(world.part(0, true));
    let own = world.b.shown(&template, BlockKind::Database);
    let ticket = world.b.w.rows(&own, &all()).unwrap().rows[0].id.clone();
    let row = world.b.w.row_page(&own, &ticket).unwrap();
    let page = world.b.page.clone();
    link_to(&mut world.b.w, &page, &row);
    let step = Step::CreatePage {
        row: false,
        title: None,
        template: template.clone(),
        area: world.b.area.clone(),
        parent: Some(row),
    };
    let setup = Box::new(AutomationSetup {
        name: "Begin".into(),
        trigger: Some(Trigger::RowAdded(world.people.clone())),
        conditions: Vec::new(),
        steps: vec![step.into()],
        outside: false,
    });
    apply(&mut world.b.w, CreateAutomation { setup }).unwrap();

    let with = world.part(1, true);
    world.change(&template, with);
    let own = world.b.shown(&template, BlockKind::Database);
    let row = world.b.w.row_page(&own, &ticket).unwrap();
    assert!(world.b.links(&page).contains(&row.to_string()));
    let automations = world.b.w.automations().unwrap();
    let begin = automations.iter().find(|kept| kept.setup.name == "Begin");
    let Step::CreatePage { parent, .. } = &begin.unwrap().setup.steps[0].act else {
        panic!("a step that makes a Page");
    };
    assert_eq!(parent.as_ref(), Some(&row));
}
