mod shown;

use std::collections::{BTreeMap, HashSet};

use super::*;
use liquid_core::{
    ActionId, Answer, Answers, Asking, CellChange, CellFill, CellInput, CellRange, ChangeRows,
    Clipboard, Copied, CopiedPart, FieldMove, Fill, Filter, Match, Origin, OutsideState, PageId,
    Paste, PasteAnswer, PasteMisfit, PasteTarget, Pasted, RangeRow, RangeTable, Region, RowsDeed,
    RowsShown, Start, StartFor, Unsure, cells_for_table,
};

const STRANGER: &str = "STRANGER";

fn region() -> Region {
    Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    }
}

fn assigns(together: bool) -> Step {
    let mut to = thread_in(None, Template::CanEdit.id());
    if let Assignee::Thread(thread) = &mut to {
        (thread.together, thread.access) = (together, None);
    }
    Step::Assign(Box::new(Assign {
        host: HOST.into(),
        host_name: "This Mac".into(),
        to,
        task: "Fix it.".into(),
        field: None,
    }))
}

struct Desk {
    w: Workspace,
    area: AreaId,
    page: PageId,
    table: BlockId,
    title: FieldId,
    notes: FieldId,
    assign: FieldId,
    spread: FieldId,
}

impl Desk {
    fn new(together: bool, outside: bool) -> Self {
        let mut w = workspace();
        let area = area(&mut w, "Support");
        let page = page(&mut w, &area, "Desk");
        let (table, _) = super::table(&mut w, &page, "Tickets");
        let title = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let notes = field(&mut w, &table, "Notes", Kind::Text);
        let assign = field(&mut w, &table, "Assign", Kind::Button);
        let spread = field(&mut w, &table, "Spread", Kind::Button);
        let mut desk = Self {
            w,
            area,
            page,
            table,
            title,
            notes,
            assign,
            spread,
        };
        let mut steps = vec![assigns(together)];
        if outside {
            let urgent = field(&mut desk.w, &desk.table, "Urgent", Kind::Checkbox);
            let fill = Step::Fill(Box::new(Fill {
                read: vec![desk.title.clone()],
                fill: vec![urgent],
                instruction: String::new(),
                like: 0,
                unsure: Unsure::FillAll,
            }));
            steps.insert(0, fill);
        }
        let button = desk.assign.clone();
        desk.automation(&button, steps, outside);
        let button = desk.spread.clone();
        let step = desk.spreads("own");
        desk.automation(&button, vec![step], false);
        desk
    }

    fn automation(&mut self, button: &FieldId, steps: Vec<Step>, outside: bool) {
        let setup = AutomationSetup {
            name: "Triage".into(),
            trigger: Some(Trigger::Clicked(self.table.clone(), button.clone())),
            conditions: Vec::new(),
            steps: steps.into_iter().map(Into::into).collect(),
            outside,
        };
        let setup = Box::new(setup);
        let Created::Automation(automation) = created(&mut self.w, CreateAutomation { setup })
        else {
            panic!("an Automation")
        };
        let on = SetAutomationOn {
            automation,
            on: true,
        };
        let switched = apply(&mut self.w, on);
        assert!(matches!(switched, Ok(_) | Err(Error::NoChange)));
    }

    fn spreads(&self, onto: &str) -> Step {
        let copies = CellChange::Set(CellInput::Trigger(self.notes.clone()));
        Step::ChangeRows(Box::new(ChangeRows {
            table: self.table.clone(),
            filters: vec![Filter {
                field: self.title.clone(),
                matches: Match::Contains(onto.into()),
            }],
            cells: vec![(self.notes.clone(), copies)],
        }))
    }

    fn own(&mut self, title: &str) -> RowId {
        let (table, name) = (self.table.clone(), self.title.clone());
        let row = row(&mut self.w, &table);
        set_cell(&mut self.w, &table, &row, &name, Text(title.into()));
        row
    }

    fn write(&mut self, row: &RowId, notes: &str) {
        let (table, field) = (self.table.clone(), self.notes.clone());
        set_cell(&mut self.w, &table, row, &field, Text(notes.into()));
    }

    fn stranger(&mut self, title: &str) -> RowId {
        let cells = [
            (self.title.clone(), Text(title.into())),
            (self.notes.clone(), Text(format!("{STRANGER} {title}"))),
        ];
        let (row, _) = self.w.receive_row(&self.table, &cells).unwrap();
        let through = SetOutsideRow {
            block: self.table.clone(),
            row: row.clone(),
            state: OutsideState::LetThrough,
            left_out: Vec::new(),
        };
        apply(&mut self.w, through).unwrap();
        row
    }

