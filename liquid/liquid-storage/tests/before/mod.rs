use liquid_core::{
    Action, BlockId, BlockKind, Cell, Element, Found, Frame, GroupUnit, INDEX_VERSION, InkColor,
    Layout, Mutation, Operation, PageId, RowQuery, Shape, Store as _, TabSetup,
};

use crate::common::{Replica, apply, edit, owner};
use crate::tidy::{count, step};
use crate::{keyed, reopen, store};

const FILE: &str = "tests/fixtures/workspace-schema-6.db";
const EDITS: usize = 380;

fn schema_6() {
    let db = keyed();
    db.execute_batch(&format!("ATTACH '{FILE}' AS file KEY ''"))
        .unwrap();
    db.query_row("SELECT sqlcipher_export('main', 'file')", [], |_| Ok(()))
        .unwrap();
    db.execute_batch("PRAGMA user_version = 6").unwrap();
}

struct Old {
    actions: Vec<Action>,
    lisbon: PageId,
    porto: PageId,
    text: BlockId,
    places: BlockId,
    trips: BlockId,
}

fn named(db: &mut Replica, name: &str) -> BlockId {
    let tables = db.tables().unwrap();
    let found = tables.into_iter().find(|table| table.name == name);
    found.unwrap().id
}

impl Old {
    fn of(db: &mut Replica) -> Self {
        let actions = db.history(None, usize::MAX).unwrap();
        let area = db.areas().unwrap().remove(0).id;
        let lisbon = db.pages(&area).unwrap().remove(0).id;
        let porto = actions.iter().find_map(|action| match &action.operation {
            Operation::Mutation(Mutation::DeletePage { page }) => Some(page.clone()),
            _ => None,
        });
        Self {
            text: shown(db, &lisbon, BlockKind::Section),
            places: named(db, "Places"),
            trips: named(db, "Trips"),
            porto: porto.unwrap(),
            actions,
            lisbon,
        }
    }

    fn revert(&self, db: &mut Replica, what: fn(&Mutation) -> bool) {
        let mut actions = self.actions.iter();
        let action = actions.find(
            |action| matches!(&action.operation, Operation::Mutation(mutation) if what(mutation)),
        );
        db.revert(&owner(), &[action.unwrap().id.clone()]).unwrap();
    }

    fn trips_follow_places(&self, db: &mut Replica) -> bool {
        let every = RowQuery {
            sorts: vec![],
            filters: vec![],
            unit: GroupUnit::default(),
            within: Vec::new(),
            start: 0,
            limit: 1,
            search: None,
            totals: vec![],
            empty_groups: None,
        };
        let rename = Mutation::SetCell {
            block: self.places.clone(),
            row: db.rows(&self.places, &every).unwrap().rows.remove(0).id,
            field: db.database(&self.places).unwrap().unwrap().fields[0]
                .id
                .clone(),
            value: Cell::Text("Faro".into()),
        };
        apply(db, rename);
        let found = db.search("faro", Found::Row, 9).unwrap().len();
        db.undo(&owner()).unwrap().unwrap();
        found == 2
    }

    fn check(&self, db: &mut Replica) {
        let history = db.history(None, usize::MAX).unwrap();
        assert!(history.ends_with(&self.actions));

        assert!(self.trips_follow_places(db));
        self.revert(db, |done| matches!(done, Mutation::SetFieldLink { .. }));
        assert!(!self.trips_follow_places(db));
        db.undo(&owner()).unwrap().unwrap();
        assert!(self.trips_follow_places(db));

        let tree = db.capabilities().unwrap().unwrap();
        let [everyday] = &tree.sets[..] else {
            panic!("one Set: {:?}", tree.sets)
        };
        assert_eq!(everyday.skills, [tree.skills[0].page.clone()]);
        assert_eq!(tree.default_set.as_ref(), Some(&everyday.id));

        let views = db.views(&self.lisbon, 0, 9).unwrap();
        let view = views.iter().find(|view| view.block == self.trips).unwrap();
        let tab = Mutation::AddTab {
            page: self.lisbon.clone(),
            view: view.id.clone(),
            after: None,
            setup: Box::new(TabSetup::of(Layout::Board)),
        };
        apply(db, tab);
        let file = shown(db, &self.lisbon, BlockKind::Media);
        let draw = Mutation::EditDrawing {
            page: self.lisbon.clone(),
            block: file,
            add: vec![rectangle()],
            change: vec![],
            remove: vec![],
        };
        apply(db, draw);

        self.revert(db, |done| matches!(done, Mutation::DeletePage { .. }));
        let text = shown(db, &self.porto, BlockKind::Section);
        assert_eq!(said(db, &self.porto, &text), "Too far");
    }
}

fn rectangle() -> Element {
    Element {
        frame: Frame {
            x: 1.0,
            y: 1.0,
            width: 9.0,
            height: 9.0,
            rotation: 0.0,
        },
        color: InkColor::Data1,
        width: 1,
        doc_page: 0,
        content: liquid_core::Content::Shape {
            shape: Shape::Rectangle,
            seed: 7,
        },
        binding: liquid_core::Binding::default(),
        replaces: None,
    }
}

fn shown(db: &mut Replica, page: &PageId, kind: BlockKind) -> BlockId {
    let views = db.views(page, 0, 9).unwrap();
    let found = views.into_iter().find(|view| view.kind == kind);
    found.unwrap().block
}

fn said(db: &mut Replica, page: &PageId, block: &BlockId) -> String {
    let paragraphs = db.section(page, block).unwrap().unwrap();
    paragraphs.iter().map(|one| one.text()).collect()
}

#[test]
fn a_workspace_of_schema_6_goes_through_every_migration_in_one_open() {
    schema_6();
    assert!(store().index_version().unwrap() < INDEX_VERSION);
    let mut db = reopen();
    let old = Old::of(&mut db);
    drop(db);
    assert_eq!(count("PRAGMA user_version"), 7);
    assert_eq!(store().index_version().unwrap(), INDEX_VERSION);
    old.check(&mut reopen());
}

#[test]
fn a_migration_interrupted_anywhere_ends_after_the_older_actions_were_packed() {
    for stopped in ["workspace", "area/%", "page/%", "%"] {
        schema_6();
        drop(store());
        keyed()
            .execute_batch(&format!(
                "CREATE TRIGGER stop BEFORE INSERT ON chunks
                 WHEN NEW.document LIKE '{stopped}' AND NOT EXISTS (SELECT 1 FROM device)
                 BEGIN SELECT RAISE(ABORT, 'stopped'); END"
            ))
            .unwrap();
        let mut db = reopen();
        db.remember("the disk", Some("works again")).unwrap();
        let old = Old::of(&mut db);
        for at in 0..EDITS {
            apply(&mut db, edit(&old.lisbon, &old.text, 11 + at, 0, "!"));
        }
        while step(&mut db).unwrap() {}
        let mut sql = db.into_store();
        assert!(sql.index_version().unwrap() < INDEX_VERSION, "{stopped}");
        drop(sql);
        let packed = count("SELECT count(*) FROM packed_actions");
        assert!(packed >= old.actions.len() as i64, "{stopped}: {packed}");

        let mut db = reopen();
        old.check(&mut db);
        let text = said(&mut db, &old.lisbon, &old.text);
        assert_eq!(text, format!("Pack light{}", "!".repeat(EDITS)));
        drop(db);
        assert_eq!(store().index_version().unwrap(), INDEX_VERSION, "{stopped}");
        std::fs::remove_file(crate::path()).unwrap();
    }
}
