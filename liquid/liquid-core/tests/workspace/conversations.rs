use std::slice::from_ref;

use liquid_core::{
    Actor, Applied, BlockId, BlockKind, Capability, Conversation, ConversationThread, Error, Found,
    LeftOut, MAX_CONVERSATION_TEXT, Mutation, Operation, PageId, Target, Template, ViewId,
};
use serde_json::json;

use super::{entries, kinds};
use crate::common::*;

fn thread(id: &str, title: &str) -> ConversationThread {
    ConversationThread {
        address: Some("studio.example:4000".into()),
        environment: "env-studio".into(),
        thread: id.into(),
        title: title.into(),
    }
}

fn add(page: &PageId, conversation: Option<ConversationThread>) -> Mutation {
    Mutation::AddConversationBlock {
        page: page.clone(),
        after: None,
        id: None,
        conversation,
    }
}

struct Desk {
    w: Workspace,
    page: PageId,
    block: BlockId,
    view: ViewId,
}

impl Desk {
    fn new(conversation: Option<ConversationThread>) -> Self {
        let (mut w, _, page) = private_page("Release");
        let (block, view) = block(&mut w, add(&page, conversation));
        Self {
            w,
            page,
            block,
            view,
        }
    }

    fn conversation(&mut self) -> Conversation {
        self.w
            .conversation(&self.page, &self.block)
            .unwrap()
            .unwrap()
    }

    fn set(&mut self, conversation: ConversationThread) -> Result<Applied, Error> {
        let set = Mutation::SetConversation {
            page: self.page.clone(),
            block: self.block.clone(),
            conversation,
        };
        apply(&mut self.w, set)
    }

    fn follow(&mut self, title: &str) -> Result<Applied, Error> {
        let follow = Mutation::FollowConversationTitle {
            page: self.page.clone(),
            block: self.block.clone(),
            title: title.into(),
        };
        apply(&mut self.w, follow)
    }

    fn resize(&mut self, height: u16) -> Result<Applied, Error> {
        let resize = Mutation::SetConversationHeight {
            page: self.page.clone(),
            block: self.block.clone(),
            height,
        };
        apply(&mut self.w, resize)
    }

    fn title(&mut self) -> String {
        self.conversation().thread.unwrap().title
    }
}

#[test]
fn a_chat_block_keeps_which_thread_it_shows_and_its_height() {
    let mut desk = Desk::new(None);
    assert_eq!(kinds(&mut desk.w, &desk.page), [BlockKind::Conversation]);
    assert_eq!(desk.conversation(), Conversation::default());

    let fix = thread("thread-1", "Fix the login");
    desk.set(fix.clone()).unwrap();
    desk.resize(480).unwrap();
    let shown = Conversation {
        thread: Some(fix.clone()),
        height: Some(480),
    };
    assert_eq!(desk.conversation(), shown);
    assert!(matches!(desk.set(fix), Err(Error::NoChange)));
    assert!(matches!(desk.resize(480), Err(Error::NoChange)));

    let here = ConversationThread {
        address: None,
        ..thread("thread-2", "Notes")
    };
    desk.set(here.clone()).unwrap();
    assert_eq!(desk.conversation().thread, Some(here));

    let started = Desk::new(Some(thread("thread-3", "Ship it"))).title();
    assert_eq!(started, "Ship it");

    let long = ConversationThread {
        address: Some("x".repeat(MAX_CONVERSATION_TEXT + 1)),
        ..thread("thread-4", "Long")
    };
    assert!(matches!(desk.set(long), Err(Error::TooLong)));
}

#[test]
fn undo_takes_back_the_chosen_thread_and_passes_over_a_followed_title() {
    let mut desk = Desk::new(None);
    desk.set(thread("thread-1", "Fix the login")).unwrap();
    desk.set(thread("thread-2", "New thread")).unwrap();
    desk.follow("Write the release notes").unwrap();

    desk.w.undo(&owner()).unwrap().unwrap();
    desk.follow("Fix the login page").unwrap();
    desk.w.redo(&owner()).unwrap().unwrap();
    assert_eq!(desk.title(), "Write the release notes");
}

#[test]
fn a_copy_shows_the_same_thread_until_one_of_the_two_chooses_another() {
    let mut desk = Desk::new(Some(thread("thread-1", "Fix the login")));
    desk.resize(600).unwrap();
    desk.follow("Fix the login page").unwrap();
    let copy = block(
        &mut desk.w,
        Mutation::CopyBlock {
            page: desk.page.clone(),
            after: Some(desk.view.clone()),
            source: desk.page.clone(),
            view: desk.view.clone(),
        },
    )
    .0;
    assert_eq!(
        desk.w.conversation(&desk.page, &copy).unwrap().unwrap(),
        desk.conversation()
    );
    desk.set(thread("thread-2", "Notes")).unwrap();
    let kept = desk
        .w
        .conversation(&desk.page, &copy)
        .unwrap()
        .unwrap()
        .thread;
    assert_eq!(kept.unwrap().title, "Fix the login page");

    let moved = ConversationThread {
        address: None,
        ..thread("thread-1", "Copied thread")
    };
    desk.set(moved).unwrap();
    assert_eq!(desk.title(), "Copied thread");
}

