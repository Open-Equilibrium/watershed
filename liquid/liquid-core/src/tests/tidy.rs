use super::*;
use crate::LOOSE_CHUNKS;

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
