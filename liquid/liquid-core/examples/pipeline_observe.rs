use std::time::{Duration, Instant};

use liquid_core::{
    Actor, BlockId, Cell, Created, Field, FieldId, FieldKind, Filter, MarkdownFile, Match,
    MemoryStore, Mutation, OptionId, Origin, PageId, PersonId, Place, Request, RowQuery,
    SectionEdit, Sort, SubGrouping, Tile, ValueChange, Workspace,
};

const KEYSTROKES: usize = 10_000;
const BLOCKS: usize = 1_000;
const ROWS: usize = 5_000;

fn request(mutation: Mutation) -> Request {
    Request {
        actor: Actor::Person(PersonId::new("observer")),
        origin: Origin::Ui,
        mutation,
    }
}

fn page(workspace: &mut Workspace<MemoryStore>) -> PageId {
    let Some(Created::Area(area)) = workspace
        .apply(request(Mutation::CreateArea {
            id: None,
            name: "Trips".into(),
        }))
        .expect("the fixture creates an Area")
        .created
    else {
        panic!("an area")
    };
    let create = Mutation::CreatePage {
        table: None,
        id: None,
        area,
        parent: None,
        title: "Lisbon".into(),
    };
    match workspace
        .apply(request(create))
        .expect("the fixture creates a Page")
        .created
    {
        Some(Created::Page(page)) => page,
        _ => panic!("a Page"),
    }
}

fn summary(name: &str, mut times: Vec<Duration>) {
    times.sort();
    let at = |p: f64| times[((times.len() - 1) as f64 * p).round() as usize];
    println!(
        "{name}: median {:.1} µs, p99 {:.1} µs, max {:.1} µs",
        at(0.5).as_secs_f64() * 1e6,
        at(0.99).as_secs_f64() * 1e6,
        times.last().expect("a summary has samples").as_secs_f64() * 1e6
    );
}

const FILES: usize = 200;

fn markdown(index: usize) -> String {
    let mut text = format!("# Day {index}\n\n## Plan\n\n");
    for line in 0..40 {
        text.push_str(&format!(
            "- [ ] Visit **place {line}** in *Lisbon*, see [the guide](Day {}.md)\n",
            (index + 1) % FILES
        ));
    }
    text.push_str(
        "\n---\n\n| City | Days |\n| --- | --- |\n| Lisbon | 5 |\n\n```sh\nmeta serve\n```\n",
    );
    text
}

fn import() {
    let mut workspace = Workspace::create(PersonId::new("observer"), MemoryStore::default())
        .expect("a new in-memory Workspace opens");
    let Some(Created::Area(area)) = workspace
        .apply(request(Mutation::CreateArea {
            id: None,
            name: "Notes".into(),
        }))
        .expect("the fixture creates an Area")
        .created
    else {
        panic!("an area")
    };
    let files: Vec<MarkdownFile> = (0..FILES)
        .map(|index| MarkdownFile {
            path: format!("Trip/Day {index}.md"),
            text: markdown(index),
        })
        .collect();
    let bytes: usize = files.iter().map(|file| file.text.len()).sum();
    let start = Instant::now();
    let applied = workspace
        .apply(request(Mutation::ImportMarkdown {
            roots: Vec::new(),
            area,
            parent: None,
            files,
            images: Vec::new(),
        }))
        .expect("the import applies");
    println!(
        "importing {FILES} Markdown files ({} KiB) as one Action: {:.1} ms",
        bytes / 1024,
        start.elapsed().as_secs_f64() * 1e3
    );
    let Some(Created::Page(root)) = applied.created else {
        panic!("a Page")
    };
    let start = Instant::now();
    let export = workspace
        .export_markdown(&root, true)
        .expect("the export reads");
    println!(
        "exporting them again as {} files: {:.1} ms",
        export.files.len(),
        start.elapsed().as_secs_f64() * 1e3
    );
}

const OPENED_ROWS: usize = 10_000;
const OPENINGS: usize = 21;
const WRITTEN_PAGES: usize = 1_000;
const LABELS: usize = 12;
const EPICS: usize = 200;
const UNUSED_EPICS: usize = 1_800;
const STAGES: usize = 4;
const LANES: usize = 20;
const CARDS: usize = 10;
const FILTERED: usize = 501;