    fn spread(&mut self, from: &RowId) -> Option<ActionId> {
        let (table, button) = (self.table.clone(), self.spread.clone());
        let ran = self.w.press(&owner(), &table, from, &button).ok()?;
        ran.into_iter().next()?.outcome.ok()?
    }

    fn press(&mut self, rows: &[RowId]) {
        let (table, button) = (self.table.clone(), self.assign.clone());
        press_rows(&mut self.w, &table, rows, &button);
        while let Some(asked) = self.w.asks().unwrap().pop() {
            let id = asked.id;
            self.w.confirm_asks(std::slice::from_ref(&id), &[]).unwrap();
            let Asking::Ask(question, _) = self.w.ask(&id).unwrap() else {
                continue;
            };
            let answer = Answer {
                percents: vec![90, 10],
                unsure: None,
            };
            self.w.answer(&id, question, &[answer]).unwrap();
        }
    }

    fn ready(&mut self, rows: &[RowId]) -> Vec<String> {
        self.press(rows);
        let ids: Vec<String> = rows.iter().map(|row| self.start(row).id).collect();
        self.w.confirm_starts(&ids, &[]).unwrap();
        ids
    }

    fn start(&mut self, row: &RowId) -> Start {
        let mut starts = self.w.starts().unwrap().into_iter();
        starts.find(|start| self::row_of(start) == *row).unwrap()
    }

    fn marked(&mut self, table: &BlockId) -> Vec<(bool, bool)> {
        let rows = self.w.rows(table, &all()).unwrap().rows.into_iter();
        let foreign = |cell: &Cell| matches!(cell, Text(text) if text.contains(STRANGER));
        rows.map(|row| {
            let holds = row.cells.iter().any(|(_, cell)| foreign(cell));
            (holds, row.outside.is_some())
        })
        .collect()
    }

    fn range(&self, rows: &[&RowId], fields: &[&FieldId]) -> CellRange {
        let rows = rows.iter().map(|row| RangeRow {
            table: 0,
            row: (*row).clone(),
        });
        CellRange {
            tables: vec![RangeTable {
                table: self.table.clone(),
                fields: fields.iter().map(|field| Some((*field).clone())).collect(),
            }],
            rows: rows.collect(),
        }
    }

    fn copy(&mut self, rows: &[&RowId]) -> Clipboard {
        let range = self.range(rows, &[&self.title, &self.notes]);
        self.w.copy_cells(&range, None, &region()).unwrap()
    }

    fn paste(&mut self, clipboard: Clipboard, target: PasteTarget) {
        let mut paste = Paste {
            clipboard,
            target,
            region: region(),
            answers: None,
        };
        let pasted = self.w.paste_cells(owner(), Origin::Ui, &paste).unwrap();
        if let Pasted::Asked {
            asked, questions, ..
        } = pasted
        {
            let answers = questions.iter().map(|_| PasteAnswer::AddRows).collect();
            paste.answers = Some(Answers { asked, answers });
            let pasted = self.w.paste_cells(owner(), Origin::Ui, &paste).unwrap();
            assert!(matches!(pasted, Pasted::Written(_)));
        }
    }

    fn onto(&self, rows: &[&RowId], height: usize) -> PasteTarget {
        PasteTarget {
            range: self.range(rows, &[&self.title, &self.notes]),
            height,
            width: 2,
            grows: true,
            fill: Vec::new(),
        }
    }

    fn fill(&mut self, from: &RowId, onto: &[&RowId], added: usize) {
        let range = self.range(onto, &[&self.notes]);
        let fill = CellFill {
            from: self.range(&[from], &[&self.notes]),
            onto: range.rows,
            added,
            up: false,
            repeat: false,
            values: Vec::new(),
        };
        let filled = self
            .w
            .fill_cells(owner(), Origin::Ui, &fill, &region(), None);
        assert!(matches!(filled, Ok(_) | Err(Error::NoChange)));
    }

    fn tables(&mut self) -> Vec<BlockId> {
        let listed = self.w.tables().unwrap().into_iter();
        listed.map(|table| table.id).collect()
    }
}

fn row_of(start: &Start) -> RowId {
    let StartFor::Row { row, .. } = &start.what else {
        panic!("a row")
    };
    row.clone()
}

