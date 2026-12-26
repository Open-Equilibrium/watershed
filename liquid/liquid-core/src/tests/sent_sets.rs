use automerge::transaction::Transactable;
use capability_rules::{MAX_TOOLS, Room, ToolChoice};

use super::{Flaky, apply, created};
use crate::capability_set::{ExportedSet, SETS, as_sent};
use crate::model::NAME;
use crate::{Document, Mutation, PersonId, SetId, Workspace};

#[path = "../../../../shared/capability-rules/tests/weight.rs"]
mod weight;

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
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    created(&mut workspace, Mutation::CreateCapabilities { id: None });
    let area = workspace.capabilities_area().unwrap().unwrap();
    for (at, name) in names.into_iter().enumerate() {
        let id = SetId::parse(&format!("{at:0>32}")).unwrap();
        let create = Mutation::CreateSet {
            name: format!("Made {at}"),
            id: id.clone(),
        };
        apply(&mut workspace, create).unwrap();
        let doc = workspace.doc(&Document::Area(area.clone())).unwrap();
        let set = SETS.find(doc, id.as_str()).unwrap();
        doc.put(&set, NAME, name).unwrap();
    }
    let sent = workspace.export_capabilities().unwrap().sets;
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
    let sent = as_sent([set].into_iter()).remove(0).tools.remove("mail");
    let Some(ToolChoice::Selected(sent)) = sent else {
        panic!("{sent:?}")
    };
    assert_eq!(sent.len(), MAX_TOOLS);
    let on: Vec<_> = sent.iter().filter(|(_, on)| **on).collect();
    assert_eq!(on, [(&"read".to_owned(), &true)]);
}

#[test]
fn a_workspace_weighs_exactly_what_a_host_counts() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    created(&mut workspace, Mutation::CreateCapabilities { id: None });
    let set = SetId::new().unwrap();
    let create = Mutation::CreateSet {
        name: "Hiring".into(),
        id: set.clone(),
    };
    apply(&mut workspace, create).unwrap();
    apply(&mut workspace, Mutation::DeleteSet { set }).unwrap();
    let (instructions, skills, servers) = weight::weighed();
    let given = |texts: &weight::Texts| {
        let texts = texts.clone().into_iter();
        texts.map(|(name, text)| (name, Some(text))).collect()
    };
    let files = skills.clone().into_iter();
    let take_over = Mutation::TakeOver {
        host: "Laptop".into(),
        instructions: given(&instructions),
        skills: files.map(|(name, files)| (name, Some(files))).collect(),
        mcp_servers: given(&servers),
        sets: Default::default(),
    };
    apply(&mut workspace, take_over).unwrap();
    let mut export = |limit| workspace.export_within(Room::of("All texts", limit));
    let sent = export(weight::WEIGHT).unwrap();
    assert_eq!((sent.instructions, sent.skills), (instructions, skills));
    assert!(sent.sets.is_empty() && export(weight::WEIGHT - 1).is_err());
}
