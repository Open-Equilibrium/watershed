use super::*;
use liquid_core::Place;

const PLAIN: &str = r#"import { app, connection } from "liquid:app";

export default app({
  connections: { tickets: connection() },
  queries: {},
  actions: {},
});
"#;

const OWNER: &str = r#"import { app, table, text } from "liquid:app";

export default app({
  tables: { habits: table("Habits", { name: text() }) },
  queries: {},
  actions: {},
});
"#;

impl Board {
    fn show(&mut self, page: &PageId, table: &BlockId) -> Result<Applied, Error> {
        let show = AddTableView {
            page: page.clone(),
            after: None,
            table: table.clone(),
            title: String::new(),
            tabs: Vec::new(),
        };
        apply(&mut self.w, show)
    }

    fn move_to(&mut self, page: &PageId, parent: Option<&PageId>) -> Result<Applied, Error> {
        let to = MovePage {
            page: page.clone(),
            parent: parent.cloned(),
            place: Place::Last,
        };
        apply(&mut self.w, to)
    }

    fn save_page(&mut self, page: &PageId, with: Copied) -> PageId {
        let save = DuplicatePage {
            id: None,
            page: page.clone(),
            template: true,
            with,
        };
        page_of(created(&mut self.w, save))
    }

    fn within(&mut self, parent: &PageId, title: &str) -> PageId {
        let create = CreatePage {
            table: None,
            id: None,
            area: self.area.clone(),
            parent: Some(parent.clone()),
            title: title.into(),
        };
        page_of(created(&mut self.w, create))
    }

    fn owner_of(&mut self, table: &BlockId) -> Option<PageId> {
        let tables = self.w.every_table().unwrap();
        let entry = tables.into_iter().find(|entry| entry.id == *table);
        entry.unwrap().template
    }

    fn copy_view(&mut self, from: &PageId, kind: BlockKind, to: &PageId) -> Result<Applied, Error> {
        let views = self.w.views(from, 0, usize::MAX).unwrap();
        let view = views.into_iter().find(|view| view.kind == kind).unwrap();
        let copy = CopyBlock {
            page: to.clone(),
            after: None,
            source: from.clone(),
            view: view.id,
        };
        apply(&mut self.w, copy)
    }
}

#[test]
fn a_template_saved_from_a_page_in_a_template_copies_what_it_uses_of_it() {
    let mut b = Board::new();
    let template = b.save(b.whole());
    let own = b.shown(&template, BlockKind::Database);
    let part = b.within(&template, "Part");
    b.show(&part, &own).unwrap();
    let choices = b.w.template_choices(&part).unwrap().parts;
    let told: Vec<_> = choices
        .iter()
        .map(|part| (part.name.as_str(), part.own, part.always))
        .collect();
    assert_eq!(told, [("Tickets", true, true), ("Epics", true, true)]);

    for with in [Copied::default(), copied(&[(&own, true)], false)] {
        let nested = b.save_page(&part, with);
        let tickets = b.shown(&nested, BlockKind::Database);
        assert_eq!(b.owner_of(&tickets), Some(nested.clone()));
        let epics = b.linked(&tickets).unwrap();
        assert_eq!(b.owner_of(&epics), Some(nested.clone()));
        assert!(b.w.template_preview(&nested).unwrap().shared.is_empty());
    }
    assert!(b.w.template_choices(&template).unwrap().parts.is_empty());
}

#[test]
fn a_chart_or_a_copy_of_a_table_does_not_carry_a_template_out() {
    let mut b = Board::new();
    let template = b.save(b.whole());
    let area = b.area.clone();
    let notes = page(&mut b.w, &area, "Notes");
    for kind in [BlockKind::Chart, BlockKind::Calculation] {
        let refused = b.copy_view(&template, kind.clone(), &notes);
        assert_eq!(refused.unwrap_err(), Error::NotAllowed, "{kind:?}");
        b.copy_view(&template, kind, &template).unwrap();
    }
    let own = b.shown(&template, BlockKind::Database);
    let duplicate = |page: &PageId| DuplicateTable {
        page: page.clone(),
        after: None,
        table: own.clone(),
        name: "Tickets".into(),
        tabs: Vec::new(),
        id: None,
    };
    let refused = apply(&mut b.w, duplicate(&notes)).unwrap_err();
    assert_eq!(refused, Error::NotAllowed);
    apply(&mut b.w, duplicate(&template)).unwrap();
    assert!(b.w.views(&notes, 0, usize::MAX).unwrap().is_empty());
}