#[test]
fn a_row_that_gets_text_from_outside_while_it_waits_leaves_the_group() {
    for allowed in [false, true] {
        for sent in [false, true] {
            let mut d = Desk::new(true, allowed);
            let rows = [d.own("own"), d.own("Second"), d.own("Third")];
            let from = d.stranger("Guest");
            let ids = d.ready(&rows);
            if sent {
                let order = d.w.start_order(&ids[1], None).unwrap().unwrap();
                assert_eq!(order.rows.len(), 3);
            }
            d.spread(&from).unwrap();
            if sent {
                assert!(!d.w.send_starts(&ids, "t1", None).unwrap());
            }
            let order = d.w.start_order(&ids[1], None).unwrap().unwrap();
            assert_eq!(order.rows.len(), 2);
            assert!(!order.message.contains(STRANGER));
            assert!(d.w.send_starts(&ids[1..], "t1", None).unwrap());
            d.w.accept_start(&ids[1], None, None).unwrap().unwrap();

            let alone = d.start(&rows[0]);
            assert_eq!((&alone.together, &alone.thread), (&None, &None));
            let waits = match allowed {
                true => StartState::Ready,
                false => StartState::Asked,
            };
            assert_eq!((alone.state, alone.outside), (waits, !allowed));
            if !allowed {
                assert!(d.w.start_order(&ids[0], None).unwrap().is_some());
                assert!(!d.w.send_start(&ids[0], "t2", None).unwrap());
                assert!(d.w.start_outside(&owner(), &ids[0]).unwrap());
            }
            let order = d.w.start_order(&ids[0], None).unwrap().unwrap();
            assert_eq!(order.rows.len(), 1);
            assert!(order.message.contains(STRANGER));
            assert!(d.w.send_start(&ids[0], "t2", None).unwrap());
        }
    }
}

#[test]
fn a_refused_group_that_is_tried_again_leaves_a_row_with_text_from_outside_behind() {
    let mut d = Desk::new(true, false);
    let rows = [d.own("own"), d.own("Second"), d.own("Third")];
    let from = d.stranger("Guest");
    let ids = d.ready(&rows);
    assert!(d.w.send_starts(&ids, "t1", None).unwrap());
    assert!(d.w.refuse_start(&ids[0], "no such project").unwrap());
    d.spread(&from).unwrap();
    assert!(d.w.retry_start(&ids[0]).unwrap());
    let alone = d.start(&rows[0]);
    assert_eq!(
        (alone.state, alone.thread, alone.together, alone.outside),
        (StartState::Asked, None, None, true)
    );
    for row in &rows[1..] {
        let start = d.start(row);
        assert_eq!(start.state, StartState::Ready);
        assert_eq!(start.thread.as_deref(), Some("t1"));
    }
    let order = d.w.start_order(&ids[1], None).unwrap().unwrap();
    assert_eq!(order.rows.len(), 2);
    assert!(!order.message.contains(STRANGER));
}

#[test]
fn a_row_with_a_thread_of_its_own_needs_its_start_too_once_it_has_text_from_outside() {
    let mut d = Desk::new(false, false);
    let row = d.own("own");
    let from = d.stranger("Guest");
    let ids = d.ready(std::slice::from_ref(&row));
    d.spread(&from).unwrap();
    assert!(d.w.start_order(&ids[0], None).unwrap().is_none());
    let waits = d.start(&row);
    assert_eq!((waits.state, waits.outside), (StartState::Asked, true));
    assert!(d.w.start_outside(&owner(), &ids[0]).unwrap());
    assert!(d.w.start_order(&ids[0], None).unwrap().is_some());
    assert!(d.w.send_start(&ids[0], "t1", None).unwrap());
}

type Copying = fn(&mut Desk, &RowId, &RowId);

