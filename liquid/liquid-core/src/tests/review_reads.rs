use super::*;
use crate::{Cell, OptionId, RowId, TextMark, WorkTaken};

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

#[test]
fn a_read_that_failed_hides_no_work_from_the_next_try() {
    let Asked { base, ids } = asked();
    let told = |w: &mut Workspace<Flaky>| -> Result<Option<WorkTaken>, Error> {
        w.work_reverted_with(&ids)
    };
    let known = told(&mut opened(&base)).unwrap();
    assert_eq!(known.as_ref().unwrap().work[0].uses, 1);
    let mut failed = 0;
    for reads in 0.. {
        let mut w = opened(&base);
        w.store.read_fails_in = Some(reads);
        let first = told(&mut w);
        w.store.read_fails_in = None;
        if let Ok(first) = first {
            assert_eq!(first, known);
            break;
        }
        failed += 1;
        assert_eq!(told(&mut w).unwrap(), known, "after {reads} reads");
        w.docs.clear();
        assert_eq!(
            told(&mut w).unwrap(),
            known,
            "after {reads} reads, read again"
        );
    }
    assert!(failed > 8, "{failed}");
}

fn steps_for(count: usize) -> usize {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let agent = commands::agent(&mut w, Template::CanManage.id());
    let table = commands::table_on(&mut w, &page, "Tasks");
    let add = Mutation::AddField {
        block: table.clone(),
        place: Place::Last,
        name: "State".into(),
        kind: FieldKind::Select,
    };
    let Created::Field(state) = created(&mut w, add) else {
        panic!("a field")
    };
    let rows: Vec<RowId> = (0..2 * count)
        .map(|_| {
            let add = Mutation::AddRow {
                block: table.clone(),
                place: Place::Last,
                cells: Vec::new(),
            };
            match created(&mut w, add) {
                Created::Row(row) => row,
                _ => panic!("a row"),
            }
        })
        .collect();
    let mut option = |name: &str| -> (ActionId, OptionId) {
        let add = Mutation::AddOption {
            block: table.clone(),
            field: state.clone(),
            name: name.into(),
            color: 1,
        };
        let added = by(&mut w, &agent, add);
        match added.created {
            Some(Created::Option(option)) => (added.action, option),
            _ => panic!("an option"),
        }
    };
    let ((added, open), (_, done)) = (option("Open"), option("Done"));
    let set = |row: &RowId, option: &OptionId| Mutation::SetCell {
        block: table.clone(),
        row: row.clone(),
        field: state.clone(),
        value: Cell::Options(vec![option.clone()]),
    };
    for row in &rows[..count] {
        apply(&mut w, set(row, &open)).unwrap();
        apply(&mut w, set(row, &done)).unwrap();
    }
    for row in &rows[count..] {
        by(&mut w, &agent, set(row, &open));
    }
    let (told, steps) = work_of(|| w.work_reverted_with(&[added]).unwrap());
    assert_eq!(told, None);
    steps
}

#[test]
fn references_that_are_gone_are_not_compared_with_each_an_agent_wrote() {
    let (few, many) = (steps_for(10), steps_for(40));
    assert!(many < 5 * few, "{few} {many}");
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
        let known = w.work_reverted_with(&ids).unwrap();
        let tangled = tangled(&mut w, count);
        assert_eq!(w.work_reverted_with(&ids).unwrap(), known);
        let person = Actor::Person(PersonId::new("benni"));
        let _ = w.revert(&person, &tangled);
        assert!(w.revert(&person, &ids).is_ok());
        assert!(w.undo(&person).unwrap().is_some());
    }
}

#[test]
fn ten_thousand_undone_undos_are_followed_without_depth() {
    let ids: Vec<ActionId> = (0..10_000).map(|_| ActionId::new().unwrap()).collect();
    let undos: Vec<[ActionId; 1]> = ids.iter().map(|id| [id.clone()]).collect();
    let newest_first = ids[1..].iter().zip(&undos).rev();
    let newest_first = newest_first.map(|(id, undone)| (id, &undone[..]));
    let undone = crate::revision_undo::undone_by(newest_first);
    assert_eq!(undone.len(), 5_000);
    assert!(undone.contains(&ids[0]) && !undone.contains(ids.last().unwrap()));
}

fn moved_lines(count: usize) -> usize {
    let mut doc = new_page_document();
    let blocks = doc.get(ROOT, crate::model::BLOCKS).unwrap().unwrap().1;
    let mut text = |block: &str| {
        let block = doc
            .put_object(&blocks, block, automerge::ObjType::Map)
            .unwrap();
        doc.put_object(&block, crate::model::TEXT, automerge::ObjType::Text)
            .unwrap()
    };
    let (from, into) = (text("from"), text("into"));
    let lines = "go\n".repeat(count);
    doc.splice_text(&from, 0, 0, &lines).unwrap();
    doc.commit();
    doc.splice_text(&from, 0, isize::try_from(lines.len()).unwrap(), "")
        .unwrap();
    doc.splice_text(&into, 0, 0, &lines).unwrap();
    let hash = doc.commit().unwrap();
    let (moves, steps) = work_of(|| crate::review_moves::moves_of(&mut doc, &hash, |_| true));
    let [moved] = moves.moved.as_slice() else {
        panic!("one group of equal lines")
    };
    assert_eq!((moved.cuts.len(), moved.puts.len()), (count, count));
    assert!(!moved.in_doubt);
    steps
}

#[test]
fn thousands_of_equal_lines_that_move_together_are_compared_once_each() {
    let (few, many) = (moved_lines(1_250), moved_lines(5_000));
    assert!(many < 5 * few, "{few} {many}");
}

fn rewritten_parts(count: usize) -> usize {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let agent = commands::agent(&mut w, Template::CanManage.id());
    let text = |at: usize| (0..20).map(move |line| format!("Part {at} line {line}"));
    let text = |at: usize| text(at).collect::<Vec<_>>();
    let mut made = Vec::new();
    for at in 0..count {
        let add = Mutation::AddSection {
            page: page.clone(),
            after: None,
            text: format!("Part {at}"),
            id: None,
        };
        made.push(by(&mut w, &agent, add).action);
        let block = w.views(&page, 0, 1).unwrap().remove(0).block;
        let mut end = 1 + format!("Part {at}").len();
        let mut edits = Vec::new();
        for insert in text(at) {
            let start = end + 1;
            end = start + insert.len();
            let style = crate::TextStyle::Paragraph;
            edits.push(crate::SectionEdit::Split {
                at: start - 1,
                style,
            });
            edits.push(crate::SectionEdit::Splice {
                at: start,
                delete: 0,
                insert,
            });
        }
        let more = Mutation::EditSection {
            page: page.clone(),
            block,
            edits,
        };
        apply(&mut w, more).unwrap();
    }
    let passages = (0..count).map(|at| crate::Passage {
        old: [vec![format!("Part {at}")], text(at)].concat().join("\n\n"),
        new: [vec![format!("Part {at}")], text((at + 1) % count)]
            .concat()
            .join("\n\n"),
    });
    let edit = Mutation::EditPage {
        page,
        read: w.history(None, 1).unwrap().remove(0).id,
        passages: passages.collect(),
        hidden: Vec::new(),
    };
    by(&mut w, &agent, edit);
    let (told, steps) = work_of(|| w.work_reverted_with(&made).unwrap());
    assert_eq!(told, None);
    steps
}

#[test]
fn a_change_that_rewrites_a_hundred_parts_is_read_once_for_all() {
    let (few, many) = (rewritten_parts(25), rewritten_parts(100));
    assert!(many < 5 * few, "{few} {many}");
}
