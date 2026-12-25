#![allow(clippy::unwrap_used)]

#[path = "common/before.rs"]
mod before;
mod common;

use std::collections::{BTreeMap, BTreeSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};
use common::*;
use liquid_core::{
    BlockId, CapabilityKind, CapabilityRef, CapabilitySet, CapabilityTree, CliId, Created,
    Document, Error, FolderId, FolderItem, FolderKind, KeptKind, McpConnects, MemoryStore,
    Mutation, Origin, PageId, Request, SetId, Store, TakenSet, TakenSets, Template, ToolChoice,
    Write,
};

fn done(w: &mut Workspace, mutation: Mutation) {
    apply(w, mutation).unwrap();
}

fn capabilities() -> Workspace {
    let mut w = workspace();
    created(&mut w, Mutation::CreateCapabilities { id: None });
    w
}

fn skill(w: &mut Workspace, name: &str) -> PageId {
    let new = Mutation::NewSkill {
        name: name.into(),
        description: "Checks.".into(),
        by_name: false,
        id: None,
    };
    let Created::Page(page) = created(w, new) else {
        panic!("a Skill")
    };
    page
}

fn new_server(name: &str) -> Mutation {
    Mutation::NewMcpServer {
        name: name.into(),
        connects: McpConnects::Command,
        id: None,
    }
}

fn server(w: &mut Workspace, name: &str) -> BlockId {
    let Created::Code(code) = created(w, new_server(name)) else {
        panic!("an MCP server")
    };
    code
}

fn new_set(name: &str) -> Mutation {
    Mutation::CreateSet {
        name: name.into(),
        id: SetId::new().unwrap(),
    }
}

fn set(w: &mut Workspace, name: &str) -> SetId {
    let Created::Set(set) = created(w, new_set(name)) else {
        panic!("a capability set")
    };
    set
}

fn new_cli(name: &str) -> Mutation {
    Mutation::NewCli {
        name: name.into(),
        command: "gh".into(),
        description: "GitHub.".into(),
        id: CliId::new().unwrap(),
    }
}

fn cli(w: &mut Workspace, name: &str) -> CliId {
    let Created::Cli(cli) = created(w, new_cli(name)) else {
        panic!("a CLI")
    };
    cli
}

fn new_folder(kind: FolderKind, name: &str) -> Mutation {
    Mutation::NewFolder {
        kind,
        name: name.into(),
    }
}

fn folder(w: &mut Workspace, kind: FolderKind, name: &str) -> FolderId {
    let Created::Folder(folder) = created(w, new_folder(kind, name)) else {
        panic!("a folder")
    };
    folder
}

fn switch(set: &SetId, entry: impl Into<Entry>, on: bool) -> Mutation {
    Mutation::SwitchSetEntry {
        set: set.clone(),
        entry: entry.into().0,
        on,
    }
}

struct Entry(CapabilityRef);

impl From<&PageId> for Entry {
    fn from(page: &PageId) -> Self {
        Self(CapabilityRef::Page(page.clone()))
    }
}

impl From<&BlockId> for Entry {
    fn from(code: &BlockId) -> Self {
        Self(CapabilityRef::Code(code.clone()))
    }
}

fn take_over(server: &str) -> Mutation {
    take_over_with(server, TakenSets::default())
}

fn take_over_with(server: &str, sets: TakenSets) -> Mutation {
    let review = "---\nname: review\ndescription: Checks.\n---\n\nRun.\n";
    let skill = [("SKILL.md".to_owned(), review.to_owned())].into();
    Mutation::TakeOver {
        host: "This Mac".into(),
        instructions: BTreeMap::new(),
        skills: if sets.sets.is_empty() {
            BTreeMap::new()
        } else {
            [("review".into(), Some(skill))].into()
        },
        mcp_servers: [(server.into(), Some("{\"command\": \"gh\"}".into()))].into(),
        sets,
    }
}

fn taken(id: &SetId, name: &str, skills: &[&str], servers: &[&str]) -> TakenSet {
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    TakenSet {
        id: id.clone(),
        name: name.into(),
        skills: names(skills),
        servers: names(servers),
        tools: BTreeMap::new(),
    }
}

fn limit(set: &SetId, server: &BlockId, tools: ToolChoice) -> Mutation {
    Mutation::SetTools {
        set: set.clone(),
        server: server.clone(),
        tools,
    }
}

fn selected(tools: &[(&str, bool)]) -> ToolChoice {
    let tools = tools.iter().map(|(name, on)| ((*name).to_owned(), *on));
    ToolChoice::Selected(tools.collect())
}

fn empty_sets(count: usize) -> Vec<TakenSet> {
    let set = |at| taken(&SetId::new().unwrap(), &format!("Set {at}"), &[], &[]);
    (0..count).map(set).collect()
}

fn tree(w: &mut Workspace) -> CapabilityTree {
    w.capabilities().unwrap().unwrap()
}

fn only_set(w: &mut Workspace) -> CapabilitySet {
    let mut sets = tree(w).sets;
    assert_eq!(sets.len(), 1);
    sets.remove(0)
}

fn newest(w: &mut Workspace) -> String {
    entries(w)[0].title.clone()
}

fn area_document(w: &mut Workspace) -> Document {
    Document::Area(w.capabilities_area().unwrap().unwrap())
}

fn area_bytes(store: &mut MemoryStore, area: &Document) -> AutoCommit {
    AutoCommit::load(&store.chunks(area).unwrap().concat()).unwrap()
}

