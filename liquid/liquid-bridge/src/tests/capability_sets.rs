use liquid_core::{CapabilityExport, ExportedSet, MAX_TOOLS, ToolChoice};

use super::space::{Space, all_of};
use super::t3::{Home, scripted, start, stop, until};
use crate::api::capabilities::{
    BridgeCapabilities, BridgeCapabilityText, BridgeFollows, BridgeSkill,
};
use crate::api::capability_sets::{
    BridgeFolderKind, BridgeSetLeft, BridgeToolChoice, BridgeToolMode,
};
use crate::api::session::{AgentHost, AgentProject, AgentSession, BridgePermissions};
use crate::api::thread_tools::{
    BridgeHostSet, BridgeHostSets, BridgeSetChoice, BridgeSetChoiceKind, BridgeThreadSetKind,
    BridgeToolChanges, BridgeToolSwitch,
};
use crate::api::workspace::BridgeResourceKind;
use crate::host_sets::host_sets;

const FULL: BridgePermissions = BridgePermissions::FullAccess;

fn north() -> BridgeFollows {
    BridgeFollows {
        workspace: "ws-north".into(),
        name: "Studio North".into(),
    }
}

fn one(id: &str) -> BridgeSetChoice {
    BridgeSetChoice {
        kind: BridgeSetChoiceKind::OneSet,
        id: Some(id.into()),
    }
}

fn servers(switches: &[(&str, bool)]) -> BridgeToolChanges {
    let switch = |(name, enabled): &(&str, bool)| BridgeToolSwitch {
        name: (*name).into(),
        enabled: *enabled,
    };
    BridgeToolChanges {
        skills: Vec::new(),
        servers: switches.iter().map(switch).collect(),
    }
}

pub(super) fn only(server: &str, tools: &[(&str, bool)]) -> BridgeToolChoice {
    BridgeToolChoice {
        server: server.into(),
        mode: BridgeToolMode::Selected,
        tools: servers(tools).servers,
    }
}

fn thread(number: u32) -> String {
    format!("thread-{number:024x}")
}

fn send(
    project: &AgentProject,
    number: u32,
    prompt: &str,
    choice: BridgeSetChoice,
    changes: BridgeToolChanges,
) -> AgentSession {
    let session = project.start(
        thread(number),
        prompt.into(),
        None,
        scripted(),
        None,
        None,
        None,
        FULL,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        choice,
        changes,
        false,
    );
    session.unwrap()
}

fn begin(
    project: &AgentProject,
    number: u32,
    choice: BridgeSetChoice,
    changes: BridgeToolChanges,
) -> AgentSession {
    let session = send(project, number, "hello", choice, changes);
    idle(&session);
    session
}

fn idle(session: &AgentSession) {
    until(|| {
        let turns = session.turns().unwrap();
        !turns.is_empty() && turns.iter().all(|turn| turn.ended_ms.is_some())
    });
}

fn shown(session: &AgentSession) -> (BridgeThreadSetKind, Option<String>, Vec<(String, bool)>) {
    let tools = session.snapshot().unwrap().tools.unwrap();
    let changes = tools.changes.servers.into_iter();
    let changes = changes.map(|switch| (switch.name, switch.enabled));
    (tools.kind, tools.set_id, changes.collect())
}

struct Shared {
    space: Space,
    home: Home,
    server: String,
    set: String,
}

impl Shared {
    fn new(name: &str) -> Self {
        let space = Space::new(name);
        space.capabilities().unwrap();
        let server = space.capabilities_new_mcp_server("mail".into(), false, None);
        let server = server.unwrap();
        let text = "{\"command\": \"mail-mcp\", \"args\": [], \"env\": {}}";
        space
            .capabilities_set_code_text(server.clone(), text.into())
            .unwrap();
        let set = space.capabilities_new_set("Hiring".into()).unwrap();
        space
            .capabilities_switch_in_set(set.clone(), server.clone(), true)
            .unwrap();
        space
            .capabilities_set_default_set(Some(set.clone()))
            .unwrap();
        Self {
            space,
            home: Home::new(name),
            server,
            set,
        }
    }