#[test]
fn every_way_liquid_copies_the_values_of_a_row_keeps_its_mark() {
    let ways: [(&str, Copying); 14] = [
        ("paste below", |d, from, own| {
            let clipboard = d.copy(&[from, own]);
            let target = d.onto(&[], 1);
            d.paste(clipboard, target);
        }),
        ("paste onto a row", |d, from, own| {
            let clipboard = d.copy(&[from]);
            let target = d.onto(&[own], 1);
            d.paste(clipboard, target);
        }),
        ("paste with field names", |d, from, own| {
            let range = d.range(&[own, from], &[&d.title, &d.notes]);
            let names = ["Name".to_owned(), "Notes".to_owned()];
            let clipboard = d.w.copy_cells(&range, Some(&names), &region());
            let target = d.onto(&[], 1);
            d.paste(clipboard.unwrap(), target);
        }),
        ("paste names that become linked rows", |d, from, own| {
            let area = d.area.clone();
            let other = table_in_area(&mut d.w, &area, "Customers");
            let link = field(&mut d.w, &d.table, "Customer", Kind::Link);
            let to = SetFieldLink {
                block: d.table.clone(),
                field: link.clone(),
                table: Some(other),
            };
            apply(&mut d.w, to).unwrap();
            let range = d.range(&[from], &[&d.notes]);
            let clipboard = d.w.copy_cells(&range, None, &region()).unwrap();
            let target = PasteTarget {
                range: d.range(&[own], &[&link]),
                height: 1,
                width: 1,
                grows: true,
                fill: Vec::new(),
            };
            d.paste(clipboard, target);
        }),
        ("paste into a Page", |d, from, own| {
            let clipboard = d.copy(&[own, from]);
            let cells = cells_for_table(&clipboard).unwrap();
            let page = d.page.clone();
            d.w.paste_table(
                owner(),
                Origin::Ui,
                (&page, None),
                "Pasted",
                cells,
                &region(),
            )
            .unwrap();
        }),
        ("drag the fill handle", |d, from, own| {
            d.fill(from, &[own], 0);
        }),
        ("drag the fill handle below the Table", |d, from, own| {
            d.fill(from, &[own], 2);
        }),
        ("duplicate the Table", |d, _, _| {
            let copy = DuplicateTable {
                page: d.page.clone(),
                after: None,
                table: d.table.clone(),
                name: "Copy".into(),
                tabs: Vec::new(),
                id: None,
            };
            apply(&mut d.w, copy).unwrap();
        }),
        ("duplicate the Page", |d, _, _| {
            let copy = DuplicatePage {
                page: d.page.clone(),
                template: false,
                with: Copied {
                    pages: true,
                    tables: vec![CopiedPart {
                        part: d.table.clone(),
                        rows: true,
                    }],
                    apps: Vec::new(),
                },
                id: None,
            };
            apply(&mut d.w, copy).unwrap();
        }),
        ("use a template", |d, _, _| {
            let save = DuplicatePage {
                page: d.page.clone(),
                template: true,
                with: Copied {
                    pages: true,
                    tables: vec![CopiedPart {
                        part: d.table.clone(),
                        rows: true,
                    }],
                    apps: Vec::new(),
                },
                id: None,
            };
            let Created::Page(template) = created(&mut d.w, save) else {
                panic!("a template")
            };
            let from = CreatePageFrom {
                area: d.area.clone(),
                parent: None,
                template,
                title: None,
                id: None,
            };
            apply(&mut d.w, from).unwrap();
        }),
        ("move the row", |d, from, _| {
            let area = d.area.clone();
            let to = table_in_area(&mut d.w, &area, "Later");
            let deed = RowsDeed::Move {
                table: d.table.clone(),
                rows: vec![from.clone()],
                to,
                fields: vec![(d.notes.clone(), FieldMove::Add)],
                apart: false,
            };
            let shown = RowsShown {
                query: all(),
                groups: Vec::new(),
            };
            let agents = liquid_core::AgentsAnswer {
                ask_above: 5,
                agreed: None,
            };
            d.w.change_together(&owner(), Origin::Ui, deed, &shown, &agents)
                .unwrap();
        }),
        ("change rows", |d, from, _| {
            d.spread(from).unwrap();
        }),
        ("add a row", |d, from, _| {
            let button = field(&mut d.w, &d.table, "Pass on", Kind::Button);
            let step = Step::AddRow {
                table: d.table.clone(),
                cells: vec![(d.notes.clone(), CellInput::Trigger(d.notes.clone()))],
            };
            d.automation(&button, vec![step], false);
            let table = d.table.clone();
            d.w.press(&owner(), &table, from, &button).unwrap();
        }),
        ("restore the fields of a version", |d, from, own| {
            let page = d.w.row_page(&d.table, own).unwrap();
            let run = d.spread(from).unwrap();
            d.w.revert(&owner(), std::slice::from_ref(&run)).unwrap();
            d.w.restore_fields(&owner(), &page, &run).unwrap();
        }),
    ];
    for (way, copy) in ways {
        let mut d = Desk::new(true, false);
        let own = d.own("own");
        let from = d.stranger("Guest");
        let count = |d: &mut Desk| -> Vec<(bool, bool)> {
            let tables = d.tables();
            tables.iter().flat_map(|table| d.marked(table)).collect()
        };
        let before = count(&mut d);
        copy(&mut d, &from, &own);
        let after = count(&mut d);
        let held = |rows: &[(bool, bool)]| rows.iter().filter(|(holds, _)| *holds).count();
        let moved = usize::from(way == "move the row");
        assert!(held(&after) + moved > held(&before), "{way}: {after:?}");
        assert!(
            after
                .iter()
                .all(|(holds, marked)| marked == holds || *marked && way.contains("linked")),
            "{way}: {after:?}"
        );
    }
}