fn with_area(mut store: MemoryStore, area: &Document, doc: &mut AutoCommit) -> MemoryStore {
    let write = Write::Replace {
        document: area.clone(),
        snapshot: doc.save(),
    };
    store.migrate(&[write]).unwrap();
    store
}

fn merged(mut one: MemoryStore, mut other: MemoryStore, area: &Document) -> Workspace {
    let mut doc = area_bytes(&mut one, area);
    doc.merge(&mut area_bytes(&mut other, area)).unwrap();
    Workspace::open(with_area(one, area, &mut doc)).unwrap()
}

fn not_yet_converted(store: &mut MemoryStore) {
    let write = Write::Keep {
        kind: KeptKind::Converted,
        id: "all".into(),
        value: None,
    };
    store.migrate(&[write]).unwrap();
}

fn from_before_sets(mut w: Workspace) -> (MemoryStore, Document) {
    let area = area_document(&mut w);
    let mut store = w.into_store();
    let bytes = store.chunks(&area).unwrap().concat();
    let mut doc = AutoCommit::load(&before::from_before(&bytes, &["sets"])).unwrap();
    let mut store = with_area(store, &area, &mut doc);
    store.index(&[], Some(0)).unwrap();
    not_yet_converted(&mut store);
    (store, area)
}

fn names<const N: usize>(names: [&str; N]) -> BTreeSet<String> {
    names.map(String::from).into()
}

#[test]
fn a_new_entry_is_in_no_set_and_a_rename_keeps_it_where_it_was_put() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let review = skill(&mut w, "review");
    let github = server(&mut w, "github");
    let held = only_set(&mut w);
    assert!(held.skills.is_empty() && held.servers.is_empty());

    done(&mut w, switch(&hiring, &review, true));
    assert_eq!(newest(&mut w), "Added “review” to “Hiring”");
    done(&mut w, switch(&hiring, &github, true));
    assert_eq!(
        apply(&mut w, switch(&hiring, &github, true)),
        Err(Error::NoChange)
    );
    let rename = Mutation::RenameCapability {
        item: CapabilityRef::Page(review.clone()),
        name: "review-pr".into(),
    };
    done(&mut w, rename);
    let held = only_set(&mut w);
    assert_eq!((held.skills, held.servers), (vec![review], vec![github]));
    let exported = w.export_capabilities().unwrap();
    assert_eq!(exported.sets[0].skills, names(["review-pr"]));
    assert_eq!(exported.sets[0].servers, names(["github"]));

    let github = only_set(&mut w).servers.remove(0);
    done(&mut w, switch(&hiring, &github, false));
    assert_eq!(newest(&mut w), "Removed “github.json” from “Hiring”");
    assert!(only_set(&mut w).servers.is_empty());
}

#[test]
fn two_people_who_switch_different_entries_at_once_both_keep_their_switch() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let review = skill(&mut w, "review");
    let github = server(&mut w, "github");
    let area = area_document(&mut w);
    let base = w.into_store();
    let mut one = Workspace::open(base.clone()).unwrap();
    let mut other = Workspace::open(base).unwrap();
    done(&mut one, switch(&hiring, &review, true));
    done(&mut other, switch(&hiring, &github, true));
    let mut both = merged(one.into_store(), other.into_store(), &area);
    let held = only_set(&mut both);
    assert_eq!((held.skills, held.servers), (vec![review], vec![github]));
}

#[test]
fn a_sets_tool_choice_shows_exports_and_undoes_and_stays_while_the_server_is_off() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let github = server(&mut w, "github");
    let asked = limit(&hiring, &github, ToolChoice::ReadOnly);
    assert_eq!(apply(&mut w, asked.clone()), Err(Error::NotFound));
    done(&mut w, switch(&hiring, &github, true));
    assert_eq!(only_set(&mut w).tools, BTreeMap::new());

    let one = selected(&[("read", true), ("write", false)]);
    let two = selected(&[("read", true), ("write", true), ("new", false)]);
    for (choice, title) in [
        (
            ToolChoice::ReadOnly,
            "Limited “github.json” to reading in “Hiring”",
        ),
        (one.clone(), "Chose the tools of “github.json” in “Hiring”"),
        (two.clone(), "Chose the tools of “github.json” in “Hiring”"),
        (one.clone(), "Chose the tools of “github.json” in “Hiring”"),
    ] {
        done(&mut w, limit(&hiring, &github, choice.clone()));
        assert_eq!(newest(&mut w), title);
        assert_eq!(
            only_set(&mut w).tools,
            [(github.clone(), choice.clone())].into()
        );
        let exported = w.export_capabilities().unwrap().sets.remove(0);
        assert_eq!(exported.tools, [("github".to_owned(), choice)].into());
    }
    assert_eq!(
        apply(&mut w, limit(&hiring, &github, one.clone())),
        Err(Error::NoChange)
    );
    w.undo(&owner()).unwrap();
    assert_eq!(
        only_set(&mut w).tools,
        [(github.clone(), two.clone())].into()
    );

    done(&mut w, switch(&hiring, &github, false));
    assert_eq!(only_set(&mut w).tools, BTreeMap::new());
    done(&mut w, switch(&hiring, &github, true));
    assert_eq!(only_set(&mut w).tools, [(github.clone(), two)].into());
    done(&mut w, limit(&hiring, &github, ToolChoice::All));
    assert_eq!(newest(&mut w), "Gave “Hiring” all tools of “github.json”");
    assert_eq!(only_set(&mut w).tools, BTreeMap::new());

    let many: Vec<String> = (0..513).map(|at| format!("t{at}")).collect();
    let many: Vec<_> = many.iter().map(|tool| (tool.as_str(), true)).collect();
    for refused in [
        selected(&many),
        selected(&[("", true)]),
        selected(&[("a\nb", true)]),
    ] {
        assert!(apply(&mut w, limit(&hiring, &github, refused)).is_err());
    }
}

