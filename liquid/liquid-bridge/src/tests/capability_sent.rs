use std::collections::BTreeSet;

use meta_harness_core::Change;

use super::capability_sets::only;
use super::space::{Space, every_entry};
use super::t3::{Home, start, stop};
use crate::api::capabilities::{
    BridgeBlock, BridgeBlockReport, BridgeBlockState, BridgeCapabilities, BridgeFollows, BridgeSent,
};
use crate::api::handoff::BridgeConfigKind;
use crate::api::replica::LiquidWorkspace;
use crate::api::session::{AgentHost, run};

const MAIL: &str = "{\"command\": \"mail-mcp\", \"args\": [], \"env\": {}}";

const OTHER: &str = "{\"command\": \"other-mcp\", \"args\": [], \"env\": {}}";

fn names(desired: &BridgeCapabilities) -> BTreeSet<String> {
    let texts = desired.instructions.iter().chain(&desired.mcp_servers);
    let skills = desired.skills.iter().map(|skill| &skill.name);
    let names = texts.map(|held| &held.name).chain(skills);
    let own = names.filter(|name| !name.starts_with("liquid-"));
    own.cloned().collect()
}

fn blocks(held: &BridgeCapabilities) -> Vec<BridgeBlock> {
    let block = |kind: BridgeConfigKind, name: &String| BridgeBlock {
        kind,
        name: name.clone(),
    };
    let instructions = held.instructions.iter();
    let instructions = instructions.map(|held| block(BridgeConfigKind::Instruction, &held.name));
    let skills = held.skills.iter();
    let skills = skills.map(|held| block(BridgeConfigKind::Skill, &held.name));
    let servers = held.mcp_servers.iter();
    let servers = servers.map(|held| block(BridgeConfigKind::McpServer, &held.name));
    instructions.chain(skills).chain(servers).collect()
}

fn reads(desired: &BridgeCapabilities) -> BridgeSent {
    desired.sent.clone().unwrap()
}

fn list<const N: usize>(names: [&str; N]) -> BTreeSet<String> {
    names.map(str::to_owned).into()
}

struct Host {
    home: Home,
    service: meta_harness_core::Service,
    host: AgentHost,
}

impl Host {
    fn new(name: &str) -> Self {
        let home = Home::new(name);
        let (service, host) = start(&home.0);
        Self {
            home,
            service,
            host,
        }
    }

    fn holding(name: &str, add: fn(&LiquidWorkspace, &str) -> String, item: &str) -> Self {
        let host = Self::new(name);
        let before = Space::new(&format!("{name}-before"));
        add(&before, item);
        host.send(
            "ws-before",
            before.capabilities_export().unwrap(),
            Vec::new(),
        );
        host
    }

    fn follow(&self, workspace: &str) -> BridgeFollows {
        let follows = BridgeFollows {
            workspace: workspace.into(),
            name: workspace.into(),
        };
        self.host.capabilities_follow(follows.clone()).unwrap();
        follows
    }

    fn send(&self, workspace: &str, desired: BridgeCapabilities, leave: Vec<BridgeBlock>) {
        let follows = self.follow(workspace);
        self.host
            .capabilities_apply_in(&self.home.0, follows, desired, [Vec::new(), leave])
            .unwrap();
    }

    fn held(&self) -> BTreeSet<String> {
        names(&self.host.capabilities_current().unwrap())
    }

    fn remove(&self, name: &str) {
        let removed = Change::McpServer {
            name: name.into(),
            server: None,
        };
        let host = &self.host.host;
        let number = run(host.propose("Edited on the host", vec![removed])).unwrap();
        run(host.approve(number)).unwrap();
    }

    fn text(&self, name: &str) -> String {
        let held = self.host.capabilities_current().unwrap().mcp_servers;
        held.into_iter()
            .find(|held| held.name == name)
            .unwrap()
            .text
    }

    fn sync(&self, space: &LiquidWorkspace) -> BTreeSet<String> {
        self.sync_read(space, space.capabilities_export().unwrap())
    }

    fn sync_read(
        &self,
        space: &LiquidWorkspace,
        mut desired: BridgeCapabilities,
    ) -> BTreeSet<String> {
        self.follow(&space.capabilities().unwrap().area);
        let current = self.host.capabilities_current().unwrap();
        let wanted = names(&desired);
        let plan = space
            .capabilities_for_host(blocks(&current), current.sent, reads(&desired), Vec::new())
            .unwrap();
        let kept = plan.leave.iter().map(|block| block.name.clone()).collect();
        desired.sent = Some(plan.sent);
        if !wanted.is_empty() || plan.leave.is_empty() {
            self.send(&space.capabilities().unwrap().area, desired, plan.leave);
        }
        kept
    }