#[test]
fn revert_keeps_the_mark_while_text_from_outside_stays() {
    let left = |d: &mut Desk, row: &RowId| {
        let rows = d.w.rows(&d.table, &all()).unwrap().rows;
        let row = rows.into_iter().find(|known| known.id == *row).unwrap();
        let notes = row.cell(&d.notes).cloned().unwrap_or(Empty);
        (notes, row.outside.is_some())
    };
    let mut d = Desk::new(true, false);
    let own = d.own("own");
    let from = d.stranger("Guest");
    let run = d.spread(&from).unwrap();
    d.w.revert(&owner(), &[run]).unwrap();
    assert_eq!(left(&mut d, &own), (Empty, false), "nothing stays");

    let run = d.spread(&from).unwrap();
    d.write(&own, "STRANGER Guest, seen");
    d.w.revert(&owner(), &[run]).unwrap();
    let seen = Text("STRANGER Guest, seen".into());
    assert_eq!(left(&mut d, &own), (seen, true), "changed since");

    let own = d.own("own too");
    let run = d.spread(&from).unwrap();
    d.write(&own, "");
    d.w.revert(&owner(), &[run]).unwrap();
    assert!(d.w.undo(&owner()).is_ok());
    let (notes, marked) = left(&mut d, &own);
    assert!(marked || notes == Empty, "{notes:?}");
}

#[test]
fn reverting_one_of_two_runs_keeps_the_mark_for_the_other() {
    let mut d = Desk::new(true, false);
    let own = d.own("own");
    let (first, second) = (d.stranger("Guest"), d.stranger("Visitor"));
    let table = d.table.clone();
    let clipboard = {
        let range = d.range(&[&second], &[&d.notes]);
        d.w.copy_cells(&range, None, &region()).unwrap()
    };
    let run = d.spread(&first).unwrap();
    let target = PasteTarget {
        range: d.range(&[&own], &[&d.title]),
        height: 1,
        width: 1,
        grows: false,
        fill: Vec::new(),
    };
    d.paste(clipboard, target);
    let paste = d.w.history(None, 1).unwrap()[0].id.clone();
    d.w.revert(&owner(), &[run]).unwrap();
    assert!(
        d.marked(&table)
            .iter()
            .all(|(holds, marked)| holds == marked)
    );
    d.w.revert(&owner(), &[paste]).unwrap();
    let rows = d.w.rows(&table, &all()).unwrap().rows;
    let own = rows.iter().find(|row| row.id == own).unwrap();
    assert_eq!(own.cell(&d.title), Some(&Text("own".into())));
    assert_eq!(own.outside, None, "both copies were taken back");
}

#[test]
fn text_from_outside_names_no_new_option() {
    let mut d = Desk::new(true, false);
    let own = d.own("own");
    let from = d.stranger("Guest");
    let (table, notes) = (d.table.clone(), d.notes.clone());
    let kind = field(&mut d.w, &table, "Kind", Kind::Select);
    let paste = |d: &mut Desk| {
        let range = d.range(&[&from], &[&notes]);
        let paste = Paste {
            clipboard: d.w.copy_cells(&range, None, &region()).unwrap(),
            target: PasteTarget {
                range: d.range(&[&own], &[&kind]),
                height: 1,
                width: 1,
                grows: false,
                fill: Vec::new(),
            },
            region: region(),
            answers: None,
        };
        d.w.paste_cells(owner(), Origin::Ui, &paste).unwrap()
    };
    let Pasted::Asked { questions, .. } = paste(&mut d) else {
        panic!("a question")
    };
    assert_eq!(questions[0].problem, PasteMisfit::FromOutside);
    let known = option(&mut d.w, &table, &kind, &format!("{STRANGER} Guest"));
    assert!(matches!(paste(&mut d), Pasted::Written(_)));
    let rows = d.w.rows(&table, &all()).unwrap().rows;
    let row = rows.iter().find(|row| row.id == own).unwrap();
    assert_eq!(row.cell(&kind), Some(&Select(known)));
    assert!(row.outside.is_some());
}

#[test]
fn overwritten_text_from_outside_returns_with_its_mark_once_its_run_was_reverted_elsewhere() {
    let mut d = Desk::new(true, false);
    let own = d.own("own");
    let from = d.stranger("Guest");
    let run = d.spread(&from).unwrap();
    let mut other = d.other_device();
    d.write(&own, "mine");
    other.w.revert(&owner(), &[run]).unwrap();
    let table = Document::Table(d.table.clone());
    receive(&mut d.w, &mut other.w, &table);
    d.w.undo(&owner()).unwrap();
    let table = d.table.clone();
    assert_eq!(d.marked(&table), [(true, true), (true, true)]);
}