#[test]
fn two_people_who_choose_different_tools_at_once_both_keep_their_choice() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let github = server(&mut w, "github");
    done(&mut w, switch(&hiring, &github, true));
    let start = selected(&[("read", false), ("write", false)]);
    done(&mut w, limit(&hiring, &github, start));
    let area = area_document(&mut w);
    let base = w.into_store();
    let mut one = Workspace::open(base.clone()).unwrap();
    let mut other = Workspace::open(base).unwrap();
    let reads = selected(&[("read", true), ("write", false)]);
    let writes = selected(&[("read", false), ("write", true)]);
    done(&mut one, limit(&hiring, &github, reads));
    done(&mut other, limit(&hiring, &github, writes));
    let mut both = merged(one.into_store(), other.into_store(), &area);
    let kept = selected(&[("read", true), ("write", true)]);
    assert_eq!(only_set(&mut both).tools, [(github, kept)].into());
}

#[test]
fn two_people_who_first_limit_two_servers_of_an_older_set_at_once_both_keep_their_limit() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let [github, mail] = ["github", "mail"].map(|name| server(&mut w, name));
    for server in [&github, &mail] {
        done(&mut w, switch(&hiring, server, true));
    }
    let area = area_document(&mut w);
    let mut store = w.into_store();
    let mut doc = area_bytes(&mut store, &area);
    let (_, sets) = doc.get(ROOT, "sets").unwrap().unwrap();
    let (_, older) = doc.get(&sets, hiring.as_str()).unwrap().unwrap();
    if doc.get(&older, "tools").unwrap().is_some() {
        doc.delete(&older, "tools").unwrap();
    }
    let base = with_area(store, &area, &mut doc);
    let mut one = Workspace::open(base.clone()).unwrap();
    let mut other = Workspace::open(base).unwrap();
    let chosen = selected(&[("read", true), ("write", false)]);
    done(&mut one, limit(&hiring, &github, ToolChoice::ReadOnly));
    done(&mut other, limit(&hiring, &mail, chosen.clone()));
    let mut both = merged(one.into_store(), other.into_store(), &area);
    let kept = [(github, ToolChoice::ReadOnly), (mail, chosen)];
    assert_eq!(only_set(&mut both).tools, kept.into());
}

#[test]
fn a_choice_merged_beyond_the_limit_keeps_the_same_first_tools_everywhere() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let github = server(&mut w, "github");
    done(&mut w, switch(&hiring, &github, true));
    let area = area_document(&mut w);
    let base = w.into_store();
    let many = |start: &str, on: bool| -> BTreeMap<String, bool> {
        (0..300).map(|at| (format!("{start}{at:03}"), on)).collect()
    };
    let [one, other] = [("a", false), ("b", true)].map(|(start, on)| {
        let mut w = Workspace::open(base.clone()).unwrap();
        let tools = ToolChoice::Selected(many(start, on));
        done(&mut w, limit(&hiring, &github, tools));
        w.into_store()
    });
    let mut both = merged(one, other, &area);
    let mut kept = many("b", true);
    kept.extend(many("a", false).into_iter().take(212));
    let kept = ToolChoice::Selected(kept);
    assert_eq!(only_set(&mut both).tools, [(github, kept.clone())].into());

    let exported = both.export_capabilities().unwrap().sets.remove(0);
    let mut fresh = capabilities();
    let sets = vec![TakenSet {
        tools: exported.tools,
        ..taken(&hiring, "Hiring", &[], &["github"])
    }];
    let sets = TakenSets {
        sets,
        ..TakenSets::default()
    };
    done(&mut fresh, take_over_with("github", sets));
    let tools = only_set(&mut fresh).tools;
    assert_eq!(tools.into_values().collect::<Vec<_>>(), [kept]);
}

#[test]
fn deleting_an_entry_takes_it_out_of_every_set_and_undo_brings_it_back() {
    let mut w = capabilities();
    let sets = ["Hiring", "Everyday"].map(|name| set(&mut w, name));
    let review = skill(&mut w, "review");
    let github = server(&mut w, "github");
    for set in &sets {
        done(&mut w, switch(set, &review, true));
        done(&mut w, switch(set, &github, true));
        done(&mut w, limit(set, &github, ToolChoice::ReadOnly));
    }
    let before = tree(&mut w).sets;
    for item in [CapabilityRef::Page(review), CapabilityRef::Code(github)] {
        let mut without = before.clone();
        for set in &mut without {
            match &item {
                CapabilityRef::Page(_) => set.skills.clear(),
                CapabilityRef::Code(_) => {
                    set.servers.clear();
                    set.tools.clear();
                }
            }
        }
        done(&mut w, Mutation::DeleteCapability { item });
        assert_eq!(tree(&mut w).sets, without);
        w.undo(&owner()).unwrap();
        assert_eq!(tree(&mut w).sets, before);
    }
}