    fn take_over(&self, space: &LiquidWorkspace) {
        let desired = self.host.capabilities_current().unwrap();
        space.capabilities_import("Laptop".into(), desired).unwrap();
    }
}

fn add(space: &LiquidWorkspace, name: &str) -> String {
    space.capabilities().unwrap();
    let server = space.capabilities_new_mcp_server(name.into(), false, None);
    let server = server.unwrap();
    space
        .capabilities_set_code_text(server.clone(), MAIL.into())
        .unwrap();
    server
}

fn write(space: &LiquidWorkspace, name: &str) -> String {
    space.capabilities().unwrap();
    let page = space.capabilities_new_instruction(None).unwrap();
    space
        .capabilities_rename(page.clone(), name.into())
        .unwrap();
    page
}

fn server(space: &LiquidWorkspace, name: &str) -> String {
    let tree = space.capabilities().unwrap();
    let mut servers = tree.mcp_servers.into_iter();
    let stored = format!("{name}.json");
    servers.find(|held| held.name == stored).unwrap().id
}

fn undo_all(space: &LiquidWorkspace) {
    while !names(&space.capabilities_export().unwrap()).is_empty() {
        assert!(space.undo().unwrap().is_some());
    }
}

#[test]
fn what_liquid_created_leaves_a_host_with_its_undo_or_its_deletion() {
    let (space, host) = (Space::new("sent-created"), Host::new("sent-created"));
    add(&space, "notes");
    host.sync(&space);
    assert_eq!(host.held(), list(["notes"]));
    undo_all(&space);
    assert_eq!(host.sync(&space), list([]));
    assert_eq!(host.held(), list([]));

    let notes = add(&space, "notes");
    host.sync(&space);
    space
        .capabilities_rename(notes.clone(), "diary".into())
        .unwrap();
    space.capabilities_delete(notes).unwrap();
    assert_eq!(host.sync(&space), list([]));
    assert_eq!(host.held(), list([]));
    stop(host.service);
}

#[test]
fn an_item_taken_over_again_is_renamed_and_deleted_on_its_host() {
    let space = Space::new("sent-again");
    let host = Host::holding("sent-again", add, "github");
    host.take_over(&space);
    host.sync(&space);
    space.undo().unwrap();
    assert_eq!(host.sync(&space), list(["github"]));
    host.take_over(&space);
    host.sync(&space);
    space
        .capabilities_rename(server(&space, "github"), "gh".into())
        .unwrap();
    assert_eq!(host.sync(&space), list([]));
    assert_eq!(host.held(), list(["gh"]));
    add(&space, "notes");
    let missing = BridgeBlockReport {
        kind: BridgeConfigKind::McpServer,
        name: "gh".into(),
        state: BridgeBlockState::Differs,
        error: None,
        host_text: None,
        host_files: None,
    };
    space.capabilities_take_over("Mac".into(), missing).unwrap();
    assert_eq!(host.sync(&space), list([]));
    assert_eq!(host.held(), list(["notes"]));
    stop(host.service);
}

#[test]
fn undoing_a_take_over_and_its_rename_keeps_the_item_only_where_it_was() {
    let space = Space::new("sent-renamed");
    let laptop = Host::holding("sent-renamed", write, "Review");
    let mac = Host::new("sent-renamed-mac");
    laptop.take_over(&space);
    laptop.sync(&space);
    mac.sync(&space);
    let review = space.capabilities().unwrap().instructions[0].id.clone();
    space.capabilities_rename(review, "Checks".into()).unwrap();
    laptop.sync(&space);
    mac.sync(&space);
    assert_eq!(laptop.held(), list(["Checks"]));
    let entries = space.entries(every_entry());
    let both = entries.into_iter().take(2).flat_map(|entry| entry.actions);
    assert!(!space.revert(both.collect(), None).unwrap().conflict);
    assert_eq!(laptop.sync(&space), list(["Checks"]));
    assert_eq!(mac.sync(&space), list([]));
    assert_eq!(laptop.held(), list(["Checks"]));
    assert_eq!(mac.held(), list([]));

    add(&space, "notes");
    for _ in 0..2 {
        assert_eq!(laptop.sync(&space), list(["Checks"]));
        mac.sync(&space);
        assert_eq!(laptop.held(), list(["Checks", "notes"]));
        assert_eq!(mac.held(), list(["notes"]));
    }
    for at in 0..260 {
        let name = if at % 2 == 0 { "diary" } else { "notes" };
        let item = space.capabilities().unwrap().mcp_servers[0].id.clone();
        space.capabilities_rename(item, name.into()).unwrap();
    }
    assert_eq!(laptop.sync(&space), list(["Checks"]));
    assert_eq!(laptop.held(), list(["Checks", "notes"]));
    stop(laptop.service);
    stop(mac.service);
}