fn tickets() -> (Workspace<MemoryStore>, BlockId, Vec<Field>) {
    let mut workspace = Workspace::create(PersonId::new("observer"), MemoryStore::default())
        .expect("a new in-memory Workspace opens");
    let page = page(&mut workspace);
    let add = Mutation::AddDatabaseBlock {
        id: None,
        page,
        after: None,
        name: "Tickets".into(),
        layout: liquid_core::Layout::Board,
    };
    let Some(Created::Block { block, .. }) = workspace
        .apply(request(add))
        .expect("the fixture creates a Table")
        .created
    else {
        panic!("a Table")
    };
    let fields = workspace
        .database(&block)
        .expect("the Table reads")
        .expect("the Table exists")
        .fields;
    (workspace, block, fields)
}

fn add_tickets(
    workspace: &mut Workspace<MemoryStore>,
    block: &BlockId,
    fields: &[Field],
    count: usize,
    held: impl Fn(usize) -> Cell,
) {
    for i in 0..count {
        let add = Mutation::AddRow {
            block: block.clone(),
            place: Place::Last,
            cells: vec![
                (fields[0].id.clone(), Cell::Text(format!("Ticket {i}"))),
                (fields[1].id.clone(), held(i)),
            ],
        };
        workspace
            .apply(request(add))
            .expect("the fixture creates a row");
    }
}

const NUMBERED_ROWS: usize = 50_000;

