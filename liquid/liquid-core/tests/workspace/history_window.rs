use liquid_core::{
    ActionId, BlockId, Cell, Error, FieldId, FieldKind, MemoryStore, Mutation, ObjectChange,
    PageId, Paragraph, Purge, Restored, Restoring, RowId, SectionEdit, TextMark, TextStyle,
    VersionDocuments, ViewId,
};

use crate::common::*;

struct Plan {
    w: Workspace,
    page: PageId,
    text: BlockId,
    view: ViewId,
    table: BlockId,
    title: FieldId,
    rows: [RowId; 2],
    then: ActionId,
}

impl Plan {
    fn new() -> Self {
        let (mut w, _, page) = private_page("Launch plan");
        let (text, view) = section(&mut w, &page, None, "Reach 200 visitors.\nBook the hall");
        let (table, _) = table(&mut w, &page, "Tasks");
        let rows = [
            titled(&mut w, &table, "Posters"),
            titled(&mut w, &table, "Flyer"),
        ];
        let title = first_field(&mut w, &table);
        let mut plan = Self {
            w,
            page,
            text,
            view,
            table,
            title,
            rows,
            then: ActionId::new().unwrap(),
        };
        plan.then = plan.edit(SectionEdit::Style {
            at: 20,
            style: TextStyle::Todo { done: false },
        });
        plan
    }

    fn act(&mut self, mutation: Mutation) -> ActionId {
        apply(&mut self.w, mutation).unwrap().action
    }

    fn edit(&mut self, edit: SectionEdit) -> ActionId {
        self.act(Mutation::EditSection {
            page: self.page.clone(),
            block: self.text.clone(),
            edits: vec![edit],
        })
    }

    fn name(&mut self, row: usize, name: &str) {
        let (table, row, title) = (
            self.table.clone(),
            self.rows[row].clone(),
            self.title.clone(),
        );
        set_cell(&mut self.w, &table, &row, &title, Cell::Text(name.into()));
    }

    fn told(&mut self) -> Restoring {
        asked(self.restore(None))
    }

    fn restore(&mut self, mark: Option<&str>) -> Restored {
        let at = (&self.page, &self.then);
        self.w.restore_told(&owner(), at, false, mark).unwrap()
    }

    fn state(&mut self) -> (Vec<Vec<String>>, Vec<Cell>, String) {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        let cells = rows.iter().map(|row| row.cells[0].1.clone()).collect();
        let records = serde_json::to_string(&self.w.history(None, 100).unwrap()).unwrap();
        (texts(&mut self.w, &self.page), cells, records)
    }

    fn marked(&mut self, to: &ActionId, of: &[ActionId]) -> Vec<Vec<String>> {
        let version = self.w.version_documents(&self.page, to, of);
        self.sections(version.unwrap())
    }

    fn sections(&self, (documents, changes): VersionDocuments) -> Vec<Vec<String>> {
        let mut shown = Workspace::open(MemoryStore::holding(documents)).unwrap();
        let views = shown.views(&self.page, 0, 99).unwrap().into_iter();
        let blocks: Vec<BlockId> = views.map(|view| view.block).collect();
        assert_eq!(
            blocks.contains(&self.table),
            shown.database(&self.table).unwrap().is_some()
        );
        for change in changes {
            assert!(blocks.contains(&change.place.block.unwrap()));
        }
        let sections = blocks
            .iter()
            .filter_map(|block| shown.section(&self.page, block).unwrap());
        sections.map(|all| all.iter().map(told).collect()).collect()
    }
}

fn asked(restored: Restored) -> Restoring {
    let Restored::Asks(told) = restored else {
        panic!("it asks")
    };
    told
}

fn told(paragraph: &Paragraph) -> String {
    let runs = paragraph.runs.iter().map(|run| match run.marks.last() {
        Some(TextMark::Added) => format!("[+{}]", run.text),
        Some(TextMark::Removed) => format!("[-{}]", run.text),
        Some(TextMark::Was) => format!("({})", run.text),
        _ => run.text.clone(),
    });
    runs.collect()
}

