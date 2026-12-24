use super::{Flaky, apply, created, new_page};
use crate::{
    AreaId, BlockId, Created, Mutation, PageId, Permission, PersonId, Place, RowId, SectionEdit,
    Template, TextMark, Workspace,
};

const TABLES: usize = 12;

struct Rows {
    w: Workspace<Flaky>,
    table: BlockId,
    row: RowId,
    page: PageId,
}

fn table(w: &mut Workspace<Flaky>, area: &AreaId) -> (BlockId, RowId) {
    let table = Mutation::CreateTable {
        area: area.clone(),
        name: "Tickets".into(),
        id: None,
    };
    let Created::Table(table) = created(w, table) else {
        panic!("a Table")
    };
    let row = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let Created::Row(row) = created(w, row) else {
        panic!("a row")
    };
    (table, row)
}

impl Rows {
    fn new() -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (area, _) = new_page(&mut w);
        for _ in 0..TABLES {
            table(&mut w, &area);
        }
        let (table, row) = table(&mut w, &area);
        let page = w.row_page(&table, &row).unwrap();
        Self {
            w,
            table,
            row,
            page,
        }
    }

    fn write(&mut self, runs: Vec<(String, Vec<TextMark>)>) {
        let add = Mutation::AddSection {
            page: self.page.clone(),
            after: None,
            text: String::new(),
            id: None,
        };
        let Created::Block { block, .. } = created(&mut self.w, add) else {
            panic!("a Section")
        };
        let mut edits = Vec::new();
        let mut at = 1;
        for (text, marks) in runs {
            let length = text.chars().count();
            edits.push(SectionEdit::Insert { at, text, marks });
            at += length;
        }
        let page = self.page.clone();
        apply(&mut self.w, Mutation::EditSection { page, block, edits }).unwrap();
    }

    fn reads(&mut self, room: usize) -> (usize, String) {
        self.w.docs.clear();
        self.w.row_pages.clear();
        self.w.store.chunk_reads = 0;
        let reader = Permission::Role(Template::CanView.id());
        let (table, row) = (self.table.clone(), self.row.clone());
        let said = self.w.row_data(&reader, &table, &row, room, None).unwrap();
        (self.w.store.chunk_reads, said)
    }
}

#[test]
fn many_links_to_unknown_pages_cost_one_look_through_the_tables() {
    let link = |at: usize| {
        let page = format!("{at:032x}");
        let to = format!("liquid://page/{page}");
        let again = format!("{to}/{page}");
        let mark = |to: String| vec![TextMark::Link(to)];
        [
            (format!("a{at} "), mark(to)),
            (format!("b{at} "), mark(again)),
        ]
    };
    let reads = |links: usize| {
        let mut rows = Rows::new();
        rows.write((0..links).flat_map(link).collect());
        let (reads, said) = rows.reads(40_000);
        assert!(said.contains(&format!("b{}", links - 1)) && !said.contains("liquid://"));
        reads
    };
    let (one, many) = (reads(1), reads(41));
    assert!(one >= TABLES && many <= one + 40, "{one} and {many}");
}

#[test]
fn nothing_below_the_room_of_the_message_is_read() {
    let long = || vec![("long text ".repeat(300), Vec::new())];
    let mut alone = Rows::new();
    alone.write(long());
    let (short, _) = alone.reads(2_000);

    let mut rows = Rows::new();
    let area = rows.w.areas().unwrap().remove(0).id;
    let (other, _) = table(&mut rows.w, &area);
    let below = Mutation::AddTableView {
        page: rows.page.clone(),
        after: None,
        table: other.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(&mut rows.w, below).unwrap();
    rows.write(vec![(
        "away".into(),
        vec![TextMark::Link(format!("liquid://page/{:032x}", 7))],
    )]);
    rows.write(long());
    let (reads, said) = rows.reads(2_000);
    assert_eq!(reads, short);
    assert!(said.contains("Not all of the Page fits"));
    assert!(rows.reads(40_000).0 > short);
}
