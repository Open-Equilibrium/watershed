use std::hint::black_box;

use liquid_core::{
    Actor, BlockId, Cell, Created, FieldId, FieldKind, FieldTotal, Layout, MemoryStore, Mutation,
    Origin, PageId, Permission, PersonId, Place, Request, RowId, RowQuery, Sort, TabSetup, Total,
    ViewId, Workspace,
};

const ROWS: usize = 50_000;
const TABLES: usize = 10;
const ROUNDS: usize = 200;

#[repr(C)]
struct Time {
    seconds: i64,
    nanos: i64,
}

unsafe extern "C" {
    fn clock_gettime(clock: i32, time: *mut Time) -> i32;
}

#[cfg(target_os = "linux")]
const PROCESS: i32 = 2;
#[cfg(not(target_os = "linux"))]
const PROCESS: i32 = 12;

fn micros() -> f64 {
    let mut time = Time {
        seconds: 0,
        nanos: 0,
    };
    let read = unsafe { clock_gettime(PROCESS, &mut time) };
    assert_eq!(read, 0, "the processor clock reads");
    time.seconds as f64 * 1e6 + time.nanos as f64 / 1e3
}

fn report(name: &str, mut taken: Vec<f64>) {
    taken.sort_by(f64::total_cmp);
    println!(
        "{name}: median {:.1} µs, p95 {:.1} µs",
        taken[taken.len() / 2],
        taken[taken.len() * 95 / 100]
    );
}

fn timed(name: &str, rounds: usize, mut run: impl FnMut(usize)) {
    let taken = (0..rounds)
        .map(|round| {
            let start = micros();
            run(round);
            micros() - start
        })
        .collect();
    report(name, taken);
}

struct Sheet {
    id: BlockId,
    fields: Vec<FieldId>,
    values: Vec<Cell>,
    rows: Vec<RowId>,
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

fn sheet(w: &mut Workspace<MemoryStore>, page: &PageId, name: &str, rows: usize) -> Sheet {
    let add = Mutation::AddDatabaseBlock {
        id: None,
        page: page.clone(),
        after: None,
        name: name.into(),
        layout: Layout::Table,
    };
    let Some(Created::Block { block: id, .. }) = apply(w, add) else {
        panic!("a Table")
    };
    let mut fields = vec![
        w.database(&id)
            .expect("the Table is read")
            .expect("the Table exists")
            .fields[0]
            .id
            .clone(),
    ];
    for (name, kind) in [
        ("Status", FieldKind::Select),
        ("Cost", FieldKind::Number),
        ("Due", FieldKind::Date),
        ("Notes", FieldKind::Text),
        ("Billed", FieldKind::Checkbox),
        ("Hours", FieldKind::Number),
    ] {
        let add = Mutation::AddField {
            block: id.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        };
        let Some(Created::Field(field)) = apply(w, add) else {
            panic!("a field")
        };
        fields.push(field);
    }
    let values = ["Backlog", "In progress", "Waiting", "Done"]
        .map(|name| {
            let add = Mutation::AddOption {
                block: id.clone(),
                field: fields[1].clone(),
                name: name.into(),
                color: 0,
            };
            let Some(Created::Option(option)) = apply(w, add) else {
                panic!("a value")
            };
            Cell::Select(option)
        })
        .to_vec();
    let mut sheet = Sheet {
        id: id.clone(),
        fields,
        values,
        rows: Vec::with_capacity(rows),
    };
    for number in 0..rows {
        let cells = [
            Cell::Text(format!("{name} entry {}", number * 7919 % rows)),
            sheet.values[number % 4].clone(),
            Cell::Number((number * 31 % 997) as f64),
            Cell::Date(format!(
                "2026-{:02}-{:02}",
                number % 12 + 1,
                number % 28 + 1
            )),
            Cell::Text(format!("Note {number}")),
            Cell::Checkbox(number % 3 == 0),
            Cell::Number((number % 40) as f64),
        ];
        let add = Mutation::AddRow {
            block: id.clone(),
            place: Place::Last,
            cells: sheet.fields.iter().cloned().zip(cells).collect(),
        };
        let Some(Created::Row(row)) = apply(w, add) else {
            panic!("a row")
        };
        sheet.rows.push(row);
    }
    sheet
}

fn window(start: usize, sorts: Vec<Sort>) -> RowQuery {
    RowQuery {
        sorts,
        filters: Vec::new(),
        unit: liquid_core::GroupUnit::default(),
        within: Vec::new(),
        start,
        limit: 100,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    }
}

fn change(w: &mut Workspace<MemoryStore>, sheet: &Sheet, round: usize) {
    let row = round * 37 % sheet.rows.len();
    let set = Mutation::SetCell {
        block: sheet.id.clone(),
        row: sheet.rows[row].clone(),
        field: sheet.fields[1].clone(),
        value: sheet.values[(row + 1 + round / sheet.rows.len()) % 4].clone(),
    };
    apply(w, set);
}

type Read = Box<dyn Fn(&mut Workspace<MemoryStore>, &RowQuery) -> usize>;

fn observe(
    name: &str,
    w: &mut Workspace<MemoryStore>,
    sheets: &[Sheet],
    sort: &Sort,
    rows: &Read,
    groups: &Read,
) {
    println!("{name}");
    let sorted = vec![sort.clone()];
    timed("  first window", 1, |_| {
        assert_eq!(rows(w, &window(0, Vec::new())), ROWS);
    });
    timed("  first Board", 1, |_| {
        black_box(groups(w, &window(0, Vec::new())));
    });
    timed("  scrolled window", ROUNDS, |round| {
        black_box(rows(w, &window(round * 241, Vec::new())));
    });
    timed("  scrolled sorted window", ROUNDS, |round| {
        black_box(rows(w, &window(round * 241, sorted.clone())));
    });
    timed("  scrolled Board", ROUNDS / 4, |round| {
        black_box(groups(w, &window(round * 47, Vec::new())));
    });
    let mut changed = 0;
    for (part, sorts) in [("", Vec::new()), (" sorted", sorted)] {
        let mut changes = Vec::new();
        for (shown, list) in [("window", rows), ("Board", groups)] {
            let mut reads = Vec::new();
            for round in changed..changed + ROUNDS / 4 {
                let start = micros();
                change(w, &sheets[round % sheets.len()], round);
                let read = micros();
                black_box(list(w, &window(0, sorts.clone())));
                changes.push(read - start);
                reads.push(micros() - read);
            }
            changed += ROUNDS / 4;
            report(&format!("  the{part} {shown} after a changed cell"), reads);
        }
        report(&format!("  the change itself{part}"), changes);
    }
    let total = FieldTotal {
        field: sort.field.clone(),
        total: Total::Sum,
    };
    timed("  a window with a sum", ROUNDS / 10, |round| {
        let query = RowQuery {
            totals: vec![total.clone()],
            ..window(round * 241, Vec::new())
        };
        black_box(rows(w, &query));
    });
}

fn workspace() -> (Workspace<MemoryStore>, PageId) {
    let mut w = Workspace::create(PersonId::new("observer"), MemoryStore::default())
        .expect("a new in-memory Workspace opens");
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
        area,
        parent: None,
        title: "Board".into(),
    };
    let Some(Created::Page(page)) = apply(&mut w, page) else {
        panic!("a Page")
    };
    (w, page)
}