#[test]
fn text_shown_by_a_row_held_back_elsewhere_is_copied_with_its_mark() {
    let mut d = Desk::new(true, false);
    let own = d.own("own");
    let from = d.stranger("Guest");
    let mut other = d.other_device();
    d.w.undo(&owner()).unwrap();
    other.write(&from, STRANGER);
    let table = Document::Table(d.table.clone());
    receive(&mut d.w, &mut other.w, &table);
    d.fill(&from, &[&own], 0);
    let table = d.table.clone();
    assert_eq!(d.marked(&table), [(true, true), (true, true)]);
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) % sides as u64) as usize
    }
}

struct Model {
    d: Desk,
    about: FieldId,
    dice: Dice,
    allowed: bool,
    before: usize,
    written: usize,
    own: usize,
    threads: usize,
    pressed: HashSet<String>,
    said: Vec<&'static str>,
    seen: BTreeMap<&'static str, usize>,
}

impl Model {
    fn new(seed: u64) -> Self {
        let allowed = seed.is_multiple_of(3);
        let mut d = Desk::new(true, allowed);
        for at in 0..3 {
            d.own(&format!("own {at}"));
            d.own(&format!("Ticket {at}"));
        }
        let table = d.table.clone();
        let about = d.link(&table, "About", &table);
        let echo = format!("TEXTJOIN(\", \", TRUE, {{{about}}}.{{{}}})", d.notes);
        let echo = d.formula(&table, "Echo", echo);
        d.formula(&table, "Loud", format!("UPPER({{{echo}}})"));
        Self {
            about,
            before: d.w.history(None, 1_000).unwrap().len(),
            written: 0,
            d,
            dice: Dice(seed),
            allowed,
            own: 3,
            threads: 0,
            pressed: HashSet::new(),
            said: Vec::new(),
            seen: BTreeMap::new(),
        }
    }

    fn rows(&mut self) -> Vec<RowId> {
        let rows = self.d.w.rows(&self.d.table, &all()).unwrap().rows;
        let reached = |row: &liquid_core::Row| !row.outside.is_some_and(OutsideState::withheld);
        rows.into_iter().filter(reached).map(|row| row.id).collect()
    }

    fn some(&mut self, most: usize) -> Vec<RowId> {
        let mut rows = self.rows();
        let wanted = 1 + self.dice.roll(most);
        while rows.len() > wanted {
            rows.remove(self.dice.roll(rows.len()));
        }
        rows
    }

    fn notes(&mut self, row: &RowId) -> String {
        let rows = self.d.w.rows(&self.d.table, &all()).unwrap().rows;
        let row = rows.into_iter().find(|known| known.id == *row);
        match row.and_then(|row| row.cell(&self.d.notes).cloned()) {
            Some(Text(text)) => text,
            _ => String::new(),
        }
    }

    fn shows_foreign(&mut self, row: &RowId) -> bool {
        let rows = self.d.w.rows(&self.d.table, &all()).unwrap().rows;
        let known = rows.into_iter().find(|known| known.id == *row).unwrap();
        let mut computed = known.computed.iter();
        computed.any(|(_, value)| value.to_string().contains(STRANGER))
            || self.notes(row).contains(STRANGER)
    }

    fn any_start(&mut self, state: fn(&StartState) -> bool) -> Option<Start> {
        let mut starts = self.d.w.starts().unwrap();
        starts.retain(|start| state(&start.state));
        (!starts.is_empty()).then(|| {
            let at = self.dice.roll(starts.len());
            starts.swap_remove(at)
        })
    }

    fn told(&mut self, what: &'static str) {
        *self.seen.entry(what).or_default() += 1;
        self.said.push(what);
    }

    fn send(&mut self) {
        let Some(start) = self.any_start(|state| *state == StartState::Ready) else {
            return;
        };
        let Some(order) = self.d.w.start_order(&start.id, None).unwrap() else {
            return self.told("left the group while its message was built");
        };
        self.allowed_message(&order);
        if self.dice.roll(3) == 0 {
            let from = self.some(1).remove(0);
            self.d.spread(&from);
        }
        let ids: Vec<String> = order.rows.into_iter().map(|row| row.id).collect();
        if ids.is_empty() {
            return;
        }
        self.threads += 1;
        let thread = start.thread.unwrap_or(format!("t{}", self.threads));
        if !self
            .d
            .w
            .send_order(&ids, &thread, None, Some(&order.message))
            .unwrap()
        {
            return self.told("left the group while it was sent");
        }
        self.told(["sent one row", "sent rows together"][usize::from(ids.len() > 1)]);
        for start in self.d.w.starts().unwrap() {
            if ids.contains(&start.id) {
                let foreign = self.shows_foreign(&row_of(&start));
                let person = self.allowed || self.pressed.contains(&start.id);
                assert!(!foreign || person, "started unasked: {:?}", self.said);
            }
        }
    }

