use liquid_core::{AgentProfileId, BlockId, Capability, Error, MovedSince, Mutation, Place, Since};

use super::automation::{step, when};
use super::space::{Space, all_of, every_entry, mutation, number, query, written};
use crate::api::automation::{BridgeStep, BridgeStepKind, BridgeTriggerKind};
use crate::api::database::{BridgeCellKind, BridgeFieldKind};
use crate::api::history::{
    BridgeActor, BridgeActorKind, BridgeEntryQuery, BridgeLeft, BridgeReviewMarkKind,
    BridgeWorkedOn,
};
use crate::api::role::{
    BridgeAgentRole, BridgeAllows, BridgeGrant, BridgeRoleSetup, BridgeSensitive, BridgeTargetKind,
    BridgeTemplate,
};
use crate::api::workspace::{
    BridgeAgentGrant, BridgeGrantState, BridgeProposal, BridgeResource, BridgeResourceKind,
};

const READ: BridgeAllows = BridgeAllows {
    read: true,
    comment: false,
    propose: false,
    apply: false,
    approve: false,
    manage: false,
};

pub(super) const EDIT: BridgeAllows = BridgeAllows {
    apply: true,
    ..READ
};

fn grant(kind: BridgeTargetKind, id: &str, allows: BridgeAllows) -> BridgeGrant {
    BridgeGrant {
        kind,
        id: Some(id.into()),
        allows,
        actions: None,
    }
}

pub(super) fn every_kind() -> Vec<BridgeSensitive> {
    vec![
        BridgeSensitive::Deletion,
        BridgeSensitive::Permission,
        BridgeSensitive::Grant,
        BridgeSensitive::Automation,
    ]
}

pub(super) fn setup(sensitive: Vec<BridgeSensitive>, grants: Vec<BridgeGrant>) -> BridgeRoleSetup {
    BridgeRoleSetup {
        name: "Budget editor".into(),
        sensitive,
        grants,
    }
}

fn template(space: &Space, wanted: BridgeTemplate) -> String {
    let mut roles = space.find(query!(Roles)).roles.into_iter();
    let role = roles.find(|role| role.template == Some(wanted));
    role.unwrap().id
}

fn proposals(space: &Space) -> Vec<BridgeProposal> {
    space.find(query!(Proposals)).proposals
}

#[test]
fn a_role_keeps_its_grants_and_protection_refuses_the_run_of_an_automation() {
    let space = Space::new("roles");
    let table = space.table("Expenses");
    let csv = space.file("bank.csv", "Date\n");
    let source = space.add_source(space.area.clone(), None, csv).unwrap();
    let grants = vec![
        grant(BridgeTargetKind::Area, &space.area, EDIT),
        grant(BridgeTargetKind::Page, &space.page, EDIT),
        grant(BridgeTargetKind::Source, &source, READ),
        grant(BridgeTargetKind::Table, &table, EDIT),
    ];
    let given = setup(every_kind(), grants);
    let editor = space.make(mutation!(CreateRole, role_setup = given.clone()));
    let editor = editor.role.unwrap();
    let roles = space.find(query!(Roles)).roles;
    let templates: Vec<_> = roles.iter().map(|role| role.template).collect();
    assert_eq!(
        templates,
        [
            Some(BridgeTemplate::CanManage),
            Some(BridgeTemplate::CanEdit),
            Some(BridgeTemplate::CanSuggest),
            Some(BridgeTemplate::CanComment),
            Some(BridgeTemplate::CanView),
            None
        ]
    );
    assert_eq!(roles[5].setup, given);
    let writes = vec![grant(BridgeTargetKind::Source, &source, EDIT)];
    let writes = mutation!(SetRole, role = &editor, role_setup = setup(vec![], writes));
    let refused = space.apply(writes).unwrap_err();
    assert_eq!(refused, "the value is not of its kind or not valid");

    let notify = BridgeStep {
        message: Some("A row".into()),
        table: Some(table.clone()),
        ..step(BridgeStepKind::AddRow)
    };
    let round = when(BridgeTriggerKind::RowAdded, &table, None, vec![notify]);
    let round = space.make(mutation!(CreateAutomation, automation_setup = round));
    let round = round.automation.unwrap();
    space.make(mutation!(
        SetAutomationRole,
        automation = &round,
        role = &editor
    ));
    assert_eq!(space.find(query!(Automations)).automations[0].role, editor);
    let allows = || space.find(query!(Allows, block = &table)).allows.remove(5);
    assert_eq!((allows().role, allows().allows), (editor.clone(), EDIT));
    let kept = || vec![editor.clone()];
    space.make(mutation!(ProtectTable, block = &table));
    space.make(mutation!(ProtectPage, page = &space.page, roles = kept()));
    space.make(mutation!(ProtectSource, source = &source, roles = kept()));
    let protected = || {
        let source = &space.sources(space.area.clone()).unwrap()[0];
        let table = &space.find(query!(Tables)).tables[0];
        [
            table.protected,
            space.pages()[0].protected,
            source.protected,
        ]
    };
    assert_eq!(protected(), [true; 3]);
    assert!(!allows().allows.apply);
    let ran = space
        .make(mutation!(AddRow, block = &table, last = true))
        .ran;
    let refused = "its Role allows no Apply on “Expenses”";
    assert_eq!(ran[0].failure.as_deref(), Some(refused));
    space.make(mutation!(UnprotectTable, block = &table));
    space.make(mutation!(UnprotectPage, page = &space.page));
    space.make(mutation!(UnprotectSource, source = &source));
    assert_eq!(protected(), [false; 3]);
    let used = space.apply(mutation!(RemoveRole, role = &editor));
    assert!(used.is_err(), "an Automation runs under it");
}

