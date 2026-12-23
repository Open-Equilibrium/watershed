use super::commands::{agent, page_in};
use super::*;

#[test]
fn a_denied_proposal_gives_up_its_file_in_the_same_write() {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let page = page_in(&mut workspace, &area, "Photos");
    let setup = RoleSetup {
        name: "Suggests".into(),
        grants: vec![Grant {
            target: Target::Area(area),
            allows: Allows {
                read: true,
                propose: true,
                ..Allows::default()
            },
        }],
        sensitive: Vec::new(),
    };
    let Created::Role(role) = created(&mut workspace, Mutation::CreateRole { setup }) else {
        panic!("a Role")
    };
    let suggests = Mutation::SetAgentRole {
        agent: AgentProfileId::new("scribe"),
        role: role.clone(),
    };
    apply(&mut workspace, suggests).unwrap();
    let scribe = agent(&mut workspace, role);
    let mut upload = workspace.begin_upload(&owner, 5).unwrap();
    workspace.upload(&mut upload, b"photo").unwrap();
    let photo = workspace.finish_upload(upload).unwrap().id;
    let add = Mutation::AddMediaBlock {
        id: None,
        page,
        after: None,
        name: "photo.png".into(),
        media_type: "image/png".into(),
        attachment: photo.clone(),
    };
    let add = Request {
        actor: scribe,
        origin: Origin::Cli,
        mutation: add,
    };
    workspace.apply(add).unwrap();
    let proposal = workspace.proposals().unwrap()[0].id.clone();

    workspace.store.writes_left = Some(1);
    workspace
        .deny(&owner, &Permission::Owner, &proposal)
        .unwrap();
    assert_eq!(workspace.attachment_size(&photo), Ok(None));
}