    fn allowed_message(&mut self, order: &Order) {
        assert!(
            order.rows.len() < 2 || !order.message.contains(STRANGER),
            "text from outside beside another row: {:?}\n{}",
            self.said,
            order.message
        );
    }

    fn paste(&mut self) {
        let from = self.some(2);
        let clipboard = self.d.copy(&from.iter().collect::<Vec<_>>());
        let onto = match self.dice.roll(3) {
            0 => Vec::new(),
            _ => self.some(1),
        };
        let height = onto.len().max(1);
        let target = self.d.onto(&onto.iter().collect::<Vec<_>>(), height);
        self.d.paste(clipboard, target);
        self.told("paste");
    }

    fn take_back(&mut self) {
        let history = self.d.w.history(None, 1_000).unwrap();
        let since = (history.len() - self.before).min(12);
        if since == 0 {
            return;
        }
        let id = history[self.dice.roll(since)].id.clone();
        let taken = match self.dice.roll(4) {
            0 if self.written == 0 => return,
            0 => {
                self.written -= 1;
                self.d.w.undo(&owner()).map(|undone| undone.is_some())
            }
            1 => self.d.w.redo(&owner()).map(|redone| redone.is_some()),
            _ => self.d.w.revert(&owner(), &[id]).map(|_| true),
        };
        if taken.is_ok_and(|taken| taken) {
            self.told("take back");
        }
    }

    fn turn(&mut self) {
        match self.dice.roll(15) {
            0 => {
                self.own += 1;
                let title = format!("Guest {}", self.own);
                self.d.stranger(&title);
                self.told("stranger");
            }
            1 | 2 => {
                let from = self.some(1).remove(0);
                self.d.spread(&from);
                self.told("spread");
            }
            3 | 4 => {
                let row = self.some(1).remove(0);
                let notes = match self.dice.roll(3) {
                    0 => String::new(),
                    _ => format!("{} +", self.notes(&row)),
                };
                let set = SetCell {
                    block: self.d.table.clone(),
                    row,
                    field: self.d.notes.clone(),
                    value: Text(notes),
                };
                let written = apply(&mut self.d.w, set);
                match written {
                    Ok(_) => self.written += 1,
                    Err(Error::NoChange) => {}
                    Err(error) => panic!("{error:?}"),
                }
                self.told("write");
            }
            5 => self.paste(),
            6 => {
                let (from, onto) = (self.some(1), self.some(2));
                let added = self.dice.roll(2);
                self.d
                    .fill(&from[0], &onto.iter().collect::<Vec<_>>(), added);
                self.told("fill");
            }
            7 | 8 => self.take_back(),
            9 => {
                let rows = self.some(5);
                self.d.press(&rows);
                let starts = self.d.w.starts().unwrap().into_iter();
                let ids: Vec<String> = starts.map(|start| start.id).collect();
                self.d.w.confirm_starts(&ids, &[]).unwrap();
                self.told("press");
            }
            10 | 11 => self.send(),
            12 => {
                if let Some(start) = self.any_start(|state| *state == StartState::Sending) {
                    match self.dice.roll(3) {
                        0 => {
                            self.d.w.refuse_start(&start.id, "no such project").unwrap();
                        }
                        1 => {
                            self.d.w.cancel_start(&start.id).unwrap();
                        }
                        _ => {
                            self.d.w.accept_start(&start.id, None, None).unwrap();
                        }
                    }
                    self.told("answer");
                }
            }
            13 => {
                let row = self.some(1).remove(0);
                let set = SetCell {
                    block: self.d.table.clone(),
                    row,
                    field: self.about.clone(),
                    value: Links(match self.dice.roll(3) {
                        0 => self.some(1),
                        _ => Vec::new(),
                    }),
                };
                match apply(&mut self.d.w, set) {
                    Ok(_) => self.written += 1,
                    Err(Error::NoChange) => {}
                    Err(error) => panic!("{error:?}"),
                }
                self.told("link");
            }
            _ => {
                let refused = |state: &StartState| matches!(state, StartState::Refused(_));
                if let Some(start) = self.any_start(refused) {
                    self.d.w.retry_start(&start.id).unwrap();
                    self.told("try again");
                }
                if let Some(start) = self.any_start(|state| *state == StartState::Asked)
                    && self.d.w.start_outside(&owner(), &start.id).unwrap()
                {
                    self.pressed.insert(start.id);
                    self.told("start");
                }
            }
        }
        let table = self.d.table.clone();
        let rows = self.d.marked(&table);
        assert!(
            rows.iter().all(|(holds, marked)| *marked || !holds),
            "a row lost its mark: {:?}",
            self.said
        );
    }
}