fn take_mail(space: &LiquidWorkspace, laptop: &Host) {
    let mail = BridgeBlockReport {
        kind: BridgeConfigKind::McpServer,
        name: "mail".into(),
        state: BridgeBlockState::Differs,
        error: None,
        host_text: Some(laptop.text("mail")),
        host_files: None,
    };
    space.capabilities_take_over("Laptop".into(), mail).unwrap();
    laptop.sync(space);
}

#[test]
fn an_undone_take_over_keeps_no_other_item_that_got_its_name() {
    let space = Space::new("sent-reused");
    let laptop = Host::holding("sent-reused", add, "mail");
    let notes = add(&space, "notes");
    let mail = add_other(&space, "mail");
    laptop.sync(&space);
    take_mail(&space, &laptop);
    space.capabilities_delete(mail).unwrap();
    space.capabilities_rename(notes, "mail".into()).unwrap();
    laptop.sync(&space);
    assert_eq!(laptop.held(), list(["mail"]));
    let renamed = laptop.text("mail");
    let entries = space.entries(every_entry());
    let all = entries.into_iter().take(3).flat_map(|entry| entry.actions);
    assert!(!space.revert(all.collect(), None).unwrap().conflict);
    assert_eq!(laptop.sync(&space), list([]));
    assert_eq!(laptop.held(), list(["mail", "notes"]));
    assert_ne!(laptop.text("mail"), renamed);
    stop(laptop.service);
}

#[test]
fn an_item_like_one_a_host_has_again_by_itself_leaves_it_there_when_undone() {
    let space = Space::new("sent-alike");
    let laptop = Host::holding("sent-alike", add, "mail");
    add(&space, "notes");
    let mail = add_other(&space, "mail");
    laptop.sync(&space);
    take_mail(&space, &laptop);
    space.undo().unwrap();
    space.capabilities_delete(mail).unwrap();
    add(&space, "mail");
    laptop.sync(&space);
    while names(&space.capabilities_export().unwrap()).contains("mail") {
        assert!(space.undo().unwrap().is_some());
    }
    laptop.sync(&space);
    assert_eq!(laptop.held(), list(["mail", "notes"]));
    stop(laptop.service);
}

#[test]
fn a_host_without_a_record_loses_nothing_that_is_no_longer_wanted() {
    let space = Space::new("sent-unknown");
    let host = Host::new("sent-unknown");
    let old = add(&space, "notes");
    add(&space, "mail");
    let mut desired = space.capabilities_export().unwrap();
    desired.sets = None;
    host.send(&space.capabilities().unwrap().area, desired, Vec::new());
    space.capabilities_delete(old).unwrap();
    assert_eq!(host.sync(&space), list(["notes"]));
    assert_eq!(host.sync(&space), list(["notes"]));
    assert_eq!(host.held(), list(["mail", "notes"]));
    stop(host.service);
}

fn add_other(space: &LiquidWorkspace, name: &str) -> String {
    let server = add(space, name);
    space
        .capabilities_set_code_text(server.clone(), OTHER.into())
        .unwrap();
    server
}

#[test]
fn an_item_only_a_host_has_is_never_replaced_by_a_later_one_of_its_name() {
    let space = Space::new("sent-later");
    let laptop = Host::holding("sent-later", add, "mail");
    let build = Host::holding("sent-later-build", add_other, "mail");
    let own = build.text("mail");
    add(&space, "notes");
    for host in [&laptop, &build, &laptop, &build] {
        assert_eq!(host.sync(&space), list(["mail"]));
    }
    let mail = BridgeBlockReport {
        kind: BridgeConfigKind::McpServer,
        name: "mail".into(),
        state: BridgeBlockState::Differs,
        error: None,
        host_text: Some(laptop.text("mail")),
        host_files: None,
    };
    space.capabilities_take_over("Laptop".into(), mail).unwrap();
    for host in [&laptop, &build, &build] {
        host.sync(&space);
        assert_eq!(host.held(), list(["mail", "notes"]));
    }
    assert_eq!(build.text("mail"), own);

    space.undo().unwrap();
    add_other(&space, "mail");
    let taken = laptop.text("mail");
    laptop.sync(&space);
    assert_eq!(laptop.text("mail"), taken);
    stop(laptop.service);
    stop(build.service);
}

