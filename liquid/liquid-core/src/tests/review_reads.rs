use super::*;
use crate::TextMark;

struct Asked {
    base: MemoryStore,
    ids: Vec<ActionId>,
}

fn by(w: &mut Workspace<Flaky>, actor: &Actor, mutation: Mutation) -> Applied {
    let request = Request {
        actor: actor.clone(),
        origin: Origin::Ui,
        mutation,
    };
    w.apply(request).unwrap()
}

fn asked() -> Asked {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut w);
    let agent = commands::agent(&mut w, Template::CanManage.id());
    let create = Mutation::CreatePage {
        area,
        parent: None,
        title: "Notes".into(),
        id: None,
        table: None,
    };
    let made = by(&mut w, &agent, create);
    let Some(Created::Page(notes)) = made.created else {
        panic!("a Page")
    };
    let (text, _) = add_text(&mut w, &page, None, "See the notes");
    let mark = crate::SectionEdit::Mark {
        start: 9,
        end: 14,
        mark: TextMark::Link(format!("{}{notes}", crate::PAGE_LINK)),
    };
    let link = Mutation::EditSection {
        page: page.clone(),
        block: text,
        edits: vec![mark],
    };
    apply(&mut w, link).unwrap();
    for at in 0..40 {
        add_text(&mut w, &page, None, &format!("Line {at}"));
    }
    Asked {
        base: w.store.inner,
        ids: vec![made.action],
    }
}

fn opened(base: &MemoryStore) -> Workspace<Flaky> {
    let store = Flaky {
        inner: base.clone(),
        ..Flaky::default()
    };
    Workspace::open(store).unwrap()
}

fn tangled(w: &mut Workspace<Flaky>, count: usize) -> Vec<ActionId> {
    let ids: Vec<ActionId> = (0..count).map(|_| ActionId::new().unwrap()).collect();
    let known = w.history(None, usize::MAX).unwrap();
    let text = known.iter().rev().find(|action| {
        let made = Mutation::AddSection {
            page: PageId::stored("p"),
            after: None,
            text: String::new(),
            id: None,
        };
        let own = std::mem::discriminant(&made);
        matches!(&action.operation, crate::Operation::Mutation(done) if std::mem::discriminant(done) == own)
    });
    let (document, hash) = text.unwrap().changes[0].clone();
    let doc = w.doc(&document).unwrap();
    let change = doc.get_change_by_hash(&hash).unwrap();
    let itself = (change.start_op().get(), change.actor_id().to_hex_string());
    for (at, id) in ids.iter().enumerate() {
        let mut action = known[0].clone();
        action.id = id.clone();
        action.operation = crate::Operation::Revert {
            reverted: vec![id.clone(), ids[(at + 1) % count].clone()],
            kind: crate::RevertKind::Revert,
            copied: vec![crate::CopiedRun {
                document: document.clone(),
                from: itself.clone(),
                made: itself.clone(),
                count: u64::MAX,
            }],
            passed: Vec::new(),
            purged: false,
        };
        let commit = Commit {
            action: &action,
            writes: Vec::new(),
            index: Vec::new(),
            redact: Vec::new(),
        };
        w.store.commit(&commit).unwrap();
    }
    ids
}

#[test]
fn stored_reverts_that_name_themselves_or_each_other_end_every_walk() {
    for count in [1, 2, 3] {
        let Asked { base, ids } = asked();
        let mut w = opened(&base);
        let tangled = tangled(&mut w, count);
        let person = Actor::Person(PersonId::new("benni"));
        let _ = w.revert(&person, &tangled);
        assert_eq!(w.revert(&person, &ids).unwrap().went.len(), 1);
        assert!(w.undo(&person).unwrap().is_some());
    }
}