#[test]
fn a_role_that_reads_and_comments_adds_a_comment_and_changes_nothing_else() {
    let space = Space::new("commenter");
    let table = space.table("Tickets");
    let comments = BridgeAllows {
        comment: true,
        ..READ
    };
    let given = setup(
        vec![],
        vec![grant(BridgeTargetKind::Area, &space.area, comments)],
    );
    let role = space.make(mutation!(CreateRole, role_setup = given.clone()));
    let role = role.role.unwrap();
    let mut roles = space.find(query!(Roles)).roles.into_iter();
    assert_eq!(roles.find(|kept| kept.id == role).unwrap().setup, given);
    let mut allows = space
        .find(query!(Allows, block = &table))
        .allows
        .into_iter();
    let allowed = allows.find(|kept| kept.role == role).unwrap();
    assert_eq!(allowed.allows, comments);

    space.make(mutation!(SetAgentRole, agent = "scribe", role = &role));
    space.as_scribe(Mutation::AddComment {
        page: space.page_id(),
        text: "Which zebra?".into(),
        answers: None,
        id: None,
    });
    let said = space.find(query!(Comments, page = &space.page));
    assert_eq!(said.comments.unwrap().comments[0].text, "Which zebra?");
    let row = Mutation::AddRow {
        block: liquid_core::BlockId::parse(&table).unwrap(),
        place: Place::Last,
        cells: Vec::new(),
    };
    assert!(space.scribe_tries(row).is_err());
    assert_eq!(space.find(query!(Rows, block = &table)).count, 0);
    assert!(proposals(&space).is_empty());
}

#[test]
fn an_agent_change_waits_as_a_proposal_until_a_person_decides() {
    let space = Space::new("proposals");
    let edit = template(&space, BridgeTemplate::CanEdit);
    space.make(mutation!(SetAgentRole, agent = "scribe", role = &edit));
    let role = |agent: &str| BridgeAgentRole {
        agent: agent.into(),
        role: edit.clone(),
    };
    let roles = space.find(query!(AgentRoles)).agent_roles;
    assert_eq!(roles, ["scribe", "liquid-ai", "other-agents"].map(role));

    let doomed = space.make(mutation!(CreatePage, area = &space.area, text = "Porto"));
    let doomed = liquid_core::PageId::parse(&doomed.page.unwrap()).unwrap();
    space.as_scribe(Mutation::DeletePage {
        page: doomed.clone(),
    });
    let waiting = proposals(&space).remove(0);
    assert_eq!(waiting.thread.as_deref(), Some("thread-scribe"));
    assert_eq!(waiting.sensitive, Some(BridgeSensitive::Deletion));
    assert_eq!(waiting.description, "Deleted the Page “Porto”");
    let agent = &waiting.actor;
    assert_eq!(
        (agent.kind, agent.id.as_str()),
        (BridgeActorKind::Agent, "scribe")
    );
    let newest = || space.entries(every_entry()).remove(0);
    assert_eq!(newest().title, "Proposed: Deleted the Page “Porto”");
    space.deny(waiting.id).unwrap();
    assert!(proposals(&space).is_empty());
    assert_eq!(space.pages().len(), 2);
    let denied = newest();
    assert_eq!(denied.title, "Denied: Deleted the Page “Porto”");

    space.as_scribe(Mutation::DeletePage { page: doomed });
    space.approve(proposals(&space).remove(0).id, None).unwrap();
    assert_eq!(space.pages().len(), 1);
    let approved = newest();
    assert_eq!(approved.title, "Deleted the Page “Porto”");
    assert_eq!(approved.actor, waiting.actor);
    let person = BridgeActor {
        kind: BridgeActorKind::Person,
        id: waiting.actor.person.unwrap(),
        person: None,
        host: None,
    };
    assert_eq!(approved.approver.as_ref(), Some(&person));
    assert_eq!(denied.approver, Some(person));
}

