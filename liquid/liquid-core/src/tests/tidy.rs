use super::*;
use crate::clock::fixed;
use crate::{BIG_LOOSE_CHUNKS, LOOSE_CHUNKS, MAX_LOOSE_BYTES};

fn typing(w: &mut Workspace<Flaky>, page: &PageId, block: &BlockId, keys: &str) -> ActionId {
    let typed = keys.chars().map(|key| {
        let edits = vec![crate::SectionEdit::Splice {
            at: 1,
            delete: 0,
            insert: key.into(),
        }];
        let typed = Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits,
        };
        apply(w, typed).unwrap().action
    });
    typed.last().unwrap()
}

#[test]
fn a_document_is_replaced_by_its_packed_form_only_while_nothing_was_added() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let (block, _) = add_text(&mut w, &page, None, "");
    let document = Document::Page(page.clone());
    let first = "a".repeat(LOOSE_CHUNKS - w.store.chunks(&document).unwrap().len());
    typing(&mut w, &page, &block, &first);
    assert_eq!(w.loose_documents().unwrap(), []);
    typing(&mut w, &page, &block, "0123456789");
    assert_eq!(
        w.loose_documents().unwrap(),
        std::slice::from_ref(&document)
    );

    let stale = w.loose_document(&document).unwrap().packed().unwrap();
    let chosen = typing(&mut w, &page, &block, "b");
    let chunks = w.store.chunks(&document).unwrap();
    assert!(!w.replace_packed(stale).unwrap(), "a key came in between");
    assert_eq!(w.store.chunks(&document).unwrap(), chunks);

    for (open, key) in [(true, "c"), (false, "d")] {
        if !open {
            w.close_page(&page);
        }
        let packed = w.loose_document(&document).unwrap().packed().unwrap();
        assert!(w.replace_packed(packed).unwrap());
        assert_eq!(w.store.chunks(&document).unwrap().len(), 1);
        typing(&mut w, &page, &block, key);
        assert_eq!(w.store.chunks(&document).unwrap().len(), 2);
    }
    w.close_page(&page);
    w.revert(&Actor::Person(PersonId::new("benni")), &[chosen])
        .unwrap();
    let text = text_of(&mut w, &page, &block).unwrap();
    assert_eq!(text, format!("dc9876543210{first}"));
}

#[test]
fn a_page_deleted_for_good_does_not_come_back_from_its_packed_form() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let document = Document::Page(page.clone());
    add_text(&mut w, &page, None, "Five days");
    let packed = w.loose_document(&document).unwrap().packed().unwrap();
    let owner = Actor::Person(PersonId::new("benni"));
    w.purge(&owner, &crate::Purge::Page(page.clone())).unwrap();
    let left = w.store.chunks(&document).unwrap();
    assert!(!w.replace_packed(packed).unwrap());
    assert_eq!(w.store.chunks(&document).unwrap(), left);
}

fn unlike(seed: u64, length: usize) -> String {
    let next = |at: &u64| Some(at.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1));
    let bytes = std::iter::successors(Some(seed), next).map(|at| 33 + (at >> 33) as u8 % 90);
    bytes.take(length).map(char::from).collect()
}

struct Big {
    w: Workspace<Flaky>,
    table: BlockId,
    field: crate::FieldId,
    row: crate::RowId,
}

impl Big {
    fn new() -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        let table = super::commands::table_on(&mut w, &page, "Costs");
        let field = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let rows =
            (0..3).map(|at| vec![(field.clone(), crate::Cell::Text(unlike(at + 1, 450_000)))]);
        let rows = Mutation::AddRows {
            block: table.clone(),
            rows: rows.collect(),
        };
        let Some(Created::Rows(rows)) = apply(&mut w, rows).unwrap().created else {
            panic!("rows")
        };
        let row = rows[0].clone();
        Self {
            w,
            table,
            field,
            row,
        }
    }

    fn packed() -> Self {
        let mut big = Self::new();
        assert!(big.pack());
        big
    }

    fn document(&self) -> Document {
        Document::Table(self.table.clone())
    }

    fn set(&mut self, text: String) -> ActionId {
        let set = Mutation::SetCell {
            block: self.table.clone(),
            row: self.row.clone(),
            field: self.field.clone(),
            value: crate::Cell::Text(text),
        };
        apply(&mut self.w, set).unwrap().action
    }

    fn edit(&mut self, times: usize) {
        for at in 0..times {
            self.set(format!("Draft {at}"));
        }
    }

    fn stored(&mut self) -> Vec<Vec<u8>> {
        self.w.store.chunks(&self.document()).unwrap()
    }

    fn is_loose(&mut self) -> bool {
        self.w.loose_documents().unwrap().contains(&self.document())
    }

    fn pack(&mut self) -> bool {
        self.w.docs.get_mut(&self.document()).unwrap().chunks += BIG_LOOSE_CHUNKS;
        let taken = self.w.loose_document(&self.document()).unwrap();
        self.w.replace_packed(taken.packed().unwrap()).unwrap()
    }

    fn rest(&mut self) -> (bool, Option<u64>) {
        self.w.rest_unkept(|_| false);
        let left = self.w.last_table_leaves_in();
        (
            self.w.is_table_loaded(&self.table),
            left.map(|left| left.as_secs()),
        )
    }
}

