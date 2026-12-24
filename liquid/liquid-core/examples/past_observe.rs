use std::alloc::{GlobalAlloc, Layout as Room, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use liquid_core::{
    Actor, BlockId, Cell, ChartKind, ChartRead, ChartSetup, ChartSource, ChartValue, Created,
    Document, FieldId, FieldKind, Filter, GroupUnit, Match, MemoryStore, Mutation, Origin,
    OverTime, PageId, PersonId, Place, Request, RowId, Workspace, passed,
};

const ROWS: usize = 50_000;
const CHANGES: usize = 200_000;
const VERSIONS: usize = 10_000;
const DAYS: u64 = 380;
const ROUNDS: usize = 200;

struct Counted;

static HELD: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, room: Room) -> *mut u8 {
        HELD.fetch_add(room.size(), Ordering::Relaxed);
        unsafe { System.alloc(room) }
    }

    unsafe fn dealloc(&self, at: *mut u8, room: Room) {
        HELD.fetch_sub(room.size(), Ordering::Relaxed);
        unsafe { System.dealloc(at, room) }
    }
}

#[global_allocator]
static ALLOCATOR: Counted = Counted;

fn report(name: &str, mut taken: Vec<f64>) {
    taken.sort_by(f64::total_cmp);
    println!(
        "{name}: median {:.2} ms, p95 {:.2} ms, most {:.2} ms",
        taken[taken.len() / 2],
        taken[taken.len() * 95 / 100],
        taken[taken.len() - 1]
    );
}

fn millis(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

fn apply(w: &mut Workspace<MemoryStore>, mutation: Mutation) -> Option<Created> {
    w.apply(Request {
        actor: Actor::Person(PersonId::new("observer")),
        origin: Origin::Ui,
        mutation,
    })
    .expect("the fixture's change applies")
    .created
}

fn day(at: usize, changes: usize) {
    passed::set(at as u64 * DAYS * 86_400_000 / changes as u64);
}

struct Tickets {
    w: Workspace<MemoryStore>,
    page: PageId,
    table: BlockId,
    points: FieldId,
    rows: Vec<RowId>,
    chart: BlockId,
}

fn tickets(rows_made: usize, changes: usize) -> Tickets {
    let owner = PersonId::new("observer");
    let mut w = Workspace::create(owner, MemoryStore::default()).expect("a Workspace");
    let area = Mutation::CreateArea {
        id: None,
        name: "Work".into(),
    };
    let Some(Created::Area(area)) = apply(&mut w, area) else {
        panic!("an Area")
    };
    let page = Mutation::CreatePage {
        table: None,
        id: None,
        area: area.clone(),
        parent: None,
        title: "Board".into(),
    };
    let Some(Created::Page(page)) = apply(&mut w, page) else {
        panic!("a Page")
    };
    let table = Mutation::CreateTable {
        area,
        name: "Tickets".into(),
        id: None,
    };
    let Some(Created::Table(table)) = apply(&mut w, table) else {
        panic!("a Table")
    };
    let mut field = |name: &str, kind| {
        let add = Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        };
        match apply(&mut w, add) {
            Some(Created::Field(field)) => field,
            _ => panic!("a field"),
        }
    };
    let name = field("Title", FieldKind::Text);
    let status = field("Status", FieldKind::Select);
    let points = field("Points", FieldKind::Number);
    let due = field("Due", FieldKind::Date);
    let options = ["Open", "Doing", "Review", "Blocked", "Done"].map(|name| {
        let add = Mutation::AddOption {
            block: table.clone(),
            field: status.clone(),
            name: name.into(),
            color: 0,
        };
        match apply(&mut w, add) {
            Some(Created::Option(option)) => option,
            _ => panic!("an option"),
        }
    });
    let mut rows = Vec::new();
    for at in 0..rows_made {
        day(at, changes);
        let add = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: vec![
                (name.clone(), Cell::Text(format!("Ticket {at}"))),
                (status.clone(), Cell::Select(options[at % 5].clone())),
                (points.clone(), Cell::Number((at % 8) as f64)),
                (due.clone(), Cell::Date("2026-12-23".into())),
            ],
        };
        let Some(Created::Row(row)) = apply(&mut w, add) else {
            panic!("a row")
        };
        rows.push(row);
    }
    for at in rows_made..changes {
        day(at, changes);
        let (row, round) = (at * 7_919 % rows_made, at / rows_made);
        let (field, value) = match at % 3 {
            _ if rows_made == 1 => (&points, Cell::Number(at as f64)),
            0 => (&points, Cell::Number((at % 8 + 10 * round) as f64)),
            _ => {
                let option = &options[(row + round) % 5];
                (&status, Cell::Select(option.clone()))
            }
        };
        let set = Mutation::SetCell {
            block: table.clone(),
            row: rows[row].clone(),
            field: field.clone(),
            value,
        };
        apply(&mut w, set);
    }
    let add = Mutation::AddChartBlock {
        id: None,
        page: page.clone(),
        after: None,
    };
    let Some(Created::Block { block: chart, .. }) = apply(&mut w, add) else {
        panic!("a Chart")
    };
    let set = Mutation::SetChart {
        page: page.clone(),
        block: chart.clone(),
        setup: ChartSetup {
            kind: ChartKind::Line,
            source: Some(ChartSource::Table(table.clone())),
            value: ChartValue::Sum(points.clone()),
            filters: vec![Filter {
                field: status,
                matches: Match::IsNot(Cell::Select(options[4].clone())),
            }],
            unit: GroupUnit::Day,
            over_time: true,
            ..Default::default()
        },
    };
    apply(&mut w, set);
    Tickets {
        w,
        page,
        table,
        points,
        rows,
        chart,
    }
}