fn one_table() {
    let (mut w, page) = workspace();
    let sheet = sheet(&mut w, &page, "Tickets", ROWS);
    let (table, status) = (sheet.id.clone(), sheet.fields[1].clone());
    let sort = Sort {
        field: sheet.fields[2].clone(),
        descending: false,
    };
    let by = table.clone();
    let rows: Read = Box::new(move |w, query| w.rows(&by, query).expect("the rows are read").count);
    let groups: Read = Box::new(move |w, query| {
        w.groups(&table, query, &status)
            .expect("the groups are read")
            .groups
            .len()
    });
    observe("one Table", &mut w, &[sheet], &sort, &rows, &groups);
}

fn joined(shape: &str, sizes: &[usize]) {
    let (mut w, page) = workspace();
    let sheets: Vec<Sheet> = sizes
        .iter()
        .enumerate()
        .map(|(number, size)| sheet(&mut w, &page, &format!("Tickets {number}"), *size))
        .collect();
    let add = Mutation::AddTableView {
        page: page.clone(),
        after: None,
        table: sheets[0].id.clone(),
        title: "Everything".into(),
        tabs: vec![TabSetup::of(Layout::Board)],
    };
    let Some(Created::Block { view, .. }) = apply(&mut w, add) else {
        panic!("a View")
    };
    let choose = Mutation::SetViewTables {
        page: page.clone(),
        view: view.clone(),
        tables: sheets.iter().map(|sheet| sheet.id.clone()).collect(),
    };
    apply(&mut w, choose);
    let shown = w
        .joined_tables(&Permission::Owner, &page, &view)
        .expect("the View is read");
    let column = |name: &str| {
        let column = shown
            .columns
            .iter()
            .find(|column| column.field.name == name);
        column.expect("a joined column").field.id.clone()
    };
    let (status, sort) = (
        column("Status"),
        Sort {
            field: column("Cost"),
            descending: false,
        },
    );
    let (at, by): ((PageId, ViewId), (PageId, ViewId)) =
        ((page.clone(), view.clone()), (page.clone(), view.clone()));
    let rows: Read = Box::new(move |w, query| {
        w.joined_rows(&Permission::Owner, &at.0, &at.1, query)
            .expect("the View is read")
            .count
    });
    let groups: Read = Box::new(move |w, query| {
        w.joined_groups(&Permission::Owner, &by.0, &by.1, query, &status)
            .expect("the View is read")
            .groups
            .len()
    });
    observe(shape, &mut w, &sheets, &sort, &rows, &groups);
}

fn main() {
    one_table();
    joined("10 Tables of 5,000 rows", &[ROWS / TABLES; TABLES]);
    let mut uneven = vec![100; TABLES];
    uneven[0] = ROWS - 100 * (TABLES - 1);
    joined("one large Table and nine of 100 rows", &uneven);
}

#[test]
fn the_status_column_groups_the_rows_that_change() {
    let (mut w, page) = workspace();
    let sheet = sheet(&mut w, &page, "Tickets", 4);
    let table = w.database(&sheet.id).unwrap().unwrap();
    let status = table.fields.iter().find(|f| f.name == "Status").unwrap();
    let counts = |w: &mut Workspace<MemoryStore>| {
        w.groups(&sheet.id, &window(0, vec![]), &status.id)
            .unwrap()
            .groups
            .into_iter()
            .filter(|group| group.value != Cell::Empty && group.count > 0)
            .count()
    };
    assert_eq!(counts(&mut w), 4);
    change(&mut w, &sheet, 0);
    assert_eq!(counts(&mut w), 3);
}