#[test]
fn each_write_is_announced_once_with_what_its_automation_changed() {
    for (name, asked) in [("Log", 0), ("Asked", 1)] {
        announced_once_per_write(name, asked);
    }
}

#[test]
fn a_proposal_tells_what_it_would_lose_and_allowing_it_unseen_changes_nothing() {
    let space = Space::new("proposal-loss");
    let table = space.table("People");
    let phone = space.field(&table, "Phone", BridgeFieldKind::Text);
    let person = space.row(&table);
    let write = |value: &str| {
        space.fill(
            &table,
            &person,
            &phone,
            written(BridgeCellKind::Text, value),
        )
    };
    let held = || {
        let rows = space.find(query!(Rows, block = &table)).rows;
        let mut cells = rows.into_iter().flat_map(|row| row.cells);
        cells.find(|cell| cell.field == phone).unwrap().value
    };
    write("0660123");
    space.as_scribe(Mutation::SetFieldKind {
        block: liquid_core::BlockId::parse(&table).unwrap(),
        field: liquid_core::FieldId::parse(&phone).unwrap(),
        kind: liquid_core::FieldKind::Number,
        several: false,
    });
    let waiting = proposals(&space).remove(0);
    let loss = waiting.loss.unwrap();
    let field = &loss.fields[0];
    assert_eq!(
        (&field.table, field.name.as_str(), field.rows),
        (&table, "Phone", 1)
    );
    assert_eq!(field.kind, Some(BridgeFieldKind::Number));
    assert_eq!(
        (field.shown[0].from.as_str(), field.shown[0].to.as_str()),
        ("0660123", "660123")
    );
    assert_eq!(space.approve(waiting.id.clone(), None), Ok(None));
    assert_eq!(held().text.as_deref(), Some("0660123"));
    write("0660999");
    assert_eq!(space.approve(waiting.id.clone(), Some(loss.mark)), Ok(None));
    assert_eq!(held().text.as_deref(), Some("0660999"));
    let now = proposals(&space).remove(0).loss.unwrap();
    assert_eq!((now.fields.len(), now.fields[0].rows), (1, 1));
    let shown = &now.fields[0].shown;
    assert_eq!(
        (shown.len(), shown[0].from.as_str(), shown[0].to.as_str()),
        (1, "0660999", "660999")
    );
    assert!(space.approve(waiting.id, Some(now.mark)).unwrap().is_some());
    assert!(proposals(&space).is_empty());
    assert_eq!(held().number, 660_999.);
}

#[test]
fn what_a_proposal_would_change_names_the_table_to_follow() {
    let space = Space::new("proposal-follows");
    let table = space.table("People");
    let phone = space.field(&table, "Phone", BridgeFieldKind::Text);
    let person = space.row(&table);
    space.make(mutation!(
        SetAgentRole,
        agent = "scribe",
        role = &template(&space, BridgeTemplate::CanSuggest)
    ));
    space.as_scribe(Mutation::SetCell {
        block: liquid_core::BlockId::parse(&table).unwrap(),
        row: liquid_core::RowId::parse(&person).unwrap(),
        field: liquid_core::FieldId::parse(&phone).unwrap(),
        value: liquid_core::Cell::Text("0660".into()),
    });
    let waiting = proposals(&space).remove(0);
    let proposed = space.proposed_changes(waiting.id).unwrap();
    assert_eq!(proposed.changes[0].after.as_deref(), Some("0660"));
    let followed = BridgeResource {
        block: Some(table),
        ..all_of(BridgeResourceKind::Table)
    };
    assert_eq!(proposed.follows, [followed]);
}

