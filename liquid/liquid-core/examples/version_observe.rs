use liquid_core::{
    Actor, BlockId, Cell, Created, FieldId, FieldKind, Layout, MemoryStore, Mutation, Origin,
    PageId, PersonId, Place, Request, RowId, SAVE_POINT_GAP_MS, SectionEdit, ViewId, Workspace,
    passed,
};

const BLOCKS: usize = 1_000;
const PARAGRAPHS: [usize; 2] = [1, 10];
const ROWS: usize = 10_000;
const VERSIONS: usize = 40;
const ROUNDS: usize = 40;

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

fn millis() -> f64 {
    let mut time = Time {
        seconds: 0,
        nanos: 0,
    };
    let read = unsafe { clock_gettime(PROCESS, &mut time) };
    assert_eq!(read, 0, "the processor clock reads");
    time.seconds as f64 * 1e3 + time.nanos as f64 / 1e6
}

fn report(name: &str, mut taken: Vec<f64>) {
    taken.sort_by(f64::total_cmp);
    println!(
        "{name}: median {:.1} ms, p95 {:.1} ms, most {:.1} ms",
        taken[taken.len() / 2],
        taken[taken.len() * 95 / 100],
        taken[taken.len() - 1]
    );
}

struct Trip {
    w: Workspace<MemoryStore>,
    page: PageId,
    texts: Vec<BlockId>,
    table: BlockId,
    title: FieldId,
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

fn trip(paragraphs: usize, edits: usize) -> Trip {
    let owner = PersonId::new("observer");
    let mut w = Workspace::create(owner, MemoryStore::default()).expect("a Workspace");
    let area = Mutation::CreateArea {
        id: None,
        name: "Trips".into(),
    };
    let Some(Created::Area(area)) = apply(&mut w, area) else {
        panic!("an Area")
    };
    let page = Mutation::CreatePage {
        table: None,
        id: None,
        area,
        parent: None,
        title: "Hallstatt".into(),
    };
    let Some(Created::Page(page)) = apply(&mut w, page) else {
        panic!("a Page")
    };
    let mut texts = Vec::new();
    let mut last: Option<ViewId> = None;
    for at in 0..BLOCKS {
        let lines = (0..paragraphs)
            .map(|line| format!("Paragraph {line} of {at}: we meet by the lake at noon."));
        let add = Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: last,
            text: lines.collect::<Vec<_>>().join("\n"),
        };
        let Some(Created::Block { block, view }) = apply(&mut w, add) else {
            panic!("a Section")
        };
        texts.push(block);
        last = Some(view);
    }
    let add = Mutation::AddDatabaseBlock {
        id: None,
        page: page.clone(),
        after: None,
        name: "Budget".into(),
        layout: Layout::Table,
    };
    let Some(Created::Block { block: table, .. }) = apply(&mut w, add) else {
        panic!("a Table")
    };
    let fields = w
        .database(&table)
        .expect("a Table")
        .expect("a Table")
        .fields;
    let title = fields[0].id.clone();
    let amount = Mutation::AddField {
        block: table.clone(),
        place: Place::Last,
        name: "Amount".into(),
        kind: FieldKind::Number,
    };
    apply(&mut w, amount);
    let add = Mutation::AddRows {
        block: table.clone(),
        rows: (0..ROWS)
            .map(|at| vec![(title.clone(), Cell::Text(format!("Item {at}")))])
            .collect(),
    };
    let Some(Created::Rows(rows)) = apply(&mut w, add) else {
        panic!("rows")
    };
    let mut trip = Trip {
        w,
        page,
        texts,
        table,
        title,
        rows,
    };
    for at in 0..edits {
        let version = (at * VERSIONS / edits) as u64;
        passed::set(version * 2 * SAVE_POINT_GAP_MS as u64);
        if at % 2 == 0 {
            let edit = Mutation::EditSection {
                page: trip.page.clone(),
                block: trip.texts[at * 7 % BLOCKS].clone(),
                edits: vec![SectionEdit::Splice {
                    at: 5,
                    delete: 1,
                    insert: "é".into(),
                }],
            };
            apply(&mut trip.w, edit);
        } else {
            let set = Mutation::SetCell {
                block: trip.table.clone(),
                row: trip.rows[at * 13 % ROWS].clone(),
                field: trip.title.clone(),
                value: Cell::Text(format!("Changed {at}")),
            };
            apply(&mut trip.w, set);
        }
    }
    trip
}

fn main() {
    for paragraphs in PARAGRAPHS {
        println!("a Page of {BLOCKS} Sections of {paragraphs} lines and a Table of {ROWS} rows");
        for edits in [200, 5_000] {
            observe(trip(paragraphs, edits), edits);
        }
    }
}

fn observe(mut trip: Trip, edits: usize) {
    let versions = trip.w.versions(&trip.page).expect("the versions");
    println!("{edits} edits, {} versions", versions.len());
    let (mut opened, mut compared, mut both) = (Vec::new(), Vec::new(), Vec::new());
    for round in 0..ROUNDS {
        let to = &versions[round * 7 % (versions.len() - 1)].after;
        let start = millis();
        let mut then = trip.w.preview(&trip.page, to).expect("a preview");
        then.views(&trip.page, 0, usize::MAX).expect("its Blocks");
        let changes = millis();
        trip.w.version_changes(&trip.page, to).expect("its changes");
        let end = millis();
        opened.push(changes - start);
        compared.push(end - changes);
        both.push(end - start);
    }
    report("  the version itself", opened);
    report("  what changed in it", compared);
    report("  both", both);
}