#[test]
fn an_export_and_an_agent_reading_the_page_get_only_the_title() {
    let mut desk = Desk::new(Some(thread("thread-1", "Fix the login")));
    let export = desk.w.export_markdown(&desk.page, false).unwrap();
    assert_eq!(export.files[0].text, "# Release\n");
    let left_out = LeftOut {
        kind: BlockKind::Conversation,
        name: "Fix the login".into(),
    };
    assert_eq!(export.left_out, [left_out]);
    let copied = desk.w.block_markdown(&desk.page, &desk.view).unwrap();
    assert_eq!(copied, "Fix the login");

    let reader = scribe(&mut desk.w, Template::CanView);
    let asked = json!({"page": desk.page.to_string()});
    let (read, _) = desk.w.cli(reader, "page read", asked).unwrap();
    assert_eq!(
        read["left_out"],
        json!([{"kind": "conversation", "name": "Fix the login"}])
    );

    desk.follow("Fix the sign-up").unwrap();
    assert!(desk.w.search("login", Found::Text, 10).unwrap().is_empty());
}

#[test]
fn history_names_the_thread_and_not_its_ids() {
    let mut desk = Desk::new(None);
    let action = desk
        .set(thread("thread-1", "Fix the login"))
        .unwrap()
        .action;
    assert_eq!(
        entries(&mut desk.w)[0].title,
        "Changed a Block on “Release”"
    );
    let changes = desk.w.changes(from_ref(&action)).unwrap();
    assert_eq!(
        (changes[0].kind.as_str(), changes[0].after.as_deref()),
        ("Conversation", Some("Fix the login"))
    );
}

#[test]
fn an_agent_places_and_changes_a_chat_block_only_as_far_as_the_page_allows() {
    let mut desk = Desk::new(Some(thread("thread-1", "Fix the login")));
    let page = desk.page.clone();
    let writes = [
        add(&page, Some(thread("thread-2", "Notes"))),
        Mutation::SetConversation {
            page: page.clone(),
            block: desk.block.clone(),
            conversation: thread("thread-2", "Notes"),
        },
        Mutation::FollowConversationTitle {
            page: page.clone(),
            block: desk.block.clone(),
            title: "Notes".into(),
        },
        Mutation::SetConversationHeight {
            page: page.clone(),
            block: desk.block.clone(),
            height: 600,
        },
    ];
    let act = |w: &mut Workspace, actor: &Actor, mutation: &Mutation| {
        apply_as(w, actor, mutation.clone())
    };
    let reader = scribe(&mut desk.w, Template::CanView);
    for write in &writes {
        assert!(matches!(
            act(&mut desk.w, &reader, write),
            Err(Error::Denied {
                capability: Capability::Apply,
                ..
            })
        ));
    }

    let area = desk.w.areas().unwrap()[0].id.clone();
    let suggests = vec![grant(Target::Area(area), SUGGEST)];
    let proposer = role(&mut desk.w, suggests, vec![]);
    allow_role(&mut desk.w, proposer);
    for write in &writes {
        act(&mut desk.w, &reader, write).unwrap();
        let newest = desk.w.history(None, 1).unwrap().remove(0);
        assert!(matches!(newest.operation, Operation::Proposed { .. }));
    }
    assert_eq!(kinds(&mut desk.w, &page).len(), 1);
    assert_eq!(desk.title(), "Fix the login");
}

#[test]
fn a_waiting_removal_keeps_a_replacement_thread_with_the_same_title() {
    let mut d = Desk::new(Some(thread("first", "Notes")));
    let agent = scribe(&mut d.w, Template::CanSuggest);
    let proposed = apply_as(&mut d.w, &agent, remove_view(&d.page, &d.view)).unwrap();
    let id = id_of!(Proposal, proposed.created.unwrap());
    let replacement = thread("second", "Notes");
    d.set(replacement.clone()).unwrap();
    d.w = Workspace::open(d.w.into_store()).unwrap();
    assert_eq!(d.conversation().thread, Some(replacement));
    let result = d.w.approve(&owner(), &liquid_core::Permission::Owner, &id);
    let views = d.w.views(&d.page, 0, 10).unwrap();
    assert!(views.iter().any(|view| view.id == d.view), "{result:?}");
}
