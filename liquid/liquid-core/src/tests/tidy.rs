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