fn announced_once_per_write(name: &str, own: usize) {
    let space = Space::new(&format!("proposal-automation-{name}"));
    let asked = space.table("Asked");
    let log = if name == "Asked" {
        asked.clone()
    } else {
        space.table(name)
    };
    let copy = BridgeStep {
        table: Some(log.clone()),
        ..step(BridgeStepKind::AddRow)
    };
    let copy = when(BridgeTriggerKind::RowAdded, &asked, None, vec![copy]);
    space.make(mutation!(CreateAutomation, automation_setup = copy));
    let propose = BridgeAllows {
        propose: true,
        ..READ
    };
    let grants = vec![grant(BridgeTargetKind::Area, &space.area, propose)];
    let role = mutation!(CreateRole, role_setup = setup(vec![], grants));
    let role = space.make(role).role.unwrap();
    space.make(mutation!(SetAgentRole, agent = "scribe", role = &role));
    space.as_scribe(Mutation::AddRow {
        block: liquid_core::BlockId::parse(&asked).unwrap(),
        place: Place::Last,
        cells: Vec::new(),
    });
    let heard = space.hear(
        1,
        BridgeResource {
            block: Some(log.clone()),
            ..all_of(BridgeResourceKind::Table)
        },
    );
    let before = heard.lock().unwrap().len();
    let rows = || space.find(query!(Rows, block = &log)).count as usize;
    space.approve(proposals(&space).remove(0).id, None).unwrap();
    assert_eq!(rows(), own);
    assert_eq!(heard.lock().unwrap().len(), before + own, "{name}");
    assert!(space.entries(every_entry()).remove(0).quiet);
    space.row(&asked);
    assert_eq!(rows(), own * 2 + 1);
    assert_eq!(heard.lock().unwrap().len(), before + own * 2 + 1, "{name}");
}

#[test]
fn an_agent_thread_asks_and_the_person_allows_denies_or_revokes_it() {
    let space = Space::new("grant-bridge");
    let profile = AgentProfileId::new("scribe");
    let [edit, suggest, comment, view] = [
        BridgeTemplate::CanEdit,
        BridgeTemplate::CanSuggest,
        BridgeTemplate::CanComment,
        BridgeTemplate::CanView,
    ]
    .map(|known| template(&space, known));
    let offered = vec![edit.clone(), suggest, comment, view];
    let asked = |thread: &str| BridgeAgentGrant {
        host: "desk".into(),
        host_name: String::new(),
        linked: false,
        thread: thread.into(),
        profile: "scribe".into(),
        role: None,
        area: None,
        expires: None,
        state: BridgeGrantState::Requested,
        offered: offered.clone(),
    };
    for thread in ["thread-b", "thread-a"] {
        let refused = space
            .with_core(|core| core.agent_actor("desk", thread, Some(&profile), &mut Vec::new()))
            .unwrap();
        assert_eq!(refused.unwrap_err().code, "no_grant");
    }
    let grants = || space.find(query!(AgentGrants)).agent_grants;
    assert_eq!(grants(), [asked("thread-a"), asked("thread-b")]);
    let (thread, area) = ("thread-b".to_owned(), Some(space.area.clone()));
    let allow = (edit.clone(), area.clone(), Some(9_000));
    space
        .allow_agent_grant(
            "desk".into(),
            thread.clone(),
            "scribe".into(),
            allow.0,
            allow.1,
            allow.2,
        )
        .unwrap();
    space
        .deny_agent_grant("desk".into(), "thread-a".into())
        .unwrap();
    let denied = BridgeAgentGrant {
        state: BridgeGrantState::Denied,
        offered: Vec::new(),
        ..asked("thread-a")
    };
    let allowed = BridgeAgentGrant {
        role: Some(edit),
        area,
        expires: Some(9_000),
        state: BridgeGrantState::Allowed,
        offered: Vec::new(),
        ..asked("thread-b")
    };
    assert_eq!(grants(), [denied, allowed]);
    space.revoke_agent_grant("desk".into(), thread).unwrap();
    assert_eq!(grants()[1].state, BridgeGrantState::Revoked);
}

