use std::collections::BTreeSet;

use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, ObjType, ROOT, ReadDoc};

use super::before::from_before;
use super::{Chance, Flaky, apply, new_page};
use crate::{
    Action, ActionId, Actor, BlockId, Document, Error, Joined, MemoryStore, Mutation, Operation,
    Origin, PageId, Permission, PersonId, Place, RoleSetup, SourceId, Store, Workspace,
    copies::Copies, entry_map, inverse, joined, model, root_map,
};

fn device() -> ActorId {
    ActorId::random()
}

fn everything(before: bool) -> Vec<(Document, Vec<u8>)> {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let table = BlockId::new().unwrap();
    let create = Mutation::CreateTable {
        id: Some(table.clone()),
        area: area.clone(),
        name: "Trips".into(),
    };
    apply(&mut workspace, create).unwrap();
    let mut store = workspace.into_store();
    let held = [
        Document::Workspace,
        Document::Area(area),
        Document::Page(page),
        Document::Table(table),
    ];
    let mut all: Vec<_> = held
        .into_iter()
        .map(|document| {
            let bytes = store.chunks(&document).unwrap().concat();
            (document, bytes)
        })
        .collect();
    for document in [
        Document::App(BlockId::new().unwrap()),
        Document::Source(SourceId::new().unwrap()),
        Document::Code(BlockId::new().unwrap()),
    ] {
        let mut doc = root_map::document(root_map::names(&document), &device());
        doc.put(ROOT, "name", "Held").unwrap();
        all.push((document, doc.save()));
    }
    if before {
        for (_, bytes) in &mut all {
            *bytes = from_before(bytes, &[]);
        }
    }
    all
}

fn record<S: Store>(workspace: &mut Workspace<S>, document: &Document) {
    let action = Action {
        id: ActionId::new().unwrap(),
        actor: Actor::Person(PersonId::new("benni")),
        origin: Origin::Ui,
        permission: Permission::Owner,
        operation: Operation::Mutation(Mutation::CreateArea {
            id: None,
            name: String::new(),
        }),
        changes: Vec::new(),
        heads: Vec::new(),
        at: 0,
        approver: None,
        quiet: false,
    };
    let touched = std::slice::from_ref(document);
    workspace
        .record(action, touched, Vec::new(), Vec::new())
        .unwrap();
}

