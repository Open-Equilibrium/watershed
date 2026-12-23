use liquid_core::{
    Actor, Applied, BlockId, Created, Mutation, Origin, PageId, PersonId, Request, SectionEdit,
    Workspace,
};
use liquid_storage::Sqlite;
use std::path::Path;

pub const KEY: [u8; 32] = [7; 32];
pub type Replica = Workspace<Sqlite>;

pub fn owner() -> Actor {
    Actor::Person(PersonId::new("observer"))
}

pub fn apply(db: &mut Replica, mutation: Mutation) -> Applied {
    db.apply(Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation,
    })
    .expect("fixture mutation")
}

pub fn create(path: &Path) -> Replica {
    let store = Sqlite::open(path, &KEY).expect("open replica");
    Workspace::create(PersonId::new("observer"), store).expect("create workspace")
}

pub fn page(db: &mut Replica) -> PageId {
    let trips = Mutation::CreateArea {
        id: None,
        name: "Trips".into(),
    };
    let Some(Created::Area(area)) = apply(db, trips).created else {
        panic!("area")
    };
    let add = Mutation::CreatePage {
        table: None,
        id: None,
        area,
        parent: None,
        title: "Lisbon".into(),
    };
    let Some(Created::Page(page)) = apply(db, add).created else {
        panic!("page")
    };
    page
}

pub fn section(db: &mut Replica, page: &PageId) -> BlockId {
    let add = Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: String::new(),
    };
    let Some(Created::Block { block, .. }) = apply(db, add).created else {
        panic!("section")
    };
    block
}

pub fn edit(page: &PageId, block: &BlockId, at: usize, delete: usize, insert: &str) -> Mutation {
    let splice = SectionEdit::Splice {
        at,
        delete,
        insert: insert.into(),
    };
    Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![splice],
    }
}