fn number_rows() {
    let (mut workspace, block, fields) = tickets();
    add_tickets(&mut workspace, &block, &fields, NUMBERED_ROWS, |i| {
        Cell::Select(fields[1].options[i % 3].id.clone())
    });
    let mut cold = Vec::new();
    for _ in 0..OPENINGS {
        workspace = Workspace::open(workspace.into_store()).expect("the Workspace opens");
        let start = Instant::now();
        workspace.rows(&block, &window(0)).expect("the Table reads");
        cold.push(start.elapsed());
    }
    summary(
        &format!("opening a Table of {NUMBERED_ROWS} rows, first 100"),
        cold,
    );
    let add_row = |w: &mut Workspace<MemoryStore>| {
        let add = Mutation::AddRow {
            block: block.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let start = Instant::now();
        w.apply(request(add)).expect("the fixture creates a row");
        start.elapsed()
    };
    let before = (0..OPENINGS).map(|_| add_row(&mut workspace)).collect();
    summary("a row added to it", before);
    let add = Mutation::AddIdField {
        block: block.clone(),
        place: Place::First,
        name: "ID".into(),
        prefix: "APP".into(),
        numbers: None,
    };
    let start = Instant::now();
    let created = workspace
        .apply(request(add))
        .expect("the rows are numbered");
    let took = start.elapsed().as_secs_f64() * 1e3;
    println!("its rows numbered for the first time: {took:.0} ms");
    let Some(Created::Field(id)) = created.created else {
        panic!("a field")
    };
    let start = Instant::now();
    workspace.rows(&block, &window(0)).expect("the Table reads");
    let took = start.elapsed().as_secs_f64() * 1e3;
    println!("its first 100 rows after that: {took:.0} ms");
    let after = (0..OPENINGS).map(|_| add_row(&mut workspace)).collect();
    summary("a row added with its number", after);

    let (mut cold, mut found, mut filtered) = (Vec::new(), Vec::new(), Vec::new());
    for opening in 0..OPENINGS {
        workspace = Workspace::open(workspace.into_store()).expect("the Workspace opens");
        let start = Instant::now();
        workspace.rows(&block, &window(0)).expect("the Table reads");
        cold.push(start.elapsed());
        let number = (opening + 1) * 2_000;
        let start = Instant::now();
        let hits = workspace.id_hits(&format!("app {number}"));
        found.push(start.elapsed());
        assert_eq!(hits.expect("the search answers").len(), 1);
        let query = RowQuery {
            filters: vec![Filter {
                field: id.clone(),
                matches: Match::Is(Cell::Number(number as f64)),
            }],
            ..window(0)
        };
        let start = Instant::now();
        let rows = workspace.rows(&block, &query).expect("the Table reads");
        filtered.push(start.elapsed());
        assert_eq!(rows.count, 1);
    }
    summary("opening it with its IDs", cold);
    summary("a row found by its ID", found);
    summary("the same as a filter", filtered);
}

fn open_labels(each: usize) {
    let (mut workspace, block, mut fields) = tickets();
    let several = Mutation::SetFieldSeveral {
        block: block.clone(),
        field: fields[1].id.clone(),
        several: true,
        rest: None,
    };
    workspace
        .apply(request(several))
        .expect("the field holds several values");
    for at in 3..LABELS {
        let add = Mutation::AddOption {
            block: block.clone(),
            field: fields[1].id.clone(),
            name: format!("Label {at}"),
            color: (at % 10) as u8,
        };
        workspace
            .apply(request(add))
            .expect("the fixture adds a label");
    }
    fields = workspace
        .database(&block)
        .expect("the Table reads")
        .expect("the Table exists")
        .fields;
    let labels: Vec<_> = fields[1].options.iter().map(|o| o.id.clone()).collect();
    add_tickets(&mut workspace, &block, &fields, OPENED_ROWS, |i| {
        let held = (0..each).map(|at| labels[(i + at * 5) % LABELS].clone());
        Cell::Options(held.collect())
    });
    let about = format!(", {each} of {LABELS} labels each");
    let mut workspace = observe_openings(workspace, &block, &fields[1].id, &about, false);
    let rows = workspace
        .rows(&block, &window(0))
        .expect("the Table reads")
        .rows;
    let (mut changed, mut board) = (Vec::new(), Vec::new());
    for row in rows {
        let held = match row.cell(&fields[1].id) {
            Some(Cell::Options(held)) => held.clone(),
            _ => panic!("a ticket has labels"),
        };
        let added = labels.iter().find(|label| !held.contains(label));
        let change = Mutation::ChangeValues {
            block: block.clone(),
            row: row.id.clone(),
            cells: Vec::new(),
            values: vec![ValueChange {
                field: fields[1].id.clone(),
                add: Cell::Options(added.cloned().into_iter().collect()),
                remove: Cell::Options(held[..1].to_vec()),
            }],
        };
        let start = Instant::now();
        workspace.apply(request(change)).expect("the label changes");
        changed.push(start.elapsed());
        let start = Instant::now();
        workspace
            .groups(&block, &window(0), &fields[1].id)
            .expect("the Board reads");
        board.push(start.elapsed());
    }
    summary("changing one label", changed);
    summary("its Board after that", board);
    split_board(workspace, &block, &fields[1].id, &labels);
}

fn split_board(
    mut workspace: Workspace<MemoryStore>,
    block: &BlockId,
    labels: &FieldId,
    options: &[OptionId],
) {
    let add = Mutation::AddField {
        block: block.clone(),
        place: Place::Last,
        name: "Stage".into(),
        kind: FieldKind::Select,
    };
    let Some(Created::Field(stage)) = workspace
        .apply(request(add))
        .expect("the fixture creates a field")
        .created
    else {
        panic!("a field")
    };
    let mut stages = Vec::new();
    for at in 0..STAGES {
        let add = Mutation::AddOption {
            block: block.clone(),
            field: stage.clone(),
            name: format!("Stage {at}"),
            color: at as u8,
        };
        let Some(Created::Option(option)) = workspace
            .apply(request(add))
            .expect("the fixture adds a stage")
            .created
        else {
            panic!("an option")
        };
        stages.push(option);
    }
    let everything = RowQuery {
        limit: OPENED_ROWS,
        ..window(0)
    };
    let rows = workspace
        .rows(block, &everything)
        .expect("the Table reads")
        .rows;
    for (i, row) in rows.iter().enumerate() {
        let set = Mutation::SetCell {
            block: block.clone(),
            row: row.id.clone(),
            field: stage.clone(),
            value: Cell::Select(stages[i % STAGES].clone()),
        };
        workspace
            .apply(request(set))
            .expect("the fixture sets a stage");
    }
    let sub = SubGrouping {
        field: labels.clone(),
        folded: Vec::new(),
        hidden: Vec::new(),
        most: LANES,
    };
    let query = RowQuery {
        limit: CARDS,
        ..window(0)
    };
    let (mut changed, mut board) = (Vec::new(), Vec::new());
    for (i, row) in rows.iter().take(FILTERED).enumerate() {
        let change = Mutation::ChangeValues {
            block: block.clone(),
            row: row.id.clone(),
            cells: Vec::new(),
            values: vec![ValueChange {
                field: labels.clone(),
                add: Cell::Select(options[i % LABELS].clone()),
                remove: Cell::Select(options[(i + 1) % LABELS].clone()),
            }],
        };
        let start = Instant::now();
        let change = workspace.apply(request(change));
        if change.is_ok() {
            changed.push(start.elapsed());
        }
        let start = Instant::now();
        let shown = workspace
            .sub_groups(block, &query, &stage, &sub)
            .expect("the Board reads");
        board.push(start.elapsed());
        assert_eq!((shown.groups.len(), shown.subs.len()), (STAGES, LABELS));
    }
    summary("changing one label of a Board split by them", changed);
    summary(&format!("that Board after it, {CARDS} of each cell"), board);
}

fn open_table() {
    let (mut workspace, block, fields) = tickets();
    add_tickets(&mut workspace, &block, &fields, OPENED_ROWS, |i| {
        Cell::Select(fields[1].options[i % 3].id.clone())
    });
    let mut workspace = observe_openings(workspace, &block, &fields[1].id, "", false);
    let mut rows = Vec::new();
    for start in (0..WRITTEN_PAGES).step_by(100) {
        let window = workspace
            .rows(&block, &window(start))
            .expect("the Table reads");
        rows.extend(window.rows);
    }
    for row in rows {
        let page = workspace.row_page(&block, &row.id).expect("the row exists");
        let add = Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: "Steps to see it".into(),
        };
        workspace
            .apply(request(add))
            .expect("the fixture writes a row Page");
        workspace.close_page(&page);
    }
    let with_pages = format!(", {WRITTEN_PAGES} of them with a Page");
    observe_openings(workspace, &block, &fields[1].id, &with_pages, true);
}