#[test]
fn undoing_a_deletion_and_then_the_take_over_leaves_the_item_on_its_host() {
    let space = Space::new("sent-restored");
    let laptop = Host::holding("sent-restored", add, "github");
    let mac = Host::new("sent-restored-mac");
    laptop.take_over(&space);
    laptop.sync(&space);
    mac.sync(&space);
    space.capabilities_delete(server(&space, "github")).unwrap();
    for host in [&laptop, &mac] {
        host.sync(&space);
        assert_eq!(host.held(), list([]));
    }
    assert!(space.undo().unwrap().is_some());
    for host in [&laptop, &mac] {
        host.sync(&space);
        assert_eq!(host.held(), list(["github"]));
    }
    let entries = space.entries(every_entry());
    let last = entries.into_iter().take(3).flat_map(|entry| entry.actions);
    let read_before = space.capabilities_export().unwrap();
    assert!(!space.revert(last.collect(), None).unwrap().conflict);
    let current = laptop.host.capabilities_current().unwrap();
    let plan = space
        .capabilities_for_host(
            blocks(&current),
            current.sent.clone(),
            reads(&read_before),
            Vec::new(),
        )
        .unwrap();
    assert_eq!(Some(plan.sent), current.sent);
    laptop.sync(&space);
    mac.sync(&space);
    assert_eq!(laptop.held(), list(["github"]));
    assert_eq!(mac.held(), list([]));
    stop(laptop.service);
    stop(mac.service);
}

#[test]
fn the_tools_a_set_gives_survive_a_take_over_a_sync_and_the_undo_of_both() {
    let (before, space) = (Space::new("sent-tools-before"), Space::new("sent-tools"));
    let host = Host::new("sent-tools");
    let github = add(&before, "github");
    let set = before.capabilities_new_set("Hiring".into()).unwrap();
    let on = [("read", true), ("send", false)];
    before
        .capabilities_switch_in_set(set.clone(), github.clone(), true)
        .unwrap();
    before
        .capabilities_set_tools(set, only(&github, &on))
        .unwrap();
    let desired = before.capabilities_export().unwrap();
    host.send("ws-before", desired, Vec::new());
    let given = || {
        let held = host.host.capabilities_current().unwrap();
        let tools = held.sets.unwrap().sets.remove(0).tools;
        (tools, held.sent.map(|sent| sent.own))
    };
    let taken = || {
        host.take_over(&space);
        let tree = space.capabilities().unwrap();
        let id = tree.mcp_servers[0].id.clone();
        assert_eq!(tree.sets[0].tools, [only(&id, &on)]);
        host.sync(&space);
        id
    };
    let id = taken();
    assert_eq!(given(), (vec![only("github", &on)], Some(vec![id])));

    undo_all(&space);
    assert_eq!(host.sync(&space), list(["github"]));
    assert_eq!(given().0, [only("github", &on)]);

    let id = taken();
    space.capabilities_rename(id.clone(), "gh".into()).unwrap();
    host.sync(&space);
    assert_eq!(given(), (vec![only("gh", &on)], Some(vec![id])));
    stop(host.service);
}

#[test]
fn what_changes_while_it_is_sent_leaves_the_host_or_stays_as_if_it_had_been_sent_before() {
    let space = Space::new("sent-meanwhile");
    let laptop = Host::holding("sent-meanwhile", add, "github");
    let read = |change: &dyn Fn()| {
        let read = space.capabilities_export().unwrap();
        change();
        laptop.sync_read(&space, read);
        laptop.sync(&space)
    };
    laptop.take_over(&space);
    assert_eq!(
        read(&|| assert!(space.undo().unwrap().is_some())),
        list(["github"])
    );
    let page = write(&space, "Rev");
    let kept = read(&|| {
        let renamed = space.capabilities_rename(page.clone(), "Review".into());
        renamed.unwrap();
    });
    assert_eq!(kept, list(["github"]));
    assert_eq!(laptop.held(), list(["github", "Review"]));
    let notes = add(&space, "notes");
    let kept = read(&|| space.capabilities_delete(notes.clone()).unwrap());
    assert_eq!(kept, list(["github"]));
    assert_eq!(laptop.held(), list(["github", "Review"]));
    stop(laptop.service);
}