fn orders(count: usize) -> Vec<Vec<usize>> {
    if count == 0 {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for order in orders(count - 1) {
        for at in 0..count {
            let mut order = order.clone();
            order.insert(at, count - 1);
            all.push(order);
        }
    }
    all
}

fn keys(doc: &AutoCommit, name: &str) -> BTreeSet<String> {
    doc.keys(model::top(doc, name).unwrap()).collect()
}

#[test]
fn first_entries_of_two_and_three_devices_all_stay_in_every_order() {
    for seed in 0..48 {
        let mut chance = Chance(seed);
        let base = everything(seed % 4 != 0);
        let mut made: Vec<(usize, &'static str, String)> = Vec::new();
        let mut devices = Vec::new();
        for _ in 0..2 + seed % 2 {
            let mut workspace = Workspace::open(MemoryStore::holding(base.clone())).unwrap();
            for _ in 0..1 + chance.below(12) {
                let at = chance.below(base.len());
                let names = root_map::names(&base[at].0);
                if names.is_empty() {
                    continue;
                }
                let name = names[chance.below(names.len())];
                let id = BlockId::new().unwrap().to_string();
                let doc = workspace.doc(&base[at].0).unwrap();
                let map = model::top(doc, name).unwrap();
                match chance.below(2) {
                    0 => drop(doc.put_object(&map, &id, ObjType::Map).unwrap()),
                    _ => doc.put(&map, &id, true).unwrap(),
                }
                record(&mut workspace, &base[at].0);
                if chance.below(4) == 0 {
                    workspace = Workspace::open(workspace.into_store()).unwrap();
                }
                made.push((at, name, id));
            }
            devices.push(workspace.into_store());
        }
        for (at, (document, _)) in base.iter().enumerate() {
            let mut heads = BTreeSet::new();
            for order in orders(devices.len()) {
                let chunks = |device: &mut MemoryStore| device.chunks(document).unwrap().concat();
                let mut merged = model::load(&chunks(&mut devices[order[0]]), &device()).unwrap();
                for other in &order[1..] {
                    let mut other = model::load(&chunks(&mut devices[*other]), &device()).unwrap();
                    merged.merge(&mut other).unwrap();
                }
                let merged = model::load(&merged.save(), &device()).unwrap();
                for (_, name, id) in made.iter().filter(|(found, ..)| *found == at) {
                    assert!(
                        keys(&merged, name).contains(id),
                        "{seed}: {document:?} {name}"
                    );
                }
                heads.insert(merged.clone().get_heads());
            }
            assert_eq!(heads.len(), 1, "{seed}: {document:?}");
        }
    }
}

fn role(name: &str) -> Mutation {
    Mutation::CreateRole {
        setup: RoleSetup {
            name: name.into(),
            grants: Vec::new(),
            sensitive: Vec::new(),
        },
    }
}

fn role_names(store: MemoryStore) -> Vec<String> {
    let mut workspace = Workspace::open(store).unwrap();
    let roles = workspace.roles().unwrap().into_iter();
    let own = roles.filter(|role| role.template.is_none());
    own.map(|role| role.setup.name).collect()
}

fn merged(devices: Vec<MemoryStore>) -> MemoryStore {
    let document = Document::Workspace;
    let chunks = devices
        .into_iter()
        .flat_map(|mut device| device.chunks(&document).unwrap());
    let bytes = chunks.collect::<Vec<_>>().concat();
    MemoryStore::holding(vec![(document, bytes)])
}

#[test]
fn the_first_roles_two_devices_add_at_once_both_stay() {
    let start = MemoryStore::holding(everything(true));
    let devices = ["Reviewer", "Writer"].map(|name| {
        let mut device = Workspace::open(start.clone()).unwrap();
        apply(&mut device, role(name)).unwrap();
        device.into_store()
    });
    let mut names = role_names(merged(devices.to_vec()));
    names.sort();
    assert_eq!(names, ["Reviewer", "Writer"]);
}

#[test]
fn a_first_role_taken_back_leaves_the_one_of_another_device() {
    let start = MemoryStore::holding(everything(true));
    let mut here = Workspace::open(start.clone()).unwrap();
    apply(&mut here, role("Reviewer")).unwrap();
    let person = Actor::Person(PersonId::new("benni"));
    here.undo(&person).unwrap().unwrap();
    let mut there = Workspace::open(start).unwrap();
    apply(&mut there, role("Writer")).unwrap();
    let both = [here.into_store(), there.into_store()];
    assert_eq!(role_names(merged(both.to_vec())), ["Writer"]);
}

#[test]
fn a_fixed_change_is_no_step_of_the_history_and_reading_writes_nothing() {
    let mut store = MemoryStore::holding(everything(true));
    let before = store.chunks(&Document::Workspace).unwrap();
    let mut workspace = Workspace::open(store).unwrap();
    workspace.migrate_links().unwrap();
    let held = workspace.store.chunks(&Document::Workspace).unwrap();
    assert_ne!(before, held);
    workspace.roles().unwrap();
    let mut workspace = Workspace::open(workspace.into_store()).unwrap();
    workspace.roles().unwrap();
    assert_eq!(held, workspace.store.chunks(&Document::Workspace).unwrap());

    let applied = apply(&mut workspace, role("Reviewer")).unwrap();
    let history = workspace.history(None, 10).unwrap();
    assert_eq!(history.len(), 1);
    let [(document, made)] = &history[0].changes[..] else {
        panic!("one change: {:?}", history[0].changes)
    };
    assert_eq!(
        (document, &applied.action),
        (&Document::Workspace, &history[0].id)
    );
    assert!(!root_map::is_fixed(made));
    let doc = workspace.doc(&Document::Workspace).unwrap();
    assert_eq!(doc.get_heads(), [*made]);
}

#[test]
fn maps_added_on_loading_leave_what_rests_in_memory() {
    let base = everything(true);
    let (page, table) = (base[2].0.clone(), base[3].0.clone());
    let Document::Table(id) = table.clone() else {
        panic!("a Table: {table:?}")
    };
    let store = Flaky {
        inner: MemoryStore::holding(base),
        ..Flaky::default()
    };
    let mut workspace = Workspace::open(store).unwrap();
    let read = |workspace: &mut Workspace<Flaky>| {
        workspace.store.chunk_reads = 0;
        workspace.doc(&page).unwrap();
        let stamp = workspace.table_index(&id).unwrap().1.stamp;
        workspace.rest_unkept(|_| false);
        (workspace.store.chunk_reads, stamp)
    };
    let (_, stamp) = read(&mut workspace);
    for document in [&page, &table] {
        assert!(!workspace.docs[document].added.is_empty(), "{document:?}");
    }
    assert_eq!(read(&mut workspace), (0, stamp));

    let add = Mutation::AddRow {
        block: id.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    apply(&mut workspace, add).unwrap();
    assert!(workspace.docs[&table].added.is_empty());
    let (loads, changed) = read(&mut workspace);
    assert_eq!(loads, 0);
    assert_ne!(changed, stamp);
    assert_eq!(read(&mut workspace), (0, changed));
}

#[test]
fn neither_undo_nor_an_older_version_removes_a_map() {
    let table = Document::Table(BlockId::new().unwrap());
    let mut doc = model::document(&device());
    doc.put(ROOT, "name", "Trips").unwrap();
    doc.commit().unwrap();
    let then = doc.get_heads();
    let blocks = doc.put_object(ROOT, "blocks", ObjType::Map).unwrap();
    model::insert_in(&mut doc, &blocks, "a", &[]).unwrap();
    let first = doc.commit().unwrap();
    let first = doc.get_change_by_hash(&first).unwrap();
    assert_eq!(
        root_map::complete(&mut doc, root_map::TABLE).unwrap(),
        ["views"]
    );

    let mut undone = doc.clone();
    let taken = inverse::take_back(&mut undone, &table, &[first], &Copies::none()).unwrap();
    assert!(taken.is_ok());
    assert_eq!(model::top(&undone, "blocks").unwrap(), blocks);
    assert!(keys(&undone, "blocks").is_empty());

    model::insert(&mut doc, "views", "b", &[]).unwrap();
    doc.commit().unwrap();
    let views = model::top(&doc, "views").unwrap();
    inverse::restore(&mut doc, &table, then).unwrap();
    assert_eq!(model::top(&doc, "blocks").unwrap(), blocks);
    assert_eq!(model::top(&doc, "views").unwrap(), views);
    assert!(keys(&doc, "blocks").is_empty() && keys(&doc, "views").is_empty());
}

#[test]
#[should_panic(expected = "makes its root map surprises on first use")]
fn a_root_map_made_any_other_way_is_refused() {
    let mut workspace = Workspace::open(MemoryStore::holding(everything(true))).unwrap();
    let doc = workspace.doc(&Document::Workspace).unwrap();
    doc.put_object(ROOT, "surprises", ObjType::Map).unwrap();
    record(&mut workspace, &Document::Workspace);
}

#[test]
#[should_panic(expected = "makes the map notes of an older entry on first use")]
fn a_map_an_entry_gets_later_is_refused() {
    let base = everything(true);
    let page = base[2].0.clone();
    let mut workspace = Workspace::open(MemoryStore::holding(base)).unwrap();
    let doc = workspace.doc(&page).unwrap();
    model::insert(doc, "blocks", "a", &[]).unwrap();
    record(&mut workspace, &page);
    let doc = workspace.doc(&page).unwrap();
    let entry = model::live(doc, "blocks", "a").unwrap();
    doc.put_object(&entry, "notes", ObjType::Map).unwrap();
    record(&mut workspace, &page);
}

#[test]
fn entries_from_before_get_their_maps_when_migrated() {
    let mut base = everything(true);
    let page: PageId = match &base[2].0 {
        Document::Page(page) => page.clone(),
        other => panic!("a Page: {other:?}"),
    };
    let table = base[3].0.key().replace("table/", "");
    let mut doc = root_map::document(root_map::PAGE, &device());
    model::insert(&mut doc, "blocks", "file", &[("kind", "media")]).unwrap();
    let shown = [("table", table.as_str()), ("sort", "a0")];
    model::insert(&mut doc, "views", "shown", &shown).unwrap();
    base[2].1 = doc.save();
    let mut workspace = Workspace::open(MemoryStore::holding(base)).unwrap();
    let doc = workspace.page_doc(&page).unwrap();
    let file = model::live(doc, "blocks", "file").unwrap();
    let view = model::live(doc, "views", "shown").unwrap();
    assert!(model::child(doc, &file, "elements").is_some());
    assert!(model::child(doc, &view, "tabs").is_some());
    assert_eq!(doc.pending_ops(), 0);
    assert!(!entry_map::complete(doc).unwrap());
}

#[test]
fn the_fixed_changes_are_the_same_bytes_for_ever() {
    let every = [
        root_map::WORKSPACE,
        root_map::AREA,
        root_map::PAGE,
        root_map::TABLE,
        root_map::APP,
        root_map::SOURCE,
    ];
    let mut names: Vec<&str> = every.concat();
    names.sort_unstable();
    names.dedup();
    let row = root_map::begin(
        root_map::seed("row-page/table/row"),
        &[("table", "table"), ("row", "row")],
        root_map::PAGE,
    )
    .unwrap()
    .get_heads();
    let hash = |name: &str| {
        let doc = &mut root_map::document(&[], &device());
        doc.load_incremental(&root_map::chunk(&[name])).unwrap();
        doc.get_heads()[0].to_string()
    };
    let made: Vec<String> = names
        .iter()
        .map(|name| format!("{name} {}", hash(name)))
        .chain([format!("a row Page {}", row[0])])
        .collect();
    assert_eq!(
        made,
        include_str!("fixed-changes.txt")
            .lines()
            .collect::<Vec<_>>()
    );
}

#[test]
fn tables_two_devices_add_to_one_view_at_once_both_stay() {
    let mut here = root_map::document(root_map::PAGE, &device());
    let view = model::insert(&mut here, "views", "shown", &[]).unwrap();
    let mut there = model::load(&here.save(), &device()).unwrap();
    let [first, a, b] = std::array::from_fn(|_| BlockId::new().unwrap());
    for (doc, added) in [(&mut here, &a), (&mut there, &b)] {
        let after = Joined {
            tables: vec![first.clone(), added.clone()],
            ..Joined::default()
        };
        joined::write(doc, &view, None, &after).unwrap();
    }
    here.merge(&mut there).unwrap();
    let shown: BTreeSet<BlockId> = joined::read(&here, &view)
        .unwrap()
        .tables
        .into_iter()
        .collect();
    assert_eq!(shown, BTreeSet::from([first, a, b]));
}

#[test]
fn a_document_with_another_change_under_a_fixed_author_is_refused_and_never_opened() {
    let author = ActorId::from(&root_map::seed("root/roles")[..]);
    let mut forged = model::document(&author);
    forged.put(ROOT, "owner", "benni").unwrap();
    let mut base = everything(true);
    base[0].1.extend(forged.save());
    let opened = Workspace::open(MemoryStore::holding(base));
    assert!(matches!(opened, Err(Error::Document(_))));
}