fn planned(t: &mut Tickets) -> Box<OverTime> {
    let read = t.w.read_chart(&t.page, &t.chart);
    match read.expect("the Chart is read") {
        Some(ChartRead::OverTime(plan)) => plan,
        _ => panic!("a Chart over time"),
    }
}

fn versions() {
    let mut t = tickets(1, VERSIONS);
    one_cell(&mut t, "as written");
    let table = Document::Table(t.table.clone());
    let loose = t.w.loose_document(&table).expect("the Table is stored");
    let packed = loose.packed().expect("the Table packs");
    assert!(t.w.replace_packed(packed).expect("the store takes it"));
    t.w = Workspace::open(t.w.into_store()).expect("the Workspace opens");
    one_cell(&mut t, "packed and opened again");
}

fn one_cell(t: &mut Tickets, how: &str) {
    let start = Instant::now();
    let plan = planned(t);
    println!("one cell, {how}, Workspace held: {:.2} ms", millis(start));
    let start = Instant::now();
    let points = plan.draw().points.len();
    let taken = millis(start);
    println!(
        "one cell of {VERSIONS} versions, {how}, on a worker: {taken:.0} ms for {points} points"
    );
}

fn main() {
    if std::env::args().any(|arg| arg == "--versions") {
        return versions();
    }
    let mut t = tickets(ROWS, CHANGES);
    let before = HELD.load(Ordering::Relaxed);
    let start = Instant::now();
    let plan = planned(&mut t);
    println!("first read, Workspace held: {:.2} ms", millis(start));
    let start = Instant::now();
    let drawn = plan.draw();
    println!(
        "first read, on a worker: {:.0} ms for {} points",
        millis(start),
        drawn.points.len()
    );
    let start = Instant::now();
    assert!(t.w.accepts(&plan));
    println!("accepted, Workspace held: {:.2} ms", millis(start));
    drop((plan, drawn));
    let held = HELD.load(Ordering::Relaxed).saturating_sub(before);
    println!("index: {:.1} MB", held as f64 / 1e6);
    let (mut lock, mut worker) = (Vec::new(), Vec::new());
    for round in 0..ROUNDS {
        let set = Mutation::SetCell {
            block: t.table.clone(),
            row: t.rows[round * 31].clone(),
            field: t.points.clone(),
            value: Cell::Number(1_000.0 + round as f64),
        };
        apply(&mut t.w, set);
        let start = Instant::now();
        let plan = planned(&mut t);
        lock.push(millis(start));
        let start = Instant::now();
        plan.draw();
        worker.push(millis(start));
        assert!(t.w.accepts(&plan));
    }
    report("after a changed cell, Workspace held", lock);
    report("after a changed cell, on a worker", worker);
    first_tip(t);
}

fn first_tip(mut t: Tickets) {
    t.w = Workspace::open(t.w.into_store()).expect("the Workspace opens");
    let plan = planned(&mut t);
    let points = plan.draw().points;
    let day = &points[points.len() / 2].label;
    let start = Instant::now();
    let moves = plan.moves(day);
    println!("first tip, on a worker: {:.0} ms", millis(start));
    let start = Instant::now();
    let moves = t.w.chart_moves(&plan, moves).expect("the rows are named");
    let taken = millis(start);
    let rows = moves.rows.len() + moves.more;
    println!("first tip, Workspace held: {taken:.2} ms for {rows} rows");
}
