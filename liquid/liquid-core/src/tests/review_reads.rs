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
        w.docs.clear();
        w.work_reverted_with(&ids)
    };
    let known = told(&mut opened(&base)).unwrap();
    assert_eq!(known.as_ref().unwrap().work[0].uses, 1);
    let mut failed = 0;
    for reads in 0.. {
        let mut w = opened(&base);
        w.store.reads_left = Some(reads);
        let first = told(&mut w);
        w.store.reads_left = None;
        if let Ok(first) = first {
            assert_eq!(first, known);
            break;
        }
        failed += 1;
        assert_eq!(told(&mut w).unwrap(), known, "after {reads} reads");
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