#[test]
fn no_message_holds_a_row_with_text_from_outside_beside_another_row() {
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for seed in 0..16 {
        let mut model = Model::new(seed);
        for _ in 0..120 {
            model.turn();
        }
        for (what, times) in model.seen {
            *seen.entry(what).or_default() += times;
        }
    }
    for what in [
        "sent rows together",
        "sent one row",
        "left the group while its message was built",
        "left the group while it was sent",
        "try again",
        "start",
        "paste",
        "fill",
        "link",
        "take back",
    ] {
        assert!(seen.contains_key(what), "{what} never happened: {seen:?}");
    }
}

impl Desk {
    fn other_device(&mut self) -> Self {
        let store = self.w.replace_store(MemoryStore::default());
        self.w = Workspace::open(store.clone()).unwrap();
        Self {
            w: Workspace::open(store).unwrap(),
            area: self.area.clone(),
            page: self.page.clone(),
            table: self.table.clone(),
            title: self.title.clone(),
            notes: self.notes.clone(),
            assign: self.assign.clone(),
            spread: self.spread.clone(),
        }
    }

    fn step(&mut self, rows: &[RowId], dice: &mut Dice) -> String {
        let table = self.table.clone();
        let held = self.w.rows(&table, &all()).unwrap().rows;
        let mut rows = rows.to_vec();
        rows.retain(|row| held.iter().any(|now| now.id == *row));
        if rows.len() < 2 {
            return format!("undo {}", self.w.undo(&owner()).is_ok());
        }
        let at = dice.roll(rows.len());
        let row = rows[at].clone();
        let history = self.w.history(None, 1_000).unwrap();
        let recent = dice.roll(history.len().min(10));
        let id = history[recent].id.clone();
        match dice.roll(9) {
            0 | 1 => {
                self.spread(&row);
                format!("spread {at}")
            }
            2 => {
                let onto = (at + 1 + dice.roll(rows.len() - 1)) % rows.len();
                self.fill(&row, &[&rows[onto].clone()], 0);
                format!("fill {at} into {onto}")
            }
            3 | 4 => {
                let notes = format!("own {}", dice.roll(usize::MAX));
                self.write(&row, &notes);
                format!("write {at}")
            }
            5 => format!("undo {}", self.w.undo(&owner()).is_ok()),
            6 => format!("redo {}", self.w.redo(&owner()).is_ok()),
            7 => format!("revert {recent} {}", self.w.revert(&owner(), &[id]).is_ok()),
            _ => {
                let page = self.page.clone();
                let restored = self.w.restore(&owner(), &page, &id);
                format!("restore {recent} {}", restored.is_ok())
            }
        }
    }
}

#[test]
fn text_from_outside_that_returns_to_a_row_has_its_mark() {
    for seed in 0..60 {
        let mut dice = Dice(seed);
        let mut desk = Desk::new(true, false);
        let mut rows: Vec<RowId> = (0..2).map(|at| desk.own(&format!("own {at}"))).collect();
        rows.push(desk.stranger("Guest"));
        let mut said = Vec::new();
        for _ in 0..dice.roll(4) {
            said.push(desk.step(&rows, &mut dice));
        }
        let mut desks = match seed % 3 {
            0 => vec![desk],
            _ => vec![desk.other_device(), desk],
        };
        for _ in 0..14 {
            let at = dice.roll(desks.len());
            if let ([one, other], 0) = (&mut desks[..], dice.roll(5)) {
                let document = Document::Table(one.table.clone());
                receive(&mut one.w, &mut other.w, &document);
                receive(&mut other.w, &mut one.w, &document);
                said.push("merge".into());
            } else {
                said.push(format!("{at}: {}", desks[at].step(&rows, &mut dice)));
            }
            for desk in &mut desks {
                let table = desk.table.clone();
                let marked = desk.marked(&table);
                assert!(
                    marked.iter().all(|(holds, marked)| *marked || !holds),
                    "seed {seed}: text from outside has no mark: {said:#?}"
                );
            }
        }
    }
}
