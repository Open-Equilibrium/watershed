use std::collections::BTreeSet;

use super::space::{Space, every_entry};
use super::t3::{Home, start, stop};
use crate::api::capabilities::{
    BridgeBlock, BridgeBlockReport, BridgeBlockState, BridgeCapabilities, BridgeFollows,
};
use crate::api::handoff::BridgeConfigKind;
use crate::api::replica::LiquidWorkspace;
use crate::api::session::AgentHost;

const MAIL: &str = "{\"command\": \"mail-mcp\", \"args\": [], \"env\": {}}";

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
        host.send("ws-before", before.capabilities_export().unwrap());
        host
    }

    fn send(&self, workspace: &str, desired: BridgeCapabilities) {
        let follows = BridgeFollows {
            workspace: workspace.into(),
            name: workspace.into(),
        };
        self.host.capabilities_follow(follows.clone()).unwrap();
        self.host
            .capabilities_apply_in(&self.home.0, follows, desired, Vec::new())
            .unwrap();
    }

    fn held(&self) -> BTreeSet<String> {
        names(&self.host.capabilities_current().unwrap())
    }

    fn sync(&self, space: &LiquidWorkspace) -> BTreeSet<String> {
        let mut desired = space.capabilities_export().unwrap();
        let current = self.host.capabilities_current().unwrap();
        let wanted = names(&desired);
        let plan = space
            .capabilities_for_host(blocks(&current), current.sent, blocks(&desired))
            .unwrap();
        let kept: BTreeSet<String> = plan.keep.into_iter().map(|block| block.name).collect();
        desired.sent = Some(plan.sent);
        if wanted.is_empty() && !kept.is_empty() {
            return kept;
        }
        let texts = current.mcp_servers.into_iter();
        desired
            .mcp_servers
            .extend(texts.filter(|text| kept.contains(&text.name)));
        let texts = current.instructions.into_iter();
        desired
            .instructions
            .extend(texts.filter(|text| kept.contains(&text.name)));
        self.send(&space.capabilities().unwrap().area, desired);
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
        assert!(space.undo().unwrap());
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
    assert!(!space.revert(both.collect()).unwrap().conflict);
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

#[test]
fn a_host_without_a_record_loses_nothing_that_is_no_longer_wanted() {
    let space = Space::new("sent-unknown");
    let host = Host::new("sent-unknown");
    let old = add(&space, "notes");
    add(&space, "mail");
    let mut desired = space.capabilities_export().unwrap();
    desired.sets = None;
    host.send(&space.capabilities().unwrap().area, desired);
    space.capabilities_delete(old).unwrap();
    assert_eq!(host.sync(&space), list(["notes"]));
    assert_eq!(host.sync(&space), list(["notes"]));
    assert_eq!(host.held(), list(["mail", "notes"]));
    stop(host.service);
}