#[test]
fn one_set_at_most_is_the_default_and_a_deleted_one_no_longer_is() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let everyday = set(&mut w, "Everyday");
    let default = |set: Option<&SetId>| Mutation::SetDefaultSet { set: set.cloned() };
    assert_eq!(tree(&mut w).default_set, None);
    done(&mut w, default(Some(&hiring)));
    done(&mut w, default(Some(&everyday)));
    assert_eq!(newest(&mut w), "Made “Everyday” the Default set");
    assert_eq!(tree(&mut w).default_set, Some(everyday.clone()));

    let delete = Mutation::DeleteSet {
        set: everyday.clone(),
    };
    done(&mut w, delete.clone());
    assert_eq!(newest(&mut w), "Deleted the capability set “Everyday”");
    let left = tree(&mut w);
    assert_eq!((left.sets.len(), left.default_set), (1, None));
    assert_eq!(apply(&mut w, delete), Err(Error::NotFound));
    assert_eq!(
        apply(&mut w, default(Some(&everyday))),
        Err(Error::NotFound)
    );
    w.undo(&owner()).unwrap();
    assert_eq!(tree(&mut w).default_set, Some(everyday));
    done(&mut w, default(None));
    assert_eq!(tree(&mut w).default_set, None);
}

#[test]
fn a_set_holds_only_skills_and_mcp_servers_that_exist() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let review = skill(&mut w, "review");
    let add = Mutation::AddSkillFile {
        skill: review.clone(),
        path: "check.py".into(),
        page: None,
        code: None,
    };
    let Created::Code(file) = created(&mut w, add) else {
        panic!("a file")
    };
    let Created::Page(rules) = created(&mut w, Mutation::NewInstruction { id: None }) else {
        panic!("an instruction")
    };
    let unknown = PageId::parse(&"0".repeat(32)).unwrap();
    for (entry, error) in [
        (Entry::from(&file), Error::WrongKind),
        (Entry::from(&rules), Error::WrongKind),
        (Entry::from(&unknown), Error::NotFound),
    ] {
        assert_eq!(apply(&mut w, switch(&hiring, entry, true)), Err(error));
    }
}

#[test]
fn sets_clis_and_folders_have_unique_bounded_names_and_a_limit() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let rename = |name: &str| Mutation::RenameSet {
        set: hiring.clone(),
        name: name.into(),
    };
    done(&mut w, rename("hiring"));
    set(&mut w, "Everyday");
    assert!(apply(&mut w, rename("everyday")).is_err());
    let long = "ä".repeat(33);
    for name in ["HIRING", "", " Hiring", "Hi\nring", long.as_str()] {
        assert!(apply(&mut w, new_set(name)).is_err(), "{name:?}");
    }
    done(&mut w, new_cli("GitHub"));
    done(&mut w, new_folder(FolderKind::Skill, "Reviews"));
    done(&mut w, new_folder(FolderKind::McpServer, "Reviews"));
    for taken in [
        new_cli("github"),
        new_cli(""),
        new_folder(FolderKind::Skill, "reviews"),
    ] {
        assert!(apply(&mut w, taken.clone()).is_err(), "{taken:?}");
    }
    let mut fill = |held: usize, most: usize, new: &dyn Fn(&str) -> Mutation| {
        for at in held..most {
            done(&mut w, new(&format!("n{at}")));
        }
        assert_eq!(apply(&mut w, new("more")), Err(Error::TooMany));
    };
    fill(2, 64, &new_set);
    fill(1, 256, &new_cli);
    fill(2, 256, &|name| new_folder(FolderKind::Cli, name));
}

#[test]
fn a_folder_holds_entries_of_its_kind_and_deleting_it_keeps_them() {
    let mut w = capabilities();
    let review = skill(&mut w, "review");
    let github = server(&mut w, "github");
    let cli = cli(&mut w, "gh");
    let skills = folder(&mut w, FolderKind::Skill, "Reviews");
    let servers = folder(&mut w, FolderKind::McpServer, "Services");
    let clis = folder(&mut w, FolderKind::Cli, "Tools");
    let place = |item: FolderItem, folder: Option<&FolderId>| Mutation::MoveToFolder {
        item,
        folder: folder.cloned(),
    };
    let item = FolderItem::Skill(review);
    assert_eq!(
        apply(&mut w, place(item.clone(), Some(&servers))),
        Err(Error::WrongKind)
    );
    done(&mut w, place(item.clone(), Some(&skills)));
    assert_eq!(newest(&mut w), "Moved “review” to the folder “Reviews”");
    done(&mut w, place(FolderItem::Server(github), Some(&servers)));
    done(&mut w, place(FolderItem::Cli(cli.clone()), Some(&clis)));
    let held = tree(&mut w);
    assert_eq!(held.skills[0].folder, Some(skills.clone()));
    assert_eq!(held.mcp_servers[0].folder, Some(servers));
    assert_eq!(held.clis[0].folder, Some(clis));

    let rename = Mutation::RenameFolder {
        folder: skills.clone(),
        name: "Checks".into(),
    };
    done(&mut w, rename);
    assert_eq!(tree(&mut w).folders[0].name, "Checks");
    let delete = Mutation::DeleteFolder {
        folder: skills.clone(),
    };
    done(&mut w, delete);
    let left = tree(&mut w);
    assert_eq!((left.folders.len(), left.skills.len()), (2, 1));
    assert_eq!(left.skills[0].folder, None);
    w.undo(&owner()).unwrap();
    assert_eq!(tree(&mut w).skills[0].folder, Some(skills));
    done(&mut w, place(item, None));
    assert_eq!(tree(&mut w).skills[0].folder, None);
}