#[test]
fn undo_redo_and_revert_tell_what_others_added() {
    let space = Space::new("undo-left");
    let shared = || {
        let made = space.make(mutation!(AddSection, page = &space.page, text = "Plans"));
        let section = made.block.unwrap();
        space.as_scribe(Mutation::EditSection {
            page: space.page_id(),
            block: liquid_core::BlockId::parse(&section).unwrap(),
            edits: vec![liquid_core::SectionEdit::Splice {
                at: 6,
                delete: 0,
                insert: " for Rome".into(),
            }],
        });
        (section, made.action)
    };
    let (section, _) = shared();
    let nothing = BridgeLeft {
        cells: 0,
        texts: 0,
        blocks: 0,
        hidden: 0,
        views: 0,
        app_views: 0,
        purged: 0,
    };
    let stays = BridgeLeft {
        blocks: 1,
        ..nothing
    };
    assert_eq!(space.undo().unwrap(), Some(stays));
    assert_eq!(space.text(&section), [" for Rome"]);
    assert_eq!(space.redo().unwrap(), Some(nothing));
    assert_eq!(space.text(&section), ["Plans for Rome"]);
    let (section, action) = shared();
    let reverted = space.revert(vec![action], None).unwrap();
    assert_eq!((reverted.left, reverted.conflict), (Some(stays), false));
    assert_eq!(space.text(&section), [" for Rome"]);
}

#[test]
fn an_agents_change_waits_for_review_marked_on_its_page_until_kept() {
    let space = Space::new("review");
    let added = space.as_scribe(Mutation::AddSection {
        id: None,
        page: space.page_id(),
        after: None,
        text: "Tram 28".into(),
    });
    let action = added.action.to_string();
    let pending = space.to_review().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(
        (&pending[0].action, &pending[0].pages[0]),
        (&action, &space.page)
    );
    let marks = space.review_marks(space.page.clone()).unwrap();
    assert_eq!((marks.created, marks.marks.len()), (None, 1));
    assert_eq!(marks.marks[0].kind, BridgeReviewMarkKind::Block);
    assert_eq!(marks.marks[0].action, action);
    let waiting = || {
        space.entries(BridgeEntryQuery {
            to_review: true,
            ..every_entry()
        })
    };
    assert_eq!(waiting().len(), 1);
    let heard = space.hear(1, all_of(BridgeResourceKind::Reviews));
    let before = heard.lock().unwrap().len();
    space.keep(vec![action]).unwrap();
    assert!(heard.lock().unwrap().len() > before);
    assert!(space.to_review().unwrap().is_empty() && waiting().is_empty());
    let agents = BridgeEntryQuery {
        agents: true,
        ..every_entry()
    };
    let kept_by = space.entries(agents).remove(0).kept_by.unwrap();
    assert_eq!(kept_by.kind, BridgeActorKind::Person);
}

#[test]
fn history_reverts_undoes_previews_restores_and_deletes_for_good() {
    let space = Space::new("history");
    let (page, block) = (&space.page, &space.block);
    let splice = |text| super::workspace::typed(page, block, 1, text);
    let typed = space.make(splice("Ours: ")).action;
    let newest = || space.entries(every_entry()).remove(0);
    let entry = newest();
    assert_eq!(entry.actions, std::slice::from_ref(&typed));
    assert_eq!(entry.actor.kind, BridgeActorKind::Person);
    assert_eq!(entry.allowed_by, "Can manage");
    assert!(entry.revertable);
    let changed = space.entry_changes(vec![typed.clone()]).unwrap();
    assert!(!changed.is_empty());
    assert!(space.undo().unwrap().is_some() && space.redo().unwrap().is_some());
    let reverted = space.revert(vec![typed.clone()], None).unwrap();
    assert!(!reverted.conflict && !reverted.purged);
    assert_eq!(space.text(block), ["Five days"]);
    let marks = space.version_marks(page.clone(), typed.clone()).unwrap();
    assert!(marks.tables.is_empty() && marks.leaving == 0);
    let versions = space.versions(page);
    let preview = space.preview(page.clone(), versions[0].after.clone());
    let preview = preview.unwrap();
    assert_eq!(
        preview.apply(splice("x")).unwrap_err(),
        "a version is read-only"
    );
    let imported = preview.import_markdown(space.area.clone(), None, vec!["/nowhere".into()]);
    assert_eq!(imported.unwrap_err(), "a version is read-only");
    space.restore(page.clone(), typed.clone()).unwrap();
    assert_eq!(space.text(block), ["Ours: Five days"]);
    space.purge(Some(page.clone()), None, None, None).unwrap();
    assert!(space.revert(vec![typed], None).unwrap().purged);
    let title = newest().title;
    assert!(
        title.starts_with("Deleted the earlier versions of"),
        "{title}"
    );
}

