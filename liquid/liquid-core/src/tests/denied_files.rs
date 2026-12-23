use super::commands::{agent, page_in};
use super::*;
use crate::ProposalId;

struct Proposed {
    workspace: Workspace<Flaky>,
    owner: Actor,
    area: AreaId,
    photo: AttachmentId,
    proposal: ProposalId,
}

fn proposed() -> Proposed {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let page = page_in(&mut workspace, &area, "Photos");
    let setup = RoleSetup {
        name: "Suggests".into(),
        grants: vec![Grant {
            target: Target::Area(area.clone()),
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
    Proposed {
        workspace,
        owner,
        area,
        photo,
        proposal,
    }
}

#[test]
fn a_denied_proposal_gives_up_its_file_in_the_same_write() {
    let Proposed {
        mut workspace,
        owner,
        photo,
        proposal,
        ..
    } = proposed();
    workspace.store.writes_left = Some(1);
    workspace
        .deny(&owner, &Permission::Owner, &proposal)
        .unwrap();
    assert_eq!(workspace.attachment_size(&photo), Ok(None));
}

#[test]
fn a_proposal_is_denied_and_its_file_kept_while_another_page_cannot_be_read() {
    let Proposed {
        mut workspace,
        owner,
        area,
        photo,
        proposal,
    } = proposed();
    let other = page_in(&mut workspace, &area, "Broken");
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Page(other));
    let mut workspace = Workspace::open(store).unwrap();
    workspace
        .deny(&owner, &Permission::Owner, &proposal)
        .unwrap();
    assert!(workspace.proposals().unwrap().is_empty());
    assert_eq!(workspace.attachment_size(&photo), Ok(Some(5)));
}