    fn apply(&self, host: &AgentHost) -> BridgeHostSets {
        let desired = self.space.capabilities_export().unwrap();
        host.capabilities_apply_in(&self.home.0, north(), desired, [Vec::new(), Vec::new()])
            .unwrap();
        let held = host.capabilities_sets().unwrap();
        assert_eq!(held.workspace, Some(north().workspace));
        held.sets.unwrap()
    }

    fn project(&self, host: &AgentHost) -> AgentProject {
        let root = self.home.0.to_string_lossy().into_owned();
        host.project(root).unwrap()
    }
}

#[test]
fn a_renamed_entry_its_set_and_a_threads_own_change_to_it_reach_the_host_in_one_apply() {
    let shared = Shared::new("set-rename");
    let (service, host) = start(&shared.home.0);
    assert_eq!(host.capabilities_sets().unwrap().sets, None);
    let sets = shared.apply(&host);
    let shipped = ["liquid-apps", "liquid-tables", "liquid-workspace"];
    assert_eq!(sets.liquid_skills, shipped);
    assert_eq!(sets.default_set.as_ref(), Some(&shared.set));
    assert_eq!(sets.sets[0].name, "Hiring");
    assert_eq!(sets.sets[0].servers, ["mail"]);
    assert_eq!(sets.servers[0].id, shared.server);
    let off = begin(
        &shared.project(&host),
        1,
        one(&shared.set),
        servers(&[("mail", false)]),
    );

    let rename = |name: &str| {
        shared
            .space
            .capabilities_rename(shared.server.clone(), name.into())
    };
    rename("post").unwrap();
    let sets = shared.apply(&host);
    assert_eq!(sets.sets[0].servers, ["post"]);
    assert_eq!(sets.servers[0].name, "post");
    let current = host.capabilities_current().unwrap();
    let names: Vec<_> = current.mcp_servers.iter().map(|held| &held.name).collect();
    assert_eq!(names, ["post"]);
    let own = vec![("post".to_owned(), false)];
    let set = Some(shared.set.clone());
    assert_eq!(shown(&off), (BridgeThreadSetKind::OneSet, set, own));
    stop(service);
}