#[test]
fn a_cli_is_edited_and_deleted_and_an_mcp_server_skips_a_version() {
    let mut w = capabilities();
    let github = server(&mut w, "github");
    let cli = cli(&mut w, "gh");
    let edit = |cli: &CliId, name: &str, command: &str| Mutation::EditCli {
        cli: cli.clone(),
        name: name.into(),
        command: command.into(),
        description: "Issues.".into(),
    };
    done(&mut w, edit(&cli, "GitHub", "gh issue"));
    assert!(apply(&mut w, edit(&cli, "GitHub", "gh\nissue")).is_err());
    let mut wordy = new_cli("wordy");
    if let Mutation::NewCli { description, .. } = &mut wordy {
        *description = "a".repeat(1025);
    }
    let refusal = "A CLI's description is one line of at most 1024 characters.";
    assert_eq!(apply(&mut w, wordy), Err(Error::Refused(refusal.into())));
    let held = tree(&mut w).clis.remove(0);
    let shown = (held.name.as_str(), held.command.as_str(), held.description);
    assert_eq!(shown, ("GitHub", "gh issue", "Issues.".to_owned()));
    done(&mut w, Mutation::DeleteCli { cli });
    assert!(tree(&mut w).clis.is_empty());

    let skip = |version: &str| Mutation::SkipVersion {
        server: github.clone(),
        version: version.into(),
    };
    assert!(apply(&mut w, skip("")).is_err());
    done(&mut w, skip("0.0.88"));
    assert_eq!(newest(&mut w), "Skipped version 0.0.88 of “github.json”");
    let skipped = tree(&mut w).mcp_servers.remove(0).skipped_version;
    assert_eq!(skipped.as_deref(), Some("0.0.88"));
}

#[test]
fn a_set_and_a_cli_say_who_edited_them_last_and_when() {
    let mut w = capabilities();
    let lint = skill(&mut w, "lint");
    let everyday = set(&mut w, "Everyday");
    let review = set(&mut w, "Review");
    let gh = cli(&mut w, "gh");
    let known = |w: &mut Workspace| {
        let newest = w.history(None, 1).unwrap().remove(0);
        (newest.actor, newest.at)
    };
    let edits = |w: &mut Workspace| {
        let tree = tree(w);
        let sets = tree.sets.into_iter().map(|set| (set.name, set.edited));
        let clis = tree.clis.into_iter().map(|cli| (cli.name, cli.edited));
        let edits = sets.chain(clis).map(|(name, edited)| {
            let edited = edited.unwrap();
            (name, (edited.actor, edited.at))
        });
        edits.collect::<BTreeMap<_, _>>()
    };
    let before = edits(&mut w);
    assert_eq!(before["gh"], known(&mut w));

    done(&mut w, switch(&everyday, &lint, true));
    let switched = known(&mut w);
    let after = edits(&mut w);
    assert_eq!(after["Everyday"], switched);
    assert_eq!(after["Review"], before["Review"]);

    let rename = Mutation::RenameSet {
        set: review,
        name: "Code review".into(),
    };
    done(&mut w, rename);
    let renamed = known(&mut w);
    let edit = Mutation::EditCli {
        cli: gh,
        name: "GitHub".into(),
        command: "gh".into(),
        description: "Issues.".into(),
    };
    done(&mut w, edit);
    let edited = known(&mut w);
    done(
        &mut w,
        Mutation::SetDefaultSet {
            set: Some(everyday),
        },
    );
    let last = edits(&mut w);
    assert_eq!(last["Code review"], renamed);
    assert_eq!(last["GitHub"], edited);
    assert_eq!(last["Everyday"], switched);
}

#[test]
fn a_new_mcp_server_takes_a_name_every_agent_accepts_and_an_old_name_stays() {
    let mut w = capabilities();
    let long = "a".repeat(49);
    for name in ["GitHub", "1password", "-x", "_x", long.as_str()] {
        assert!(apply(&mut w, new_server(name)).is_err(), "{name}");
    }
    done(&mut w, take_over("GitHub"));
    let code = tree(&mut w).mcp_servers[0].code.clone();
    let rename = |name: &str| Mutation::RenameCapability {
        item: CapabilityRef::Code(code.clone()),
        name: name.into(),
    };
    assert!(apply(&mut w, rename("GitHub-2")).is_err());
    done(&mut w, rename("github_2"));
}

#[test]
fn a_workspace_from_before_sets_keeps_every_entry_on_through_one_default_set() {
    let mut w = capabilities();
    let review = skill(&mut w, "review");
    let github = server(&mut w, "github");
    created(&mut w, Mutation::NewInstruction { id: None });
    let (old, area) = from_before_sets(w);

    let mut w = Workspace::open(old.clone()).unwrap();
    let everyday = only_set(&mut w);
    assert_eq!(everyday.name, "Everyday");
    assert_eq!(
        (&everyday.skills, &everyday.servers),
        (&vec![review], &vec![github])
    );
    assert_eq!(tree(&mut w).default_set, Some(everyday.id.clone()));
    skill(&mut w, "later");
    done(
        &mut w,
        Mutation::DeleteSet {
            set: everyday.id.clone(),
        },
    );
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert!(tree(&mut w).sets.is_empty(), "a migration runs once");

    let replicas = [(); 2].map(|()| Workspace::open(old.clone()).unwrap().into_store());
    let [one, other] = replicas;
    for (one, other) in [(one.clone(), other.clone()), (other, one)] {
        let mut both = merged(one, other, &area);
        assert_eq!(only_set(&mut both), everyday);
        assert_eq!(tree(&mut both).default_set, Some(everyday.id.clone()));
    }
}