type Line<'a> = (&'a str, Option<&'a str>, Option<&'a str>);

fn lines(told: &Restoring) -> Vec<Line<'_>> {
    let changes = told.changes.iter();
    changes
        .map(|change| {
            (
                change.kind.as_str(),
                change.before.as_deref(),
                change.after.as_deref(),
            )
        })
        .collect()
}

#[test]
fn restore_tells_all_it_would_change_and_asks_again_after_a_change_in_between() {
    let mut plan = Plan::new();
    assert_eq!(plan.told(), Restoring::default());
    plan.edit(SectionEdit::Splice {
        at: 7,
        delete: 3,
        insert: "400".into(),
    });
    plan.edit(SectionEdit::Style {
        at: 20,
        style: TextStyle::Todo { done: true },
    });
    let (page, view) = (plan.page.clone(), plan.view.clone());
    plan.act(add_section(&page, Some(&view), "Order the signs"));
    plan.name(0, "Posters, A1");
    let before = plan.state();
    let told = plan.told();
    assert_eq!(plan.state(), before);
    assert_eq!(plan.w.starts().unwrap(), []);
    let mut shown = lines(&told);
    shown.sort_unstable();
    let expected = [
        ("Book the hall", Some("checked"), Some("not checked")),
        ("Name", Some("Posters, A1"), Some("Posters")),
        ("Paragraph", Some("Order the signs"), None),
        (
            "Paragraph",
            Some("Reach 400 visitors."),
            Some("Reach 200 visitors."),
        ),
    ];
    assert_eq!(shown, expected);
    assert!(!told.arranged);
    let named = told
        .changes
        .iter()
        .find(|change| change.kind == "Name")
        .unwrap();
    assert_eq!(
        (&named.name[..], &named.place.row),
        ("Posters", &Some(plan.rows[0].clone()))
    );

    plan.name(1, "Flyer, folded");
    let before = plan.state();
    let Restored::Asks(again) = plan.restore(Some(&told.mark)) else {
        panic!("it asks again")
    };
    assert_eq!(plan.state(), before);
    assert_eq!(again.changes.len(), 5);
    assert_eq!(plan.told().mark, again.mark);
    assert!(matches!(
        plan.restore(Some(&again.mark)),
        Restored::Applied(_)
    ));
    let names = ["Posters", "Flyer"].map(|name| Cell::Text(name.into()));
    let restored = plan.state();
    assert_eq!(
        restored.0,
        [
            vec!["Database"],
            vec!["Reach 200 visitors.", "Book the hall"]
        ]
    );
    assert_eq!(restored.1, names);
}

#[test]
fn an_agent_cannot_write_the_marks_of_a_version() {
    let mark = serde_json::from_str::<TextMark>("\"Added\"");
    assert!(mark.is_err() && serde_json::to_string(&TextMark::Added).is_err());
}

#[test]
fn restore_never_changes_a_look_without_telling_it() {
    let mut plan = Plan::new();
    let heading = |level| SectionEdit::Style {
        at: 0,
        style: TextStyle::Heading(level),
    };
    plan.then = plan.edit(heading(1));
    let second = plan.edit(heading(2));
    let told = plan.told();
    let change = ("Reach 200 visitors.", Some("Heading 2"), Some("Heading 1"));
    assert_eq!((lines(&told), told.arranged), (vec![change], false));
    plan.then = second;
    plan.edit(SectionEdit::Mark {
        start: 1,
        end: 6,
        mark: TextMark::Bold,
    });
    let told = plan.told();
    assert_eq!((lines(&told), told.arranged), (vec![], true));
}

