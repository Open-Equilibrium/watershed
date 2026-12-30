use automerge::transaction::Transactable;

use super::{created, new_page};
use crate::embed::{ADDRESS, read};
use crate::{BlockKind, Created, Embed, MemoryStore, Mutation, PersonId, Workspace, model};

#[test]
fn an_address_counts_as_entered_only_for_its_person_and_as_it_was_entered() {
    let mut w = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let router = Embed {
        name: "Router".into(),
        address: "http://192.168.1.1/".into(),
    };
    let add = Mutation::AddEmbed {
        page: page.clone(),
        after: None,
        id: None,
        embed: router.clone(),
    };
    let Created::Block { block, .. } = created(&mut w, add) else {
        panic!("an embed is a Block");
    };
    let doc = w.page_doc(&page).unwrap();
    for (person, mine) in [("benni", true), ("maria", false), ("", false)] {
        let known = read(doc, &block, &PersonId::new(person));
        assert_eq!(known, Some((router.clone(), mine)), "{person}");
    }
    let entry = model::of_kind(doc, block.as_str(), BlockKind::Embed).unwrap();
    doc.put(&entry, ADDRESS, "http://192.168.1.2/").unwrap();
    let (_, mine) = read(doc, &block, &PersonId::new("benni")).unwrap();
    assert!(!mine);
}