#[test]
fn a_set_added_after_an_unfinished_migration_does_not_end_it() {
    let mut w = capabilities();
    let review = skill(&mut w, "review");
    let (mut old, _) = from_before_sets(w);
    old.index(&[], Some(liquid_core::INDEX_VERSION)).unwrap();
    let mut w = Workspace::open(old).unwrap();
    set(&mut w, "Hiring");
    let mut store = w.into_store();
    store.index(&[], Some(0)).unwrap();
    not_yet_converted(&mut store);

    let mut w = Workspace::open(store).unwrap();
    let mut sets = tree(&mut w).sets;
    sets.sort_by(|a, b| a.name.cmp(&b.name));
    let held: Vec<_> = sets.iter().map(|set| (&*set.name, &set.skills)).collect();
    assert_eq!(held, [("Everyday", &vec![review]), ("Hiring", &vec![])]);
}

#[test]
fn a_workspace_without_entries_starts_without_a_set() {
    let (old, _) = from_before_sets(capabilities());
    let mut w = Workspace::open(old).unwrap();
    skill(&mut w, "review");
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert!(tree(&mut w).sets.is_empty());
}

#[test]
fn what_a_host_already_uses_stays_on_when_a_new_workspace_takes_it_over() {
    let mut w = capabilities();
    done(&mut w, take_over("github"));
    let everyday = only_set(&mut w);
    assert_eq!(everyday.name, "Everyday");
    assert_eq!(everyday.servers.len(), 1);
    assert_eq!(tree(&mut w).default_set, Some(everyday.id));
    done(&mut w, take_over("linear"));
    assert_eq!(only_set(&mut w).servers.len(), 1);
}

#[test]
fn a_take_over_that_was_undone_can_be_done_again() {
    let mut w = capabilities();
    for _ in 0..2 {
        done(&mut w, take_over("github"));
        assert_eq!(only_set(&mut w).name, "Everyday");
        assert_eq!(only_set(&mut w).servers.len(), 1);
        w.undo(&owner()).unwrap().unwrap();
        assert!(tree(&mut w).sets.is_empty());
    }
    w.redo(&owner()).unwrap().unwrap();
    assert_eq!(only_set(&mut w).servers.len(), 1);
}

#[test]
fn a_new_workspace_takes_over_a_hosts_sets_with_its_ids_as_one_step_that_undo_takes_back() {
    let mut w = capabilities();
    let (hiring, review) = (SetId::new().unwrap(), SetId::new().unwrap());
    let (skill, server) = (PageId::new().unwrap(), BlockId::new().unwrap());
    let sets = TakenSets {
        default: Some(review.clone()),
        sets: vec![
            TakenSet {
                tools: [
                    ("github".into(), ToolChoice::ReadOnly),
                    ("gone".into(), ToolChoice::ReadOnly),
                ]
                .into(),
                ..taken(&hiring, "Hiring", &["review"], &["github", "gone"])
            },
            taken(&review, "Review", &[], &[]),
        ],
        skill_ids: [("review".into(), skill.clone())].into(),
        server_ids: [("github".into(), server.clone())].into(),
    };
    done(&mut w, take_over_with("github", sets));
    let title = "Took over 1 skill, 1 MCP server and 2 capability sets from “This Mac”";
    assert_eq!(newest(&mut w), title);
    let held = tree(&mut w);
    assert_eq!(held.default_set, Some(review.clone()));
    let shown = |set: &CapabilitySet| {
        assert!(set.edited.is_some());
        (
            set.id.clone(),
            set.name.clone(),
            set.skills.clone(),
            set.servers.clone(),
            set.tools.clone(),
        )
    };
    let reading = [(server.clone(), ToolChoice::ReadOnly)].into();
    assert_eq!(
        held.sets.iter().map(shown).collect::<Vec<_>>(),
        [
            (hiring, "Hiring".into(), vec![skill], vec![server], reading),
            (review, "Review".into(), vec![], vec![], BTreeMap::new()),
        ]
    );
    let exported = w.export_capabilities().unwrap();
    w.undo(&owner()).unwrap();
    let left = tree(&mut w);
    assert!(left.sets.is_empty() && left.skills.is_empty() && left.mcp_servers.is_empty());
    assert_eq!(left.default_set, None);
    w.redo(&owner()).unwrap();
    assert_eq!(w.export_capabilities().unwrap(), exported);
}

#[test]
fn capabilities_are_untouched_only_until_something_was_ever_in_them() {
    let untouched = |w: Workspace| {
        let mut w = Workspace::open(w.into_store()).unwrap();
        w.capabilities_untouched().unwrap()
    };
    assert!(untouched(capabilities()));

    let mut held = capabilities();
    set(&mut held, "Hiring");
    assert!(!untouched(held));

    let mut deleted = capabilities();
    let hiring = set(&mut deleted, "Hiring");
    done(&mut deleted, Mutation::DeleteSet { set: hiring });
    assert!(!untouched(deleted));

    let mut undone = capabilities();
    done(&mut undone, take_over("github"));
    undone.undo(&owner()).unwrap();
    assert!(!untouched(undone));
}