#[test]
fn a_big_document_is_packed_again_after_growing_by_a_quarter() {
    let mut big = Big::packed();
    let packed = big.stored()[0].len();
    big.edit(BIG_LOOSE_CHUNKS + 1);
    assert!(!big.is_loose(), "many small edits");
    big.set(unlike(9, packed / 10));
    assert!(!big.is_loose(), "less than a quarter larger");
    big.set(unlike(10, packed / 10));
    assert!(big.is_loose());

    big.w.docs.clear();
    big.w.database(&big.table).unwrap();
    assert!(big.is_loose(), "read again from the disk");
    let taken = big.w.loose_document(&big.document()).unwrap();
    assert!(big.w.replace_packed(taken.packed().unwrap()).unwrap());
    big.edit(BIG_LOOSE_CHUNKS + 1);
    assert!(!big.is_loose());
}

#[test]
fn no_edit_packs_a_big_document_by_itself() {
    let mut big = Big::new();
    let mut before = big.stored().len();
    for at in 0..1_200 {
        big.set(format!("Draft {at}"));
        let stored = big.stored().len();
        assert!(stored > before, "edit {at} packed it");
        before = stored;
    }
    let mut big = Big::packed();
    let rows = (0..2_500).map(|at| vec![(big.field.clone(), crate::Cell::Text(at.to_string()))]);
    let rows = Mutation::AddRows {
        block: big.table.clone(),
        rows: rows.collect(),
    };
    apply(&mut big.w, rows).unwrap();
    assert_eq!(big.stored().len(), 2, "one very large change");
    assert!(big.is_loose(), "loading that change again would take long");
    big.w.docs.clear();
    big.w.database(&big.table).unwrap();
    assert!(big.is_loose(), "also when it was not packed before closing");
}

#[test]
fn a_big_table_with_many_edits_is_packed_before_it_leaves_memory() {
    let now = 1_800_000_000;
    let begin = |edits: usize| {
        let mut big = Big::packed();
        big.edit(edits);
        big.w.set_resting_bytes(0);
        fixed::set(now);
        assert_eq!(big.rest(), (true, Some(60)));
        big
    };

    let mut few = begin(BIG_LOOSE_CHUNKS - 1);
    fixed::set(now + 60);
    assert_eq!(few.rest(), (false, None), "few edits are read fast");

    let mut left = begin(BIG_LOOSE_CHUNKS);
    fixed::set(now + 59);
    assert!(!left.is_loose());
    fixed::set(now + 60);
    assert_eq!(left.rest(), (true, Some(60)));
    assert!(left.is_loose());
    let taken = left.w.loose_document(&left.document()).unwrap();
    assert!(left.w.replace_packed(taken.packed().unwrap()).unwrap());
    assert_eq!(left.rest(), (false, None), "it leaves once it is packed");
    assert_eq!(left.stored().len(), 1);

    let mut read = begin(BIG_LOOSE_CHUNKS);
    fixed::set(now + 60);
    assert_eq!(read.rest(), (true, Some(60)));
    let taken = read.w.loose_document(&read.document()).unwrap();
    read.w.database(&read.table).unwrap();
    assert!(!read.is_loose(), "a call came in between");
    assert!(read.w.replace_packed(taken.packed().unwrap()).unwrap());
    fixed::set(now + 70);
    assert_eq!(read.rest(), (true, Some(60)), "and keeps it");

    let mut never = begin(BIG_LOOSE_CHUNKS);
    fixed::set(now + 60);
    assert_eq!(never.rest(), (true, Some(60)));
    fixed::set(now + 119);
    assert_eq!(never.rest(), (true, Some(1)));
    fixed::set(now + 120);
    assert_eq!(never.rest(), (false, None), "it waits a minute at most");

    let mut fits = begin(BIG_LOOSE_CHUNKS);
    fits.w.set_resting_bytes(usize::MAX);
    fixed::set(now + 60);
    assert_eq!(fits.rest(), (true, None));
    assert!(!fits.is_loose(), "it does not leave");
}