#[test]
fn a_page_whose_earlier_versions_are_deleted_is_not_taken_for_empty() {
    let mut plan = Plan::new();
    plan.edit(SectionEdit::Splice {
        at: 7,
        delete: 3,
        insert: "400".into(),
    });
    plan.name(0, "Hall");
    let older = latest(&mut plan.w);
    let page = plan.page.clone();
    plan.w.purge(&owner(), &Purge::Page(page.clone())).unwrap();
    plan.name(0, "Room");
    let before = plan.state();
    let shown = plan.w.version_documents(&page, &older, &[]);
    assert_eq!(shown.map(drop), Err(Error::NotFound));
    let at = (&page, &older);
    for mark in [None, Some("")] {
        let asked = plan.w.restore_told(&owner(), at, false, mark);
        assert_eq!(asked.map(|_| ()), Err(Error::NotFound));
    }
    assert_eq!(plan.state(), before);
}

fn shown(change: &ObjectChange) -> String {
    let ObjectChange {
        kind,
        before,
        after,
        place,
        ..
    } = change;
    let side = |side: &Option<String>| side.clone().unwrap_or_else(|| "-".into());
    let on = [place.row.is_some(), place.field.is_some()];
    let on = match on {
        [true, _] => " of a row",
        [_, true] => " of the Table",
        _ => "",
    };
    assert!(place.block.is_some());
    format!("{kind}{on}: {} > {}", side(before), side(after))
}

type Case = (
    &'static str,
    fn(&mut Plan) -> Vec<ActionId>,
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
);

const CASES: &[Case] = &[
    (
        "a Section moves",
        |plan| {
            let views = plan.w.views(&plan.page, 0, 9).unwrap();
            vec![plan.act(Mutation::MoveViews {
                page: plan.page.clone(),
                first: views[1].id.clone(),
                last: views[1].id.clone(),
                after: None,
            })]
        },
        &[],
        &[],
        &["Reach 200 visitors.", "Book the hall"],
    ),
    (
        "a ticked field becomes text",
        |plan| {
            let table = plan.table.clone();
            let paid = field(&mut plan.w, &table, "Paid", FieldKind::Checkbox);
            let row = plan.rows[0].clone();
            set_cell(&mut plan.w, &table, &row, &paid, Cell::Checkbox(true));
            plan.then = latest(&mut plan.w);
            vec![plan.act(Mutation::SetFieldKind {
                block: table,
                field: paid,
                kind: FieldKind::Text,
                several: false,
            })]
        },
        &[
            "Field of the Table: Paid (Checkbox) > Paid (Text)",
            "Paid of a row: checked > true",
        ],
        &[
            "Field of the Table: Paid (Text) > Paid (Checkbox)",
            "Paid of a row: true > checked",
        ],
        &["Reach 200 visitors.", "Book the hall"],
    ),
    (
        "words come before a full stop",
        |plan| vec![plan.edit(typed(19, " and sponsors"))],
        &["Paragraph: Reach 200 visitors. > Reach 200 visitors and sponsors."],
        &["Paragraph: Reach 200 visitors and sponsors. > Reach 200 visitors."],
        &["Reach 200 visitors [+and sponsors].", "Book the hall"],
    ),
];

fn typed(at: usize, insert: &str) -> SectionEdit {
    SectionEdit::Splice {
        at,
        delete: 0,
        insert: insert.into(),
    }
}

#[test]
fn a_change_its_marks_and_what_restore_would_do_tell_the_same_difference() {
    for (name, change, changed, back, marked) in CASES {
        let mut plan = Plan::new();
        let actions = change(&mut plan);
        let told = plan.w.changes(&actions).unwrap();
        let told: Vec<String> = told.iter().map(shown).collect();
        assert_eq!(told, *changed, "{name}: its change");
        let shown_then = plan.marked(&actions[0], &actions).concat();
        assert_eq!(shown_then, *marked, "{name}: its marks");
        let restoring = plan.told();
        let told: Vec<String> = restoring.changes.iter().map(shown).collect();
        assert_eq!(told, *back, "{name}: restoring");
        assert_eq!(restoring.arranged, back.is_empty(), "{name}: arranged");
        let compared = plan.w.compared_documents(&plan.page, &plan.then).unwrap();
        assert_eq!(compared.1, restoring.changes, "{name}: compared");
        plan.sections(compared);
    }
}