#[test]
fn sets_taken_over_pass_the_checks_of_created_ones_and_keep_what_the_workspace_has() {
    let mut w = capabilities();
    let deleted = server(&mut w, "github");
    done(
        &mut w,
        Mutation::DeleteCapability {
            item: CapabilityRef::Code(deleted.clone()),
        },
    );
    let own = set(&mut w, "Hiring");
    let gone = set(&mut w, "Old");
    done(&mut w, Mutation::DeleteSet { set: gone.clone() });
    let foreign = SetId::new().unwrap();
    let asked = [&own, &gone, &foreign].map(SetId::to_string);
    assert_eq!(
        w.unknown_sets(&asked).unwrap(),
        [foreign.to_string()],
        "a deleted set is still known"
    );
    let mut sets = vec![
        taken(&foreign, "hiring", &[], &["github"]),
        taken(&own, "Renamed", &[], &["github"]),
        taken(&gone, "Back", &[], &["github"]),
        taken(&SetId::new().unwrap(), "two\nlines", &[], &["github"]),
    ];
    sets.extend(empty_sets(61));
    let sets = TakenSets {
        default: Some(foreign.clone()),
        sets,
        skill_ids: BTreeMap::new(),
        server_ids: [("github".into(), deleted.clone())].into(),
    };
    done(&mut w, take_over_with("github", sets));
    let title = "Took over 1 skill, 1 MCP server and 64 capability sets from “This Mac”";
    assert_eq!(newest(&mut w), title, "the refused name is not counted");
    let held = tree(&mut w);
    assert_eq!(held.default_set, Some(foreign));
    assert_eq!(held.sets.len(), 64);
    assert!(held.sets.iter().all(|set| !set.name.contains('\n')));
    let github = held.mcp_servers[0].code.clone();
    assert_ne!(github, deleted, "a used id is not taken again");
    let mut named: Vec<_> = held.sets.iter().map(|set| set.name.as_str()).collect();
    named.truncate(3);
    assert_eq!(named, ["Hiring", "hiring (This Mac)", "Back"]);
    for set in &held.sets[..3] {
        assert_eq!(set.servers, std::slice::from_ref(&github));
    }
}

fn theirs(names: &[&str], text: &str) -> BTreeMap<String, Option<String>> {
    let texts = names.iter();
    texts
        .map(|name| ((*name).to_owned(), Some(text.to_owned())))
        .collect()
}

#[test]
fn a_server_counts_as_made_even_when_a_skill_has_the_same_id() {
    let mut w = capabilities();
    let page = skill(&mut w, "notes");
    let linear = BlockId::parse(page.as_str()).unwrap();
    let hiring = SetId::new().unwrap();
    let sets = TakenSets {
        sets: vec![taken(&hiring, "Hiring", &[], &["linear"])],
        server_ids: [("linear".into(), linear.clone())].into(),
        ..TakenSets::default()
    };
    let servers = theirs(&["linear"], "{\"command\": \"theirs\"}");
    let items = (BTreeMap::new(), servers);
    let made = w.add_sets(owner(), "Laptop".into(), items, sets).unwrap();
    let name = (CapabilityKind::McpServer, "linear".into());
    assert_eq!(made.created, [(name, linear.to_string())].into());
}

#[test]
fn a_hosts_sets_are_added_beside_the_own_ones_as_one_step_that_undo_takes_back() {
    let mut w = capabilities();
    let github = server(&mut w, "github");
    let own = set(&mut w, "Hiring");
    done(&mut w, switch(&own, &github, true));
    done(
        &mut w,
        Mutation::SetDefaultSet {
            set: Some(own.clone()),
        },
    );
    let before = w.export_capabilities().unwrap();
    let (hiring, again) = (SetId::new().unwrap(), SetId::new().unwrap());
    let (review, linear) = (PageId::new().unwrap(), BlockId::new().unwrap());
    let with_tools = TakenSet {
        tools: [
            ("github".into(), ToolChoice::ReadOnly),
            ("linear".into(), selected(&[("read", true)])),
        ]
        .into(),
        ..taken(&hiring, "hiring", &["review"], &["github", "linear"])
    };
    let sets = TakenSets {
        default: Some(hiring.clone()),
        sets: vec![
            with_tools,
            taken(&again, "Hiring", &[], &[]),
            taken(&own, "Renamed", &[], &["unused"]),
            taken(&SetId::new().unwrap(), "two\nlines", &[], &["unused"]),
        ],
        skill_ids: [("review".into(), review.clone())].into(),
        server_ids: [("linear".into(), linear.clone())].into(),
    };
    let text = "---\nname: review\ndescription: Checks.\n---\n\nRun.\n";
    let file = || Some([("SKILL.md".to_owned(), text.to_owned())].into());
    let skills: BTreeMap<String, Option<BTreeMap<String, String>>> =
        [("review".into(), file()), ("spare".into(), file())].into();
    let servers = theirs(&["github", "linear", "unused"], "{\"command\": \"theirs\"}");
    let add = |w: &mut Workspace| {
        let items = (skills.clone(), servers.clone());
        w.add_sets(owner(), "Laptop".into(), items, sets.clone())
    };
    let created = add(&mut w).unwrap().created;
    let expected = [
        ((CapabilityKind::Skill, "review".into()), review.to_string()),
        (
            (CapabilityKind::McpServer, "linear".into()),
            linear.to_string(),
        ),
    ];
    assert_eq!(created, expected.into(), "only what the step itself made");
    let title = "Took over 1 skill, 1 MCP server and 2 capability sets from “Laptop”";
    assert_eq!(newest(&mut w), title);
    let held = tree(&mut w);
    let named: Vec<_> = held.sets.iter().map(|set| set.name.as_str()).collect();
    assert_eq!(named, ["Hiring", "hiring (Laptop)", "Hiring (Laptop) 2"]);
    assert_eq!(held.default_set, Some(own.clone()), "the own Default stays");
    assert_eq!(held.sets[0].servers, std::slice::from_ref(&github));
    assert_eq!(held.sets[0].tools, BTreeMap::new());
    assert_eq!(held.sets[1].id, hiring);
    assert_eq!(held.sets[1].skills, [review]);
    assert_eq!(held.sets[1].servers, [github.clone(), linear.clone()]);
    let tools = [
        (github, ToolChoice::ReadOnly),
        (linear, selected(&[("read", true)])),
    ];
    assert_eq!(held.sets[1].tools, tools.into());
    let export = w.export_capabilities().unwrap();
    assert_eq!(export.mcp_servers["github"], before.mcp_servers["github"]);
    assert!(!export.mcp_servers.contains_key("unused") && !export.skills.contains_key("spare"));

    w.undo(&owner()).unwrap();
    assert_eq!(w.export_capabilities().unwrap(), before);
    let ids = [hiring, again].map(|id| id.to_string());
    assert_eq!(w.unknown_sets(&ids).unwrap(), ids);
    w.redo(&owner()).unwrap();
    assert_eq!(w.export_capabilities().unwrap(), export);
    assert_eq!(add(&mut w).unwrap_err(), Error::NoChange);
}