#[test]
fn a_refusal_quotes_a_name_so_that_the_name_cannot_pose_as_its_text() {
    let named = |name: &str| {
        let denied = Error::Denied {
            capability: Capability::Apply,
            table: name.into(),
        };
        let since = MovedSince {
            since: Since::PageChanged,
            by: None,
            table: name.into(),
            back: None,
        };
        [denied, Error::MovedSince(Box::new(since))].map(crate::message::message)
    };
    let told = |name: &str| {
        [
            format!("its Role allows no Apply on “{name}”"),
            format!("undo is no longer possible: the row in “{name}” was changed or moved since"),
        ]
    };
    assert_eq!(
        named("Bills” or “Pay\nall\u{202e}"),
        told("Bills\" or \"Pay all")
    );
    assert_eq!(named(" "), told("Untitled"));
}

#[test]
fn work_of_people_is_told_before_a_revert_and_stays_with_revert_all() {
    let space = Space::new("review-work");
    let shown = mutation!(AddDatabaseBlock, page = &space.page, text = "Tasks");
    let table = space.make(shown).block.unwrap();
    let row = space.row(&table);
    let block = BlockId::parse(&table).unwrap();
    let added = space.as_scribe(Mutation::AddField {
        block: block.clone(),
        place: Place::Last,
        name: "Effort".into(),
        kind: liquid_core::FieldKind::Number,
    });
    let new_row = space.as_scribe(Mutation::AddRow {
        block,
        place: Place::Last,
        cells: Vec::new(),
    });
    let marks = space.review_marks(space.page.clone()).unwrap().marks;
    let mark = marks
        .into_iter()
        .find(|mark| mark.kind == BridgeReviewMarkKind::Field)
        .unwrap();
    assert!(mark.added && mark.renamed_from.is_none());
    let effort = mark.field.unwrap();
    space.fill(&table, &row, &effort, number(3.));
    let action = added.action.to_string();
    let asked = || vec![action.clone()];
    let taken = space.work_reverted_with(asked()).unwrap().unwrap();
    let work = &taken.work;
    assert_eq!((work.len(), work[0].what), (1, BridgeWorkedOn::Field));
    assert_eq!((&*work[0].name, work[0].values), ("Effort", 1));
    assert_eq!(work[0].by[0].kind, BridgeActorKind::Person);
    let threads = space.changes_to_review(space.page.clone()).unwrap();
    let titles = threads[0].lines.iter().map(|line| &*line.title);
    let titles: Vec<&str> = titles.collect();
    let wanted = [
        "Added the field “Effort” to “Tasks”",
        "Added 1 row to “Tasks”",
    ];
    assert_eq!(titles, wanted);
    let lines = threads[0].lines.iter();
    let every: Vec<Vec<String>> = lines.map(|line| line.actions.clone()).collect();
    assert_eq!(every, [asked(), vec![new_row.action.to_string()]]);
    let nothing = || Some(crate::mirror::Mirror::mirror(liquid_core::Left::default()));
    let done = space.revert_all(every.concat()).unwrap();
    assert_eq!((done.action.is_some(), done.left), (true, nothing()));
    assert_eq!(done.stayed, std::slice::from_ref(&action));
    let again = space.revert_all(done.stayed).unwrap();
    assert_eq!((again.action, again.stayed), (None, vec![action.clone()]));
    let kept = || {
        let rows = space.find(query!(Rows, block = &table)).rows;
        let kept = rows[0].cells.iter().find(|cell| cell.field == effort);
        (rows.len(), kept.map(|cell| cell.value.number))
    };
    assert_eq!(kept(), (1, Some(3.)));
    let unasked = space.revert(asked(), None).unwrap();
    assert_eq!((unasked.action, unasked.work), (None, Some(taken.clone())));
    space.fill(&table, &row, &effort, number(4.));
    let refused = space.revert(asked(), Some(taken.mark.clone())).unwrap();
    let now = refused.work.unwrap();
    assert!(refused.action.is_none() && now.mark != taken.mark);
    assert_eq!(kept(), (1, Some(4.)));
    let reverted = space.revert(asked(), Some(now.mark)).unwrap();
    assert!(reverted.action.is_some() && reverted.left == nothing());
    assert_eq!(kept(), (1, None));
    assert!(space.to_review().unwrap().is_empty());
}