#[test]
fn a_formula_reads_the_tables_of_a_template_only_in_it() {
    let mut b = Board::new();
    let template = b.save(b.whole());
    let own = b.shown(&template, BlockKind::Database);
    let formula = format!("COUNTA({{{own}.{}}})", b.title);
    let (area, epics) = (b.area.clone(), b.epics.clone());
    let notes = page(&mut b.w, &area, "Notes");
    for (page, table, allowed) in [(&notes, &epics, false), (&template, &own, true)] {
        let (calculation, line) = calculation(&mut b.w, page);
        let (text, _) = section(&mut b.w, page, None, "Open: ");
        let computed = field(&mut b.w, table, "Open", Kind::Formula);
        let sets = [
            SetLine {
                page: page.clone(),
                block: calculation,
                line,
                setup: LineSetup {
                    formula: formula.clone(),
                    ..LineSetup::default()
                },
            },
            SetFieldFormula {
                block: table.clone(),
                field: computed,
                formula: formula.clone(),
            },
            EditSection {
                page: page.clone(),
                block: text,
                edits: vec![SectionEdit::Value {
                    at: 6,
                    formula: formula.clone(),
                }],
            },
        ];
        for set in sets {
            let done = apply(&mut b.w, set.clone()).map(drop);
            let expected = if allowed {
                Ok(())
            } else {
                Err(Error::NotAllowed)
            };
            assert_eq!(done, expected, "{set:?}");
        }
    }
}

#[test]
fn an_app_shown_in_and_outside_a_template_stays_off_the_tables_of_it() {
    let (w, area, page) = app_workspace();
    let mut b = Board::on(w, area, page);
    let area = b.area.clone();
    let template = b.save(b.whole());
    let own = b.shown(&template, BlockKind::Database);
    let notes = common::page(&mut b.w, &area, "Notes");
    let shown = |page: &PageId, app: &BlockId| AddAppView {
        page: page.clone(),
        after: None,
        app: app.clone(),
        title: String::new(),
    };
    let bind = |page: &PageId, app: &BlockId| BindAppConnection {
        page: page.clone(),
        block: app.clone(),
        alias: "tickets".into(),
        table: own.clone(),
    };
    let (both, _) = create_app(&mut b.w, &notes, PLAIN);
    apply(&mut b.w, shown(&template, &both)).unwrap();
    let refused = apply(&mut b.w, bind(&template, &both)).unwrap_err();
    assert_eq!(refused, Error::NotAllowed);
    let draft = SetAppDraftConnection {
        page: template.clone(),
        block: both.clone(),
        alias: "tickets".into(),
        table: own.clone(),
    };
    assert_eq!(apply(&mut b.w, draft).unwrap_err(), Error::NotAllowed);

    let (inside, _) = create_app(&mut b.w, &template, PLAIN);
    apply(&mut b.w, bind(&template, &inside)).unwrap();
    let (holder, _) = create_app(&mut b.w, &template, OWNER);
    for app in [&inside, &holder] {
        let refused = apply(&mut b.w, shown(&notes, app)).unwrap_err();
        assert_eq!(refused, Error::NotAllowed);
    }
}

#[test]
fn a_page_leaves_a_template_unless_it_uses_the_tables_of_it() {
    let mut b = Board::new();
    let template = b.save(b.whole());
    let own = b.shown(&template, BlockKind::Database);
    let area = b.area.clone();
    let notes = page(&mut b.w, &area, "Notes");
    b.move_to(&notes, Some(&template)).unwrap();
    let below = b.within(&notes, "Below");
    let shared = b.epics.clone();
    b.show(&below, &shared).unwrap();
    b.move_to(&notes, None).unwrap();
    b.move_to(&notes, Some(&template)).unwrap();
    let view = b.show(&below, &own).unwrap();
    let refused = b.move_to(&notes, None).unwrap_err();
    assert_eq!(
        refused,
        Error::Refused("this Page or one below it uses a Table of its template".into())
    );
    b.move_to(&below, Some(&template)).unwrap();
    b.move_to(&notes, None).unwrap();
    b.w.revert(&owner(), &[view.action]).unwrap();
    b.move_to(&below, None).unwrap();
}