#[test]
fn a_workspace_without_any_set_takes_the_default_of_the_sets_it_adds() {
    let mut w = capabilities();
    let own = set(&mut w, "Hiring");
    done(&mut w, Mutation::DeleteSet { set: own });
    let sets = TakenSets {
        sets: empty_sets(2),
        ..TakenSets::default()
    };
    let default = Some(sets.sets[1].id.clone());
    let sets = TakenSets { default, ..sets };
    let none = (BTreeMap::new(), BTreeMap::new());
    w.add_sets(owner(), "Laptop".into(), none, sets.clone())
        .unwrap();
    assert_eq!(tree(&mut w).default_set, sets.default);
}

#[test]
fn a_host_name_of_any_kind_keeps_a_taken_name_short_and_on_one_line() {
    let long = "Ä".repeat(32);
    for (host, kept) in [
        ("Line\nbreak", "(Linebreak)"),
        (
            "A host with a name that never seems to end",
            "(A host with a name that)",
        ),
        ("\n", " 2"),
    ] {
        let mut w = capabilities();
        set(&mut w, &long);
        let sets = TakenSets {
            sets: vec![taken(&SetId::new().unwrap(), &long, &[], &[])],
            ..TakenSets::default()
        };
        let none = (BTreeMap::new(), BTreeMap::new());
        w.add_sets(owner(), host.into(), none, sets).unwrap();
        let name = tree(&mut w).sets[1].name.clone();
        assert!(name.ends_with(kept) && name.len() <= 64, "{name}");
    }
}

#[test]
fn starting_empty_is_one_step_that_undo_takes_back_and_only_of_empty_capabilities() {
    let mut w = capabilities();
    assert!(!tree(&mut w).started);
    done(&mut w, Mutation::StartCapabilities);
    assert_eq!(newest(&mut w), "Started Capabilities empty");
    assert!(tree(&mut w).started && !w.capabilities_untouched().unwrap());
    assert_eq!(
        apply(&mut w, Mutation::StartCapabilities),
        Err(Error::NoChange)
    );
    server(&mut w, "github");
    w.undo(&owner()).unwrap();
    w.undo(&owner()).unwrap();
    assert!(!tree(&mut w).started);

    let mut held = capabilities();
    server(&mut held, "github");
    let start = apply(&mut held, Mutation::StartCapabilities);
    assert_eq!(start, Err(Error::NoChange));
}

#[test]
fn a_take_over_with_more_sets_than_fit_is_refused_before_anything_is_written() {
    let mut w = capabilities();
    let own = set(&mut w, "Hiring");
    let (before, last) = (tree(&mut w), newest(&mut w));
    let mut sets = empty_sets(65);
    sets.push(taken(&own, "Hiring", &[], &[]));
    let sets = TakenSets {
        default: Some(sets[64].id.clone()),
        sets,
        ..TakenSets::default()
    };
    let request = Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation: take_over_with("github", sets),
    };
    let text = "A Workspace has at most 64 capability sets; this take-over brings 2 too many. \
                Nothing was taken over.";
    assert_eq!(w.apply(request), Err(Error::Refused(text.into())));
    assert_eq!(tree(&mut w), before);
    assert_eq!(newest(&mut w), last);
}

#[test]
fn an_agent_changes_no_set() {
    let mut w = capabilities();
    let hiring = set(&mut w, "Hiring");
    let review = skill(&mut w, "review");
    let github = server(&mut w, "github");
    let editor = scribe(&mut w, Template::CanManage);
    for mutation in [
        new_set("Mine"),
        switch(&hiring, &review, true),
        limit(&hiring, &github, ToolChoice::All),
        Mutation::RenameSet {
            set: hiring.clone(),
            name: "Mine".into(),
        },
        Mutation::DeleteSet {
            set: hiring.clone(),
        },
        Mutation::SetDefaultSet { set: Some(hiring) },
        new_cli("gh"),
        new_folder(FolderKind::Skill, "Mine"),
        Mutation::StartCapabilities,
    ] {
        let request = Request {
            actor: editor.clone(),
            origin: Origin::Cli,
            mutation,
        };
        assert_eq!(w.apply(request), Err(Error::NotAllowed));
    }
}