fn set_text(space: &LiquidWorkspace, name: &str, text: &str) {
    let code = server(space, name);
    space.capabilities_set_code_text(code, text.into()).unwrap();
}

fn differing(host: &Host, space: &LiquidWorkspace, name: &str) -> BridgeBlockReport {
    let compared = host.host.capabilities_compare(
        space.capabilities().unwrap().area,
        space.capabilities_export().unwrap(),
    );
    let mut blocks = compared.unwrap().blocks.into_iter();
    let found = blocks.find(|block| block.name == name).unwrap();
    assert_eq!(found.state, BridgeBlockState::Differs);
    found
}

#[test]
fn undoing_the_take_over_of_a_differing_item_leaves_the_hosts_own_text_until_a_choice() {
    let space = Space::new("sent-differs");
    let laptop = Host::holding("sent-differs", add_other, "github");
    let mac = Host::new("sent-differs-mac");
    let own = laptop.text("github");
    add(&space, "github");
    for host in [&laptop, &mac] {
        host.sync(&space);
    }
    let older = mac.text("github");
    assert_ne!(own, older);
    let take = |name: &str| {
        let found = differing(&laptop, &space, "github");
        space.capabilities_take_over(name.into(), found).unwrap();
    };
    let both = || {
        for host in [&laptop, &mac] {
            host.sync(&space);
        }
        (laptop.text("github"), mac.text("github"))
    };
    take("Laptop");
    assert_eq!(both(), (own.clone(), own.clone()));
    assert!(space.undo().unwrap().is_some());
    for _ in 0..2 {
        assert_eq!(both(), (own.clone(), older.clone()));
        differing(&laptop, &space, "github");
    }

    take("Laptop");
    both();
    set_text(&space, "github", "{\"command\": \"newer\"}");
    let (newer, _) = both();
    assert!(newer.contains("newer"));
    assert!(space.undo().unwrap().is_some());
    assert_eq!(both(), (own.clone(), own.clone()));
    assert!(space.undo().unwrap().is_some());
    assert_eq!(both(), (own, older));
    stop(laptop.service);
    stop(mac.service);
}

#[test]
fn undoing_the_take_over_of_a_deletion_leaves_the_item_missing_where_it_was_deleted() {
    let space = Space::new("sent-missing");
    let laptop = Host::new("sent-missing");
    let mac = Host::new("sent-missing-mac");
    add(&space, "github");
    add(&space, "notes");
    let sync = || {
        for host in [&laptop, &mac] {
            host.sync(&space);
        }
        (laptop.held(), mac.held())
    };
    sync();
    laptop.remove("github");
    let found = differing(&laptop, &space, "github");
    assert_eq!(found.host_text, None);
    space
        .capabilities_take_over("Laptop".into(), found)
        .unwrap();
    assert_eq!(sync(), (list(["notes"]), list(["notes"])));
    let late = Host::new("sent-missing-late");
    late.sync(&space);
    assert!(space.undo().unwrap().is_some());
    for _ in 0..2 {
        assert_eq!(sync(), (list(["notes"]), list(["github", "notes"])));
        differing(&laptop, &space, "github");
    }
    late.sync(&space);
    assert_eq!(late.held(), list(["github", "notes"]));
    stop(laptop.service);
    stop(mac.service);
    stop(late.service);
}

#[test]
fn a_host_back_from_another_workspace_keeps_its_own_text_when_a_take_over_is_undone() {
    let space = Space::new("sent-back");
    let other = Space::new("sent-back-other");
    let laptop = Host::holding("sent-back", add_other, "github");
    let own = laptop.text("github");
    add(&space, "github");
    add(&space, "notes");
    add(&other, "mail");
    laptop.sync(&space);
    let away = || {
        laptop.sync(&other);
        assert_eq!(laptop.held(), list(["github", "mail", "notes"]));
        assert_eq!(laptop.text("github"), own);
    };
    for undone_while_away in [true, false] {
        let found = differing(&laptop, &space, "github");
        space
            .capabilities_take_over("Laptop".into(), found)
            .unwrap();
        laptop.sync(&space);
        away();
        if !undone_while_away {
            laptop.sync(&space);
        }
        assert!(space.undo().unwrap().is_some());
        for _ in 0..2 {
            laptop.sync(&space);
            assert_eq!(laptop.text("github"), own);
            differing(&laptop, &space, "github");
        }
    }
    away();
    space.capabilities_delete(server(&space, "notes")).unwrap();
    laptop.sync(&space);
    assert_eq!(laptop.held(), list(["github", "mail"]));
    stop(laptop.service);
}
