#![allow(clippy::unwrap_used)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell as Counter;

use liquid_core::{
    Actor, Applied, BlockId, Cell, Created, Document, FieldId, GroupUnit, MemoryStore, Mutation,
    Origin, PersonId, Request, RowChange, RowId, RowQuery, TableChange, Workspace,
};

struct Counting;

thread_local! {
    static LIVE: Counter<isize> = const { Counter::new(0) };
    static ASKED: Counter<usize> = const { Counter::new(0) };
}

fn count(bytes: isize) {
    let _ = LIVE.try_with(|live| live.set(live.get() + bytes));
    let asked = usize::try_from(bytes).unwrap_or(0);
    let _ = ASKED.try_with(|all| all.set(all.get() + asked));
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Costs {
    w: Workspace<MemoryStore>,
    table: BlockId,
    fields: Vec<FieldId>,
    rows: Vec<RowId>,
}

impl Costs {
    fn new(rows: usize, cell: impl Fn(usize) -> String) -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
        let area = Mutation::CreateArea {
            name: "Trips".into(),
            id: None,
        };
        let Some(Created::Area(area)) = apply(&mut w, area).created else {
            panic!("an Area")
        };
        let table = Mutation::CreateTable {
            area,
            name: "Costs".into(),
            id: None,
        };
        let Some(Created::Table(table)) = apply(&mut w, table).created else {
            panic!("a Table")
        };
        for name in ["Place", "Day", "Note"] {
            let add = Mutation::AddField {
                block: table.clone(),
                place: liquid_core::Place::Last,
                name: name.into(),
                kind: liquid_core::FieldKind::Text,
            };
            apply(&mut w, add);
        }
        let fields = w.database(&table).unwrap().unwrap().fields;
        let texts = fields
            .iter()
            .filter(|field| matches!(field.kind, liquid_core::FieldKind::Text));
        let fields: Vec<FieldId> = texts.map(|field| field.id.clone()).collect();
        let cells = |row: usize| {
            let cells = fields.iter().enumerate();
            let cells = cells.map(|(at, field)| (field.clone(), Cell::Text(cell(row * 8 + at))));
            cells.collect::<Vec<_>>()
        };
        let mut made = Vec::new();
        for from in (0..rows).step_by(200) {
            let add = Mutation::AddRows {
                block: table.clone(),
                rows: (from..rows.min(from + 200)).map(cells).collect(),
            };
            let Some(Created::Rows(rows)) = apply(&mut w, add).created else {
                panic!("rows")
            };
            made.extend(rows);
        }
        Self {
            w,
            table,
            fields,
            rows: made,
        }
    }

    fn edit(&mut self, row: usize, text: String) {
        let set = Mutation::SetCell {
            block: self.table.clone(),
            row: self.rows[row].clone(),
            field: self.fields[1].clone(),
            value: Cell::Text(text),
        };
        apply(&mut self.w, set);
    }

    fn change(&mut self, rows: usize) {
        let cells = |row: usize| {
            let fields = self.fields.iter();
            let cells = fields.map(|field| (field.clone(), Cell::Text(format!("Edit {row}"))));
            cells.collect::<Vec<_>>()
        };
        let known = self.rows.iter().take(rows).enumerate();
        let rows = known.map(|(at, row)| RowChange::of(row.clone(), cells(at)));
        let table = TableChange {
            table: self.table.clone(),
            fields: Vec::new(),
            options: Vec::new(),
            rows: rows.collect(),
            removed: Vec::new(),
            count: None,
        };
        let tables = vec![table];
        apply(&mut self.w, Mutation::ChangeTables { tables });
    }

    fn pack(&mut self) {
        let table = Document::Table(self.table.clone());
        let packed = self.w.loose_document(&table).unwrap().packed().unwrap();
        assert!(self.w.replace_packed(packed).unwrap());
    }

    fn held(&mut self) -> (usize, usize) {
        self.w.retain_loaded(|_| false);
        let before = (LIVE.get(), self.w.loaded_bytes());
        let query = RowQuery {
            sorts: Vec::new(),
            filters: Vec::new(),
            unit: GroupUnit::Month,
            within: Vec::new(),
            start: 0,
            limit: 1,
            search: None,
            totals: Vec::new(),
            empty_groups: None,
        };
        self.w.rows(&self.table, &query).unwrap();
        let live = usize::try_from(LIVE.get() - before.0).unwrap();
        (live, self.w.loaded_bytes() - before.1)
    }
}

fn apply(w: &mut Workspace<MemoryStore>, mutation: Mutation) -> Applied {
    let request = Request {
        actor: Actor::Person(PersonId::new("benni")),
        origin: Origin::Ui,
        mutation,
    };
    w.apply(request).unwrap()
}

type CellText = dyn Fn(usize) -> String;

#[test]
fn the_estimate_of_a_loaded_table_is_near_the_memory_it_takes() {
    let short = |at: usize| format!("Cell {at}");
    let long = |at: usize| format!("{at} ").repeat(600);
    let one_long = |at: usize| match at {
        1 => "x".repeat(1_000_000),
        _ => format!("Cell {at}"),
    };
    let between = |at: usize| match (at / 8 % 15, at % 8) {
        (7, 1) => "x".repeat(20_000),
        _ => format!("Cell {at}"),
    };
    let shapes: [(&str, usize, &CellText, usize); 5] = [
        ("many rows", 1_500, &short, 0),
        ("many edits", 200, &short, 1_500),
        ("long texts", 200, &long, 0),
        ("one long text in the first row", 1_500, &one_long, 0),
        ("100 long texts", 1_500, &between, 0),
    ];
    for (name, rows, cell, edits) in shapes {
        let mut costs = Costs::new(rows, cell);
        for at in 0..edits {
            costs.edit(at * 7 % rows, format!("Edit {at}"));
        }
        costs.pack();
        let (live, estimate) = costs.held();
        let near = live * 2 / 3..live * 3 / 2;
        assert!(near.contains(&estimate), "{name}: {estimate} for {live}");
    }
}

#[test]
fn edits_not_yet_packed_take_little_memory_in_any_order() {
    let (rows, edits) = (2_000, 240);
    type Order = (&'static str, fn(usize) -> usize);
    let orders: [Order; 4] = [
        ("downwards", |at| at * 2_000 / 240),
        ("upwards", |at| 1_999 - at * 2_000 / 240),
        ("anywhere", |at| at * 7_919 % 2_000),
        ("in one row", |_| 1_000),
    ];
    for (name, row) in orders {
        let mut costs = Costs::new(rows, |at| format!("Cell {at} of the costs of this year"));
        costs.pack();
        let (packed, _) = costs.held();
        let before = LIVE.get();
        for at in 0..edits {
            costs.edit(row(at), format!("Edit {at}"));
        }
        let edited = packed + usize::try_from(LIVE.get() - before).unwrap_or(0);
        let (loaded, _) = costs.held();
        for (way, live) in [("edited", edited), ("loaded", loaded)] {
            assert!(live < packed * 2, "{way} {name}: {live} for {packed}");
        }
    }
}

#[test]
fn changing_rows_one_after_the_other_costs_the_same_in_a_larger_table() {
    let asked = |rows: usize| {
        let mut costs = Costs::new(rows, |at| format!("Cell {at} of the costs of this year"));
        costs.pack();
        costs.held();
        let before = ASKED.get();
        costs.change(400);
        ASKED.get() - before
    };
    let (small, large) = (asked(500), asked(4_000));
    assert!(large < small * 2, "{large} bytes for {small}");
}