#[test]
fn liquids_own_agent_never_carries_a_set_even_while_it_works_when_the_first_sets_arrive() {
    let shared = Shared::new("set-tide");
    let (service, host) = start(&shared.home.0);
    let project = shared.project(&host);
    let folder = &shared.home.0;
    let before_sets = || BridgeSetChoice {
        kind: BridgeSetChoiceKind::DefaultSet,
        id: None,
    };
    let unchanged = BridgeToolChanges::default;
    let ordinary = begin(&project, 1, before_sets(), unchanged());
    let working = send(&project, 2, "wait", before_sets(), unchanged());
    crate::threads::remember(folder, &ordinary.id(), "agent-1").unwrap();
    crate::threads::remember(folder, &working.id(), liquid_core::LIQUID_AI).unwrap();
    let turns = || working.turns().unwrap().into_iter();
    until(|| turns().any(|turn| turn.started_ms.is_some()));

    shared.apply(&host);
    let set = Some(shared.set.clone());
    assert_eq!(
        shown(&ordinary),
        (BridgeThreadSetKind::OneSet, set, Vec::new())
    );
    let without = (BridgeThreadSetKind::NoSet, None, Vec::new());
    assert_eq!(shown(&working), without);
    assert!(turns().all(|turn| turn.ended_ms.is_none()));
    let later = project.start_built_in_in(
        folder,
        thread(3),
        "hello".into(),
        scripted(),
        None,
        None,
        FULL,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let later = later.unwrap();
    assert_eq!(shown(&later), without);
    stop(service);
}

#[test]
fn a_thread_and_an_agent_take_the_chosen_set_and_a_host_reports_its_versions() {
    let shared = Shared::new("set-choice");
    let (service, host) = start(&shared.home.0);
    shared.apply(&host);
    let project = shared.project(&host);
    let session = begin(
        &project,
        1,
        BridgeSetChoice::no_set(),
        servers(&[("mail", true)]),
    );
    let own = vec![("mail".to_owned(), true)];
    assert_eq!(shown(&session), (BridgeThreadSetKind::NoSet, None, own));
    session
        .set_tools(one(&shared.set), BridgeToolChanges::default(), Vec::new())
        .unwrap();
    let hiring = (
        BridgeThreadSetKind::OneSet,
        Some(shared.set.clone()),
        Vec::new(),
    );
    assert_eq!(shown(&session), hiring);
    let nameless = BridgeSetChoice {
        kind: BridgeSetChoiceKind::OneSet,
        id: None,
    };
    assert_eq!(
        session.set_tools(nameless, BridgeToolChanges::default(), Vec::new()),
        Err("set is missing".to_owned())
    );

    let root = shared.home.0.to_string_lossy().into_owned();
    let agent = host.agent_start_in(
        &shared.home.0,
        root,
        scripted(),
        FULL,
        "hello".into(),
        None,
        one(&shared.set),
    );
    let agent = agent.unwrap();
    assert_eq!(agent.set_id.as_ref(), Some(&shared.set));
    let started = project.open(agent.thread.clone()).unwrap();
    idle(&started);
    let choice = Some(BridgeSetChoice::no_set());
    let icon = Some("🦊".to_owned());
    let named = Some("Scout".to_owned());
    let updated = host.agent_update(agent.name, named, icon, None, None, choice);
    let updated = updated.unwrap();
    assert_eq!(updated.set_id, None);
    let root = shared.home.0.to_string_lossy().into_owned();
    host.agent_mention(updated.name, root, session.id(), "hi".into())
        .unwrap();
    let mentions = host.agent_mentions(session.id()).unwrap();
    assert_eq!(mentions[0].icon, "🦊");

    let threads = host.capabilities_set_threads().unwrap();
    assert_eq!(threads, [(shared.set.clone(), 1)].into());
    let provider = host.providers().unwrap().remove(0);
    assert!(!provider.driver.is_empty());
    let own = |server: &str| host.capabilities_fix_version(server.into());
    let docs = r#"{"command": "docs", "args": ["--stdio"], "env": {}}"#;
    assert_eq!(own(docs).unwrap(), ["--stdio"]);
    let npx = r#"{"command": "npx", "args": ["docs-mcp"], "env": {}}"#;
    assert!(own(r#"{"url": "https://mcp.example.com/", "headers": {}}"#).is_err());
    assert!(own("{ broken").is_err());

    assert!(host.capabilities_versions().unwrap().check);
    host.capabilities_set_version_check(false).unwrap();
    assert!(!host.capabilities_versions().unwrap().check);
    assert!(own(npx).unwrap_err().starts_with("Couldn't check"));
    stop(service);
}

#[test]
fn a_new_workspace_that_takes_a_host_over_leaves_its_threads_and_agents_their_tools() {
    let shared = Shared::new("set-import");
    let space = &shared.space;
    let review = space.capabilities_new_skill("review".into(), "Checks.".into(), false, None);
    let review = review.unwrap();
    space
        .capabilities_switch_in_set(shared.set.clone(), review.clone(), true)
        .unwrap();
    let (service, host) = start(&shared.home.0);
    shared.apply(&host);
    let project = shared.project(&host);
    let both = |enabled| BridgeToolChanges {
        skills: servers(&[("review", enabled)]).servers,
        ..servers(&[("mail", enabled)])
    };
    let own_skills = |session: &AgentSession| {
        let changes = session.snapshot().unwrap().tools.unwrap().changes;
        let switch = |switch: BridgeToolSwitch| (switch.name, switch.enabled);
        changes.skills.into_iter().map(switch).collect::<Vec<_>>()
    };
    let off = begin(&project, 1, one(&shared.set), both(false));
    let on = begin(&project, 2, BridgeSetChoice::no_set(), both(true));
    let agent = host.agent_start_in(
        &shared.home.0,
        shared.home.0.to_string_lossy().into_owned(),
        scripted(),
        FULL,
        "hello".into(),
        None,
        one(&shared.set),
    );
    let agent = agent.unwrap();
    let own = project.open(agent.thread.clone()).unwrap();
    idle(&own);
    let sessions = [&off, &on, &own];
    let before = sessions.map(|session| (shown(session), own_skills(session)));
    assert_eq!(before[0].1, [("review".to_owned(), false)]);

    let new = Space::new("set-import-new");
    new.capabilities().unwrap();
    let held = host.capabilities_sets().unwrap().sets.unwrap();
    let ids: Vec<_> = held.sets.iter().map(|set| set.id.clone()).collect();
    assert_eq!(new.capabilities_unknown_sets(ids.clone()).unwrap(), ids);
    let mut desired = host.capabilities_current().unwrap();
    desired.sets = Some(held);
    let left = new.capabilities_import("Laptop".into(), desired).unwrap();
    assert_eq!(left.left, []);
    assert_eq!(
        new.capabilities_unknown_sets(ids).unwrap(),
        [] as [String; 0]
    );

    let south = BridgeFollows {
        workspace: "ws-south".into(),
        name: "Studio South".into(),
    };
    host.capabilities_follow(south.clone()).unwrap();
    let apply = || {
        let desired = new.capabilities_export().unwrap();
        host.capabilities_apply_in(
            &shared.home.0,
            south.clone(),
            desired,
            [Vec::new(), Vec::new()],
        )
        .unwrap();
        let held = host.capabilities_sets().unwrap();
        assert_eq!(held.workspace.as_deref(), Some("ws-south"));
        held.sets.unwrap()
    };
    let sets = apply();
    assert_eq!(sets.default_set.as_ref(), Some(&shared.set));
    assert_eq!((sets.sets.len(), sets.sets[0].name.as_str()), (1, "Hiring"));
    assert_eq!(sets.sets[0].servers, ["mail"]);
    assert_eq!(sets.sets[0].skills, ["review"]);
    assert_eq!(sets.skills[0].id, review);
    for session in sessions {
        assert!(!session.snapshot().unwrap().tools.unwrap().pending);
    }
    let after = sessions.map(|session| (shown(session), own_skills(session)));
    assert_eq!(after, before);
    let agents = host.agents().unwrap();
    assert_eq!(agents[0].set_id.as_ref(), Some(&shared.set));

    let mail = new.capabilities().unwrap().mcp_servers[0].id.clone();
    new.capabilities_rename(mail, "post".into()).unwrap();
    new.capabilities_rename(review, "audit".into()).unwrap();
    let sets = apply().sets;
    assert_eq!(sets[0].servers, ["post"]);
    assert_eq!(sets[0].skills, ["audit"]);
    assert_eq!(own_skills(&off), [("audit".to_owned(), false)]);
    assert_eq!(own_skills(&on), [("audit".to_owned(), true)]);
    assert_eq!(shown(&off).2, [("post".to_owned(), false)]);
    assert_eq!(shown(&on).2, [("post".to_owned(), true)]);
    stop(service);
}

#[test]
fn a_joining_hosts_sets_beside_the_own_ones_leave_its_threads_and_agents_their_tools() {
    let shared = Shared::new("set-add");
    let (service, host) = start(&shared.home.0);
    let limit = only(&shared.server, &[("read", true)]);
    let limited = shared
        .space
        .capabilities_set_tools(shared.set.clone(), limit);
    limited.unwrap();
    shared.apply(&host);
    let project = shared.project(&host);
    let on = servers(&[("mail", true)]);
    let agent = host.agent_start_in(
        &shared.home.0,
        shared.home.0.to_string_lossy().into_owned(),
        scripted(),
        FULL,
        "hello".into(),
        None,
        one(&shared.set),
    );
    let own = project.open(agent.unwrap().thread).unwrap();
    idle(&own);
    let sessions = [
        begin(&project, 1, one(&shared.set), servers(&[])),
        begin(&project, 2, BridgeSetChoice::no_set(), on),
        own,
    ];
    let before = sessions.each_ref().map(shown);

    let joined = Shared::new("set-add-joined");
    let held = host.capabilities_sets().unwrap().sets.unwrap();
    let mut desired = host.capabilities_current().unwrap();
    let mut lacking = held.clone();
    lacking.sets[0].servers.push("gone".into());
    desired.sets = Some(lacking);
    let left = joined
        .space
        .capabilities_add_sets("Laptop".into(), desired.clone());
    let missing = BridgeSetLeft {
        name: "Hiring".into(),
        entry: Some("gone".into()),
    };
    let taken = left.unwrap();
    assert_eq!((taken.left, taken.created), (vec![missing], vec![]));
    let again = joined.space.capabilities_add_sets("Laptop".into(), desired);
    let again = again.unwrap();
    assert_eq!((again.left, again.created), (vec![], vec![]));

    let desired = joined.space.capabilities_export().unwrap();
    host.capabilities_apply_in(&shared.home.0, north(), desired, [Vec::new(), Vec::new()])
        .unwrap();
    let sets = host.capabilities_sets().unwrap().sets.unwrap();
    let named: Vec<_> = sets.sets.iter().map(|set| set.name.as_str()).collect();
    assert_eq!(named, ["Hiring", "Hiring (Laptop)"]);
    assert_eq!(sets.default_set, Some(joined.set.clone()));
    assert_eq!(sets.sets[0].tools, []);
    assert_eq!(sets.sets[1].id, shared.set);
    assert_eq!(sets.sets[1].tools, held.sets[0].tools);
    assert_eq!(sessions.each_ref().map(shown), before);
    let agents = host.agents().unwrap();
    assert_eq!(agents[0].set_id.as_ref(), Some(&shared.set));
    let default = BridgeSetChoice {
        kind: BridgeSetChoiceKind::DefaultSet,
        id: None,
    };
    let later = begin(&project, 3, default, servers(&[]));
    assert_eq!(shown(&later).1, Some(joined.set.clone()));

    assert!(joined.space.undo().unwrap().is_some());
    let ids = vec![shared.set.clone()];
    let unknown = joined.space.capabilities_unknown_sets(ids.clone());
    assert_eq!(unknown.unwrap(), ids);
    stop(service);
}

#[test]
fn the_tools_chosen_in_a_set_reach_the_host_and_come_back_with_an_import() {
    let shared = Shared::new("set-tools");
    let (service, host) = start(&shared.home.0);
    let choose = |choice: BridgeToolChoice| {
        let set = shared.set.clone();
        shared.space.capabilities_set_tools(set, choice).unwrap();
    };
    let on = [("read", true), ("send", false)];
    choose(only(&shared.server, &on));
    let held = shared.space.capabilities().unwrap();
    assert_eq!(held.sets[0].tools, [only(&shared.server, &on)]);
    let sets = shared.apply(&host);
    assert_eq!(sets.sets[0].tools, [only("mail", &on)]);

    let new = Space::new("set-tools-new");
    let mut desired = host.capabilities_current().unwrap();
    desired.sets = Some(sets);
    let left = new.capabilities_import("Laptop".into(), desired).unwrap();
    assert_eq!(left.left, []);
    let tree = new.capabilities().unwrap();
    assert_eq!(
        tree.sets[0].tools,
        [only(&tree.mcp_servers[0].id.clone(), &on)]
    );

    let mode = |mode| BridgeToolChoice {
        mode,
        ..only(&shared.server, &[])
    };
    choose(mode(BridgeToolMode::ReadOnly));
    let sets = shared.apply(&host);
    assert_eq!(sets.sets[0].tools[0].mode, BridgeToolMode::ReadOnly);
    choose(mode(BridgeToolMode::All));
    assert_eq!(shared.apply(&host).sets[0].tools, []);
    stop(service);
}

#[test]
fn a_host_reports_the_tools_it_saw_and_why_it_could_not_look_them_up() {
    let shared = Shared::new("set-look-up");
    let (service, host) = start(&shared.home.0);
    let run = |command: &std::path::Path, args: &[&std::path::Path]| {
        let text = serde_json::json!({"command": command, "args": args, "env": {}});
        let server = shared.server.clone();
        let space = &shared.space;
        space
            .capabilities_set_code_text(server, text.to_string())
            .unwrap();
        shared.apply(&host);
        host.capabilities_look_up_tools("mail".into())
    };
    let missing = shared.home.0.join("no-such-server");
    let refused = run(&missing, &[]).unwrap_err();
    assert!(refused.contains("no-such-server"), "{refused}");
    assert!(host.capabilities_look_up_tools("gone".into()).is_err());
    assert_eq!(host.capabilities_server_tools().unwrap(), []);

    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../meta-harness/meta-harness-core/tests/fixtures/mcp_server.py");
    let (python, log) = ("/usr/bin/python3".as_ref(), shared.home.0.join("log"));
    let seen = run(python, &[&script, "lines".as_ref(), &log]).unwrap();
    let tools = seen
        .tools
        .iter()
        .map(|tool| (tool.name.as_str(), tool.reads));
    let marks = [
        ("read_thing", true),
        ("twin", false),
        ("write_thing", false),
        ("unmarked", false),
    ];
    assert_eq!(tools.collect::<Vec<_>>(), marks);
    assert_eq!(host.capabilities_server_tools().unwrap(), [seen]);
    stop(service);
}

#[test]
fn an_import_says_what_it_left_out_of_the_sets() {
    let shared = Shared::new("set-left");
    let mut desired = shared.space.capabilities_export().unwrap();
    let sets = desired.sets.as_mut().unwrap();
    sets.sets[0].servers.push("gone".into());
    sets.sets[0].skills = vec!["lost".into(), "liquid-apps".into()];
    sets.sets.push(BridgeHostSet {
        id: "not an id".into(),
        name: "Odd".into(),
        skills: Vec::new(),
        servers: vec!["mail".into()],
        tools: Vec::new(),
    });
    let bare = Space::new("set-left-bare");
    let only_sets = BridgeCapabilities {
        instructions: Vec::new(),
        skills: Vec::new(),
        mcp_servers: Vec::new(),
        sets: desired.sets.clone(),
        sent: None,
    };
    bare.capabilities_import("Laptop".into(), only_sets)
        .unwrap();
    assert_eq!(bare.capabilities().unwrap().sets[0].name, "Hiring");
    let new = Space::new("set-left-new");
    let left = new.capabilities_import("Laptop".into(), desired).unwrap();
    let left = left.left;
    let missing = |set: &str, entry: Option<&str>| BridgeSetLeft {
        name: set.into(),
        entry: entry.map(Into::into),
    };
    assert_eq!(
        left,
        [
            missing("Hiring", Some("lost")),
            missing("Hiring", Some("gone")),
            missing("Odd", None),
        ]
    );
    let tree = new.capabilities().unwrap();
    assert_eq!(tree.sets.len(), 1);
    assert_eq!(tree.sets[0].server_ids, [tree.mcp_servers[0].id.clone()]);
}

#[test]
fn an_import_that_could_not_be_sent_leaves_nothing_and_says_which_skill_is_in_the_way() {
    let shared = Shared::new("set-unexported");
    let mut desired = shared.space.capabilities_export().unwrap();
    desired.sets.as_mut().unwrap().sets[0].skills = vec!["long".into(), "lost".into()];
    let start = "---\ndescription: Checks.\n---\n\n";
    let sized = |size: usize| BridgeSkill {
        name: "long".into(),
        files: vec![BridgeCapabilityText {
            name: "SKILL.md".into(),
            text: start.to_owned() + &"a".repeat(size - start.len()),
        }],
    };
    let new = Space::new("set-unexported-new");
    desired.skills = vec![sized(256 * 1024)];
    let refused = new.capabilities_import("Laptop".into(), desired.clone());
    let refused = refused.err().unwrap();
    assert!(refused.contains("skill long is too large"), "{refused}");
    let tree = new.capabilities().unwrap();
    assert!(tree.sets.is_empty() && tree.skills.is_empty() && tree.mcp_servers.is_empty());

    desired.skills = vec![sized(1024)];
    let left = new.capabilities_import("Laptop".into(), desired);
    let lost = BridgeSetLeft {
        name: "Hiring".into(),
        entry: Some("lost".into()),
    };
    assert_eq!(left.unwrap().left, [lost]);
    assert!(new.capabilities_export().is_ok());
    assert_eq!(new.capabilities().unwrap().sets[0].skill_ids.len(), 1);
}

#[test]
fn sets_clis_and_folders_are_edited_through_the_bridge_and_each_edit_is_heard() {
    let space = Space::new("capability-sets");
    let changes = space.hear(1, all_of(BridgeResourceKind::Capabilities));
    space.capabilities().unwrap();
    let heard = |edit: &dyn Fn()| {
        let before = changes.lock().unwrap().len();
        edit();
        assert!(changes.lock().unwrap().len() > before);
    };
    let skill = space.capabilities_new_skill("review".into(), "Checks.".into(), false, None);
    let skill = skill.unwrap();
    let server = space.capabilities_new_mcp_server("mail".into(), false, None);
    let server = server.unwrap();
    let set = space.capabilities_new_set("Hiring".into()).unwrap();
    heard(&|| {
        let switched = space.capabilities_switch_in_set(set.clone(), skill.clone(), true);
        switched.unwrap();
    });
    heard(&|| {
        space
            .capabilities_rename_set(set.clone(), "Recruiting".into())
            .unwrap();
    });
    let cli = space.capabilities_new_cli("GitHub".into(), "gh".into(), "Issues.".into());
    let cli = cli.unwrap();
    space
        .capabilities_edit_cli(cli.clone(), "GitHub".into(), "gh pr".into(), "PRs.".into())
        .unwrap();
    let folder = |kind| space.capabilities_new_folder(kind, "Daily".into());
    let move_to = |item: &String, kind, folder: &String| {
        space
            .capabilities_move_to_folder(item.clone(), kind, Some(folder.clone()))
            .unwrap();
    };
    let skills = folder(BridgeFolderKind::Skill).unwrap();
    let mail = folder(BridgeFolderKind::McpServer).unwrap();
    let tools = folder(BridgeFolderKind::Cli).unwrap();
    move_to(&skill, BridgeFolderKind::Skill, &skills);
    move_to(&server, BridgeFolderKind::McpServer, &mail);
    move_to(&cli, BridgeFolderKind::Cli, &tools);
    space
        .capabilities_rename_folder(skills.clone(), "Reviews".into())
        .unwrap();
    space
        .capabilities_skip_version(server.clone(), "1.2.3".into())
        .unwrap();
    assert!(
        space
            .capabilities_skip_version(skill.clone(), "1.2.3".into())
            .is_err()
    );
    space.capabilities_set_by_name(skill.clone(), true).unwrap();

    let tree = space.capabilities().unwrap();
    assert_eq!(tree.default_set, None);
    assert_eq!(tree.sets[0].name, "Recruiting");
    assert!(tree.sets[0].edited.is_some() && tree.clis[0].edited.is_some());
    assert!(tree.skills[0].by_name);
    assert_eq!(tree.sets[0].skill_ids, [skill]);
    assert!(tree.sets[0].server_ids.is_empty());
    assert_eq!(tree.skills[0].folder.as_ref(), Some(&skills));
    assert_eq!(tree.mcp_servers[0].folder.as_ref(), Some(&mail));
    assert_eq!(
        tree.mcp_servers[0].skipped_version.as_deref(),
        Some("1.2.3")
    );
    assert_eq!(tree.clis[0].command, "gh pr");
    assert_eq!(tree.clis[0].folder.as_ref(), Some(&tools));
    let named = |folder: &String| tree.folders.iter().find(|held| held.id == *folder);
    assert_eq!(named(&skills).unwrap().name, "Reviews");

    space.capabilities_delete_folder(tools).unwrap();
    space.capabilities_delete_cli(cli).unwrap();
    space.capabilities_delete_set(set).unwrap();
    let tree = space.capabilities().unwrap();
    assert!(tree.sets.is_empty() && tree.clis.is_empty());
    assert_eq!(tree.folders.len(), 2);
}

#[test]
fn choosing_what_is_already_so_succeeds_and_records_nothing() {
    let space = Space::new("capability-no-change");
    space.capabilities().unwrap();
    let skill = space.capabilities_new_skill("review".into(), "Checks.".into(), true, None);
    let skill = skill.unwrap();
    let server = space.capabilities_new_mcp_server("mail".into(), false, None);
    let server = server.unwrap();
    let set = space.capabilities_new_set("Hiring".into()).unwrap();
    let cli = space.capabilities_new_cli("GitHub".into(), "gh".into(), "Issues.".into());
    let cli = cli.unwrap();
    let folder = space.capabilities_new_folder(BridgeFolderKind::Cli, "Daily".into());
    let folder = folder.unwrap();
    let choose = || {
        [
            space.capabilities_rename_set(set.clone(), "Hiring".into()),
            space.capabilities_switch_in_set(set.clone(), skill.clone(), true),
            space.capabilities_set_default_set(Some(set.clone())),
            space.capabilities_edit_cli(
                cli.clone(),
                "GitHub".into(),
                "gh".into(),
                "Issues.".into(),
            ),
            space.capabilities_rename_folder(folder.clone(), "Daily".into()),
            space.capabilities_move_to_folder(
                cli.clone(),
                BridgeFolderKind::Cli,
                Some(folder.clone()),
            ),
            space.capabilities_skip_version(server.clone(), "1.2.3".into()),
            space.capabilities_rename(skill.clone(), "review".into()),
            space.capabilities_set_description(skill.clone(), "Checks.".into()),
            space.capabilities_set_by_name(skill.clone(), true),
        ]
    };
    assert_eq!(choose(), [const { Ok(()) }; 10]);
    let changes = space.hear(1, all_of(BridgeResourceKind::Capabilities));
    let opened = changes.lock().unwrap().len();
    assert_eq!(choose(), [const { Ok(()) }; 10]);
    assert_eq!(changes.lock().unwrap().len(), opened);
}

#[test]
fn a_set_name_a_host_would_refuse_never_keeps_the_other_capabilities_from_it() {
    let long = "é".repeat(40);
    let names = [
        "Hiring",
        "hiring",
        "Dev\u{200b}\u{202e}",
        "\u{200b}",
        &long,
        &long,
    ];
    let sets = names.iter().enumerate().map(|(at, name)| ExportedSet {
        id: format!("s{at}"),
        name: (*name).to_owned(),
        ..ExportedSet::default()
    });
    let export = CapabilityExport {
        sets: sets.collect(),
        ..CapabilityExport::default()
    };
    let sent = host_sets(&export).sets;
    let sent: Vec<_> = sent.iter().map(|set| set.name.as_str()).collect();
    let (cut, second) = ("é".repeat(32), "é".repeat(31) + " 2");
    assert_eq!(sent, ["Hiring", "hiring 2", "Dev", "Set", &cut, &second]);
}

#[test]
fn tool_names_a_host_would_refuse_never_keep_the_other_capabilities_from_it() {
    let many = (0..MAX_TOOLS).map(|at| (format!("a{at}"), false));
    let odd = ["\u{200b}", "se\u{202e}nd", " read"].map(|name| (name.to_owned(), true));
    let tools = many.chain(odd).chain([("read".to_owned(), true)]);
    let set = ExportedSet {
        id: "s".into(),
        name: "Hiring".into(),
        tools: [("mail".into(), ToolChoice::Selected(tools.collect()))].into(),
        ..ExportedSet::default()
    };
    let export = CapabilityExport {
        sets: vec![set],
        ..CapabilityExport::default()
    };
    let sent = host_sets(&export).sets.remove(0).tools.remove(0);
    assert_eq!(sent.tools.len(), MAX_TOOLS);
    let on: Vec<_> = sent.tools.iter().filter(|tool| tool.enabled).collect();
    assert_eq!(on.len(), 1);
    assert_eq!(on[0].name, "read");
}