#[test]
fn a_big_document_is_packed_from_the_copy_in_memory_after_many_edits() {
    let Big {
        mut w,
        table,
        field,
        row,
    } = Big::new();
    let document = Document::Table(table.clone());
    let set = |w: &mut Workspace<Flaky>, text: String| {
        let set = Mutation::SetCell {
            block: table.clone(),
            row: row.clone(),
            field: field.clone(),
            value: crate::Cell::Text(text),
        };
        apply(w, set).unwrap().action
    };
    let stored = |w: &mut Workspace<Flaky>| w.store.chunks(&document).unwrap();
    for next in stored(&mut w).len()..BIG_LOOSE_CHUNKS {
        set(&mut w, format!("Draft {next}"));
    }
    let bytes: usize = stored(&mut w).iter().map(Vec::len).sum();
    assert!(bytes > MAX_LOOSE_BYTES);
    assert_eq!(w.loose_documents().unwrap(), []);
    set(&mut w, "Lisbon".into());
    assert_eq!(
        w.loose_documents().unwrap(),
        std::slice::from_ref(&document)
    );

    let stale = w.loose_document(&document).unwrap().packed().unwrap();
    let chosen = set(&mut w, "Porto".into());
    let before = stored(&mut w);
    assert!(!w.replace_packed(stale).unwrap(), "an edit came in between");
    assert_eq!(stored(&mut w), before);

    let taken = w.loose_document(&document).unwrap();
    w.docs.remove(&document);
    assert_eq!(w.loose_documents().unwrap(), [], "only one in memory");
    let unloaded = w.loose_document(&document).map(drop);
    assert_eq!(unloaded.unwrap_err(), Error::NotFound);
    assert!(w.replace_packed(taken.packed().unwrap()).unwrap());
    assert_eq!(stored(&mut w).len(), 1);

    let query = row_query();
    let shown = |w: &mut Workspace<Flaky>| w.rows(&table, &query).unwrap().rows;
    let porto = shown(&mut w);
    set(&mut w, "Braga".into());
    assert_eq!(stored(&mut w).len(), 2);
    let mut reopened = Workspace::open(w.into_store()).unwrap();
    assert_ne!(shown(&mut reopened), porto);
    let owner = Actor::Person(PersonId::new("benni"));
    reopened.undo(&owner).unwrap().unwrap();
    assert_eq!(shown(&mut reopened), porto);
    let versions = reopened.actions(&[chosen]).unwrap();
    assert_eq!(versions.len(), 1);
}

#[test]
fn a_page_with_a_draft_the_disk_refused_is_not_packed_from_memory() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let (block, view) = add_text(&mut w, &page, None, "");
    let rename = Mutation::RenameView {
        page: page.clone(),
        view,
        title: unlike(1, 1_400_000),
    };
    apply(&mut w, rename).unwrap();
    typing(&mut w, &page, &block, &"a".repeat(BIG_LOOSE_CHUNKS));
    let document = Document::Page(page.clone());
    assert_eq!(
        w.loose_documents().unwrap(),
        std::slice::from_ref(&document)
    );
    w.store.failing = true;
    let edits = vec![crate::SectionEdit::Splice {
        at: 1,
        delete: 0,
        insert: "draft".into(),
    }];
    let typed = Mutation::EditSection {
        page: page.clone(),
        block,
        edits,
    };
    let owner = Actor::Person(PersonId::new("benni"));
    let request = Request {
        actor: owner,
        origin: Origin::Ui,
        mutation: typed,
    };
    w.type_into(request).unwrap();
    w.finish_typing().unwrap_err();
    assert!(w.typing_held().is_some());
    w.views(&page, 0, 9).unwrap();
    assert_eq!(w.docs[&document].doc.pending_ops(), 0);
    assert_eq!(w.loose_documents().unwrap(), []);
}

#[test]
fn a_big_table_that_links_to_others_stays_loaded_to_be_packed() {
    let mut t = super::table_reads::tasks();
    let row = t.workspace.rows(&t.tasks, &row_query()).unwrap().rows[0]
        .id
        .clone();
    let document = Document::Table(t.tasks.clone());
    t.workspace.set_resting_bytes(0);
    let mut edit = |text: String| {
        let set = Mutation::SetCell {
            block: t.tasks.clone(),
            row: row.clone(),
            field: t.title.clone(),
            value: crate::Cell::Text(text),
        };
        apply(&mut t.workspace, set).unwrap();
        t.workspace.rows(&t.tasks, &row_query()).unwrap();
        t.workspace.rest_unkept(|_| false);
        t.workspace.loose_documents().unwrap()
    };
    edit(unlike(1, 1_400_000));
    let mut loose = Vec::new();
    for at in 0..=BIG_LOOSE_CHUNKS {
        loose = edit(format!("Paint {at}"));
    }
    assert!(loose.contains(&document));
}

#[test]
fn typing_reads_no_waiting_run_and_a_change_of_a_table_only_its_own() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let (block, _) = add_text(&mut w, &page, None, "");
    let table = commands::table_on(&mut w, &page, "Tickets");
    w.store.kept_asked.clear();
    typing(&mut w, &page, &block, "abc");
    assert_eq!(w.store.kept_asked, [""; 0]);
    let add = Mutation::AddRow {
        block: table.clone(),
        place: crate::Place::Last,
        cells: Vec::new(),
    };
    let Created::Row(row) = created(&mut w, add) else {
        panic!("a row")
    };
    let remove = Mutation::RemoveRow {
        block: table.clone(),
        row,
    };
    apply(&mut w, remove).unwrap();
    w.undo(&Actor::Person(PersonId::new("benni"))).unwrap();
    let asked = &w.store.kept_asked;
    assert!(!asked.is_empty());
    let own = format!("{table} ");
    assert!(
        asked.iter().all(|prefix| prefix.starts_with(&own)),
        "{asked:?}"
    );
}
