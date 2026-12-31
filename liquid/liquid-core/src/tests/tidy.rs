use super::*;
use crate::{BIG_LOOSE_CHUNKS, LOOSE_CHUNKS};

fn typing(w: &mut Workspace<Flaky>, page: &PageId, block: &BlockId, keys: &str) -> ActionId {
    let typed = keys.chars().map(|key| {
        let typed = section_edit(page, block, letters(1, 0, &key.to_string()));
        apply(w, typed).unwrap().action
    });
    typed.last().unwrap()
}

#[test]
fn a_document_is_replaced_by_its_packed_form_and_keeps_what_was_added() {
    let (mut w, _, page) = started::<Flaky>();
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

    let packed = w.loose_document(&document).unwrap().packed().unwrap();
    let twice = w.loose_document(&document).unwrap().packed().unwrap();
    let chosen = typing(&mut w, &page, &block, "b");
    let mut chunks = w.store.chunks(&document).unwrap();
    assert!(w.replace_packed(packed).unwrap(), "a key came in between");
    let stored = w.store.chunks(&document).unwrap();
    assert_eq!(stored[1..], chunks.split_off(chunks.len() - 1));
    let loaded = &w.docs[&document];
    let bytes = stored.iter().map(Vec::len).sum();
    assert_eq!((loaded.chunks, loaded.bytes), (2, bytes));
    assert!(!w.replace_packed(twice).unwrap(), "it is packed already");
    assert_eq!(w.store.chunks(&document).unwrap(), stored);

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
    let (mut w, _, page) = started::<Flaky>();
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
        let (mut w, _, page) = started::<Flaky>();
        let table = super::commands::table_on(&mut w, &page, "Costs");
        let field = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let rows =
            (0..3).map(|at| vec![(field.clone(), crate::Cell::Text(unlike(at + 1, 450_000)))]);
        let rows = Mutation::AddRows {
            block: table.clone(),
            rows: rows.collect(),
        };
        let rows = id_of!(Rows, apply(&mut w, rows).unwrap().created.unwrap());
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
        let set = cell_change(&self.table, &self.row, &self.field, crate::Cell::Text(text));
        apply(&mut self.w, set).unwrap().action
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
fn a_page_near_its_byte_cap_is_packed_before_an_edit_is_refused() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let (block, _) = add_text(&mut w, &page, None, "");
    let document = Document::Page(page.clone());
    let chunks = w.store.chunks(&document).unwrap();
    w.page_bytes = chunks.iter().map(Vec::len).sum::<usize>() + 60_000;
    let typed = "Lisbon and Porto. ".repeat(20);
    for _ in 0..3 {
        typing(&mut w, &page, &block, &typed);
    }
}

#[test]
fn a_page_with_a_draft_the_disk_refused_is_not_packed_from_memory() {
    let (mut w, _, page) = started::<Flaky>();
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
    let typed = section_edit(&page, &block, letters(1, 0, "draft"));
    let owner = Actor::Person(PersonId::new("benni"));
    let request = request_by(&owner, Origin::Ui, typed);
    w.type_into(request).unwrap();
    w.finish_typing().unwrap_err();
    assert!(w.typing_held().is_some());
    w.views(&page, 0, 9).unwrap();
    assert_eq!(w.docs[&document].doc.pending_ops(), 0);
    assert_eq!(w.loose_documents().unwrap(), []);
}

#[test]
fn typing_reads_no_waiting_run_and_a_change_of_a_table_only_its_own() {
    let (mut w, _, page) = started::<Flaky>();
    let (block, _) = add_text(&mut w, &page, None, "");
    let table = commands::table_on(&mut w, &page, "Tickets");
    w.store.kept_asked.clear();
    typing(&mut w, &page, &block, "abc");
    assert_eq!(w.store.kept_asked, [""; 0]);
    let add = new_row(&table, Vec::new());
    let row = id_of!(Row, created(&mut w, add));
    apply(&mut w, remove_row(&table, &row)).unwrap();
    w.undo(&Actor::Person(PersonId::new("benni"))).unwrap();
    let asked = &w.store.kept_asked;
    assert!(!asked.is_empty());
    let own = format!("{table} ");
    assert!(
        asked.iter().all(|prefix| prefix.starts_with(&own)),
        "{asked:?}"
    );
}