fn open_links() {
    let (mut workspace, block, fields) = tickets();
    add_tickets(&mut workspace, &block, &fields, OPENED_ROWS, |i| {
        Cell::Select(fields[1].options[i % 3].id.clone())
    });
    let home = page(&mut workspace);
    let add = Mutation::AddDatabaseBlock {
        id: None,
        page: home,
        after: None,
        name: "Epics".into(),
        layout: liquid_core::Layout::Table,
    };
    let Some(Created::Block { block: epics, .. }) = workspace
        .apply(request(add))
        .expect("the fixture creates a Table")
        .created
    else {
        panic!("a Table")
    };
    let mut linked = Vec::new();
    for _ in 0..EPICS + UNUSED_EPICS {
        let add = Mutation::AddRow {
            block: epics.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let Some(Created::Row(row)) = workspace
            .apply(request(add))
            .expect("the fixture creates a row")
            .created
        else {
            panic!("a row")
        };
        linked.push(row);
    }
    let add = Mutation::AddField {
        block: block.clone(),
        place: Place::Last,
        name: "Epic".into(),
        kind: FieldKind::Link,
    };
    let Some(Created::Field(epic)) = workspace
        .apply(request(add))
        .expect("the fixture creates a field")
        .created
    else {
        panic!("a field")
    };
    let to = Mutation::SetFieldLink {
        block: block.clone(),
        field: epic.clone(),
        table: Some(epics),
    };
    workspace
        .apply(request(to))
        .expect("the field links to the Epics");
    let everything = RowQuery {
        limit: OPENED_ROWS,
        ..window(0)
    };
    let rows = workspace
        .rows(&block, &everything)
        .expect("the Table reads")
        .rows;
    for (i, row) in rows.into_iter().enumerate() {
        let set = Mutation::SetCell {
            block: block.clone(),
            row: row.id,
            field: epic.clone(),
            value: Cell::Links(vec![linked[i % EPICS].clone()]),
        };
        workspace
            .apply(request(set))
            .expect("the fixture links a row");
    }
    for (name, field) in [("a select field", &fields[1].id), ("a Link field", &epic)] {
        let query = RowQuery {
            filters: vec![Filter {
                field: field.clone(),
                matches: Match::NotEmpty,
            }],
            ..window(0)
        };
        let mut taken = Vec::new();
        for _ in 0..FILTERED {
            let start = Instant::now();
            let shown = workspace.rows(&block, &query).expect("the Table reads");
            taken.push(start.elapsed());
            assert_eq!(shown.count, OPENED_ROWS);
        }
        summary(
            &format!("100 of the {OPENED_ROWS} rows whose cell in {name} is not empty"),
            taken,
        );
    }
    for (shown, groups) in [(false, EPICS), (true, EPICS + UNUSED_EPICS)] {
        let query = RowQuery {
            limit: CARDS,
            empty_groups: Some(shown),
            ..window(0)
        };
        let mut taken = Vec::new();
        for _ in 0..FILTERED {
            let start = Instant::now();
            let read = workspace.groups(&block, &query, &epic);
            taken.push(start.elapsed());
            assert_eq!(read.expect("the Board reads").groups.len(), groups);
        }
        summary(
            &format!("a Board of {OPENED_ROWS} rows by a Link field, {groups} columns"),
            taken,
        );
    }
}

fn window(start: usize) -> RowQuery {
    RowQuery {
        unit: liquid_core::GroupUnit::default(),
        sorts: Vec::new(),
        filters: Vec::new(),
        within: Vec::new(),
        start,
        limit: 100,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    }
}

fn observe_openings(
    mut workspace: Workspace<MemoryStore>,
    block: &BlockId,
    group: &FieldId,
    about: &str,
    pages: bool,
) -> Workspace<MemoryStore> {
    let query = window(0);
    let (mut cold, mut warm, mut board) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..OPENINGS {
        workspace = Workspace::open(workspace.into_store()).expect("the Workspace opens");
        let start = Instant::now();
        let shown = workspace.rows(block, &query).expect("the Table reads");
        cold.push(start.elapsed());
        assert_eq!((shown.count, shown.rows.len()), (OPENED_ROWS, 100));
        let start = Instant::now();
        workspace.rows(block, &query).expect("the Table reads");
        warm.push(start.elapsed());
        let start = Instant::now();
        workspace
            .groups(block, &query, group)
            .expect("the Board reads");
        board.push(start.elapsed());
        for row in shown.rows {
            assert_eq!(row.page, pages);
            let page = workspace.row_page(block, &row.id).expect("the row exists");
            assert!(!workspace.is_loaded(&page), "a Table loads no row Page");
        }
    }
    summary(
        &format!("opening a Table of {OPENED_ROWS} rows{about}, first 100"),
        cold,
    );
    summary("the same window again", warm);
    summary("its Board, first 100 of each group", board);
    workspace
}

fn main() {
    if std::env::args().any(|arg| arg == "--markdown") {
        return import();
    }
    if std::env::args().any(|arg| arg == "--table") {
        return open_table();
    }
    if std::env::args().any(|arg| arg == "--links") {
        return open_links();
    }
    if std::env::args().any(|arg| arg == "--ids") {
        return number_rows();
    }
    if std::env::args().any(|arg| arg == "--labels") {
        open_labels(1);
        return open_labels(3);
    }
    let mut workspace = Workspace::create(PersonId::new("observer"), MemoryStore::default())
        .expect("a new in-memory Workspace opens");
    let lisbon = page(&mut workspace);
    let add = Mutation::AddSection {
        id: None,
        page: lisbon.clone(),
        after: None,
        text: String::new(),
    };
    let Some(Created::Block { block, .. }) = workspace
        .apply(request(add))
        .expect("the fixture creates a Block")
        .created
    else {
        panic!("a Block")
    };
    let mut times = Vec::with_capacity(KEYSTROKES);
    for i in 0..KEYSTROKES {
        let edit = Mutation::EditSection {
            page: lisbon.clone(),
            block: block.clone(),
            edits: vec![SectionEdit::Splice {
                at: i + 1,
                delete: 0,
                insert: if i % 7 == 6 { " " } else { "x" }.into(),
            }],
        };
        let start = Instant::now();
        workspace
            .apply(request(edit))
            .expect("the fixture edit is accepted");
        times.push(start.elapsed());
    }
    summary(
        &format!("typing, {KEYSTROKES} keystrokes into one Section, per keystroke"),
        times,
    );

    let mut workspace = Workspace::create(PersonId::new("observer"), MemoryStore::default())
        .expect("a new in-memory Workspace opens");
    let lisbon = page(&mut workspace);
    let mut after = None;
    let mut times = Vec::with_capacity(BLOCKS);
    for _ in 0..BLOCKS {
        let add = Mutation::AddSection {
            id: None,
            page: lisbon.clone(),
            after: after.clone(),
            text: "Five days in Lisbon, one in Porto.".into(),
        };
        let start = Instant::now();
        let created = workspace
            .apply(request(add))
            .expect("the fixture adds a Block")
            .created;
        times.push(start.elapsed());
        if let Some(Created::Block { view, .. }) = created {
            after = Some(view);
        }
    }
    summary(
        &format!("Page of {BLOCKS} Sections, per Section added at the end"),
        times,
    );
    let start = Instant::now();
    let views = workspace
        .views(&lisbon, 0, usize::MAX)
        .expect("the Page reads its Views");
    println!(
        "reading that Page's {} Views in order: {:.2} ms",
        views.len(),
        start.elapsed().as_secs_f64() * 1e3
    );
    let tile = Mutation::SetTile {
        page: lisbon.clone(),
        view: views[0].id.clone(),
        tile: Some(Tile {
            column: 0,
            span: 6,
            rows: None,
        }),
    };
    workspace
        .apply(request(tile))
        .expect("the fixture arranges the Page");
    let mut times = Vec::with_capacity(BLOCKS);
    for _ in 0..BLOCKS {
        let add = Mutation::AddSection {
            id: None,
            page: lisbon.clone(),
            after: after.clone(),
            text: "Five days in Lisbon, one in Porto.".into(),
        };
        let start = Instant::now();
        let created = workspace
            .apply(request(add))
            .expect("the fixture adds a Block")
            .created;
        times.push(start.elapsed());
        if let Some(Created::Block { view, .. }) = created {
            after = Some(view);
        }
    }
    summary(
        "the same Page arranged, per Block added at the end up to 2000",
        times,
    );

    let mut workspace = Workspace::create(PersonId::new("observer"), MemoryStore::default())
        .expect("a new in-memory Workspace opens");
    let budget = page(&mut workspace);
    let add = Mutation::AddDatabaseBlock {
        id: None,
        page: budget,
        after: None,
        name: "Expenses".into(),
        layout: liquid_core::Layout::Table,
    };
    let Some(Created::Block { block, .. }) = workspace
        .apply(request(add))
        .expect("the fixture creates a Database Block")
        .created
    else {
        panic!("a Database")
    };
    let mut fields = vec![
        workspace
            .database(&block)
            .expect("the Database reads its Block")
            .expect("the Block has a Database")
            .fields[0]
            .id
            .clone(),
    ];
    for (name, kind) in [
        ("Amount", FieldKind::Number),
        ("Date", FieldKind::Date),
        ("Paid", FieldKind::Checkbox),
    ] {
        let add = Mutation::AddField {
            block: block.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        };
        let Some(Created::Field(field)) = workspace
            .apply(request(add))
            .expect("the fixture creates a field")
            .created
        else {
            panic!("a field")
        };
        fields.push(field);
    }
    let (mut added, mut filled) = (Vec::with_capacity(ROWS), Vec::with_capacity(ROWS * 4));
    for i in 0..ROWS {
        let add = Mutation::AddRow {
            block: block.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let start = Instant::now();
        let Some(Created::Row(row)) = workspace
            .apply(request(add))
            .expect("the fixture creates a row")
            .created
        else {
            panic!("a row")
        };
        added.push(start.elapsed());
        let values = [
            Cell::Text(format!("Item {i}")),
            Cell::Number((i * 37 % 1_000) as f64 + 0.5),
            Cell::Date(format!("2026-{:02}-{:02}", i % 12 + 1, i % 28 + 1)),
            Cell::Checkbox(i % 3 == 0),
        ];
        for (field, value) in fields.iter().zip(values) {
            let set = Mutation::SetCell {
                block: block.clone(),
                row: row.clone(),
                field: field.clone(),
                value,
            };
            let start = Instant::now();
            workspace
                .apply(request(set))
                .expect("the fixture cell is set");
            filled.push(start.elapsed());
        }
    }
    summary(
        &format!("Database of {ROWS} rows, per row added at the end"),
        added,
    );
    summary("the same, per cell set", filled);
    let query = RowQuery {
        unit: liquid_core::GroupUnit::default(),
        sorts: vec![Sort {
            field: fields[1].clone(),
            descending: true,
        }],
        filters: vec![Filter {
            field: fields[3].clone(),
            matches: Match::Is(Cell::Checkbox(true)),
        }],
        within: Vec::new(),
        start: 0,
        limit: 100,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    };
    let start = Instant::now();
    let window = workspace
        .rows(&block, &query)
        .expect("the Database reads its rows");
    println!(
        "a window of {} of its {} paid rows, sorted by amount: {:.2} ms",
        window.rows.len(),
        window.count,
        start.elapsed().as_secs_f64() * 1e3
    );
    let first_cards = RowQuery {
        filters: Vec::new(),
        limit: 50,
        ..query
    };
    let start = Instant::now();
    let groups = workspace
        .groups(&block, &first_cards, &fields[3])
        .expect("the Database groups its rows")
        .groups;
    println!(
        "{} groups with their first {} rows each, sorted by amount: {:.2} ms",
        groups.len(),
        first_cards.limit,
        start.elapsed().as_secs_f64() * 1e3
    );
}
