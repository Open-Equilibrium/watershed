use std::slice::from_ref;

use liquid_core::{
    ActionId, Actor, AgentProfileId, BlockId, Cell, Changed, Created, EntryQuery, Error, FieldId,
    FieldKind, Mutation, Operation, Origin, PageId, PersonId, Place, Purge, Request, ReviewState,
    RevertKind, RowId, Template,
};

use super::{entries, texts};
use crate::common::*;

struct Budget {
    workspace: Workspace,
    page: PageId,
    text: BlockId,
    table: BlockId,
    amount: FieldId,
}

impl Budget {
    fn new() -> Self {
        let (mut workspace, _, page) = private_page("Budget");
        let (text, _) = section(&mut workspace, &page, None, "");
        let (table, _) = table(&mut workspace, &page, "Expenses");
        let amount = field(&mut workspace, &table, "Amount", FieldKind::Number);
        Self {
            workspace,
            page,
            text,
            table,
            amount,
        }
    }

    fn typed(&mut self, at: usize, insert: &str) -> ActionId {
        let typing = splice(&self.page, &self.text, at + 1, 0, insert);
        apply(&mut self.workspace, typing).unwrap().action
    }

    fn text(&mut self) -> String {
        paragraphs(&mut self.workspace, &self.page, &self.text)
            .unwrap()
            .join("\n")
    }

    fn set(&mut self, row: &RowId, value: f64) -> ActionId {
        let set = Mutation::SetCell {
            block: self.table.clone(),
            row: row.clone(),
            field: self.amount.clone(),
            value: Cell::Number(value),
        };
        apply(&mut self.workspace, set).unwrap().action
    }

    fn amounts(&mut self) -> Vec<Cell> {
        let rows = self.workspace.rows(&self.table, &all()).unwrap().rows;
        rows.iter()
            .map(|row| row.cell(&self.amount).cloned().unwrap_or(Cell::Empty))
            .collect()
    }

    fn records(&mut self) -> String {
        serde_json::to_string(&self.workspace.history(None, 100).unwrap()).unwrap()
    }

    fn agent(&mut self) -> Actor {
        apply(
            &mut self.workspace,
            Mutation::AllowAgentGrant {
                thread: "t1".into(),
                profile: AgentProfileId::new("scribe"),
                role: Template::CanManage.id(),
                area: None,
                expires: None,
            },
        )
        .unwrap();
        Actor::Agent {
            profile: AgentProfileId::new("scribe"),
            for_person: PersonId::new("benni"),
            thread: "t1".into(),
        }
    }

    fn act(&mut self, actor: &Actor, mutation: Mutation) -> liquid_core::Applied {
        let request = Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation,
        };
        self.workspace.apply(request).unwrap()
    }

    fn pending(&mut self) -> Vec<ActionId> {
        let pending = self.workspace.to_review().unwrap();
        pending.into_iter().map(|item| item.action).collect()
    }
}

#[test]
fn revert_undo_redo_and_restore_each_record_a_new_action() {
    let mut budget = Budget::new();
    let (rent, food) = (row(&mut budget.workspace, &budget.table), row(&mut budget.workspace, &budget.table));
    let first = budget.set(&rent, 950.0);
    budget.set(&food, 84.2);
    let reverted = budget.workspace.revert(&owner(), from_ref(&first)).unwrap();
    assert!(reverted.changed.contains(&Changed::Table(budget.table.clone())));
    assert_eq!(budget.amounts(), [Cell::Empty, Cell::Number(84.2)]);
    assert_eq!(
        budget.workspace.history(None, 1).unwrap()[0].operation,
        Operation::Revert {
            reverted: vec![first.clone()],
            kind: RevertKind::Revert,
        }
    );
    assert!(entries(&mut budget.workspace).iter().any(|entry| entry.actions == [first.clone()] && entry.undone));

    for (at, key) in ["R", "e", "n", "t"].iter().enumerate() {
        budget.typed(at, key);
    }
    let grouped = entries(&mut budget.workspace).remove(0);
    assert_eq!((grouped.actions.len(), grouped.title.as_str()), (4, "Edited text on “Budget”"));
    budget.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(budget.text(), "");
    budget.workspace.redo(&owner()).unwrap().unwrap();
    assert_eq!(budget.text(), "Rent");
    assert_eq!(entries(&mut budget.workspace)[0].title, "Redo: Edited text on “Budget”");

    let point = budget.set(&rent, 900.0);
    budget.typed(4, " due");
    budget.set(&rent, 1.0);
    budget.workspace.restore(&owner(), &budget.page.clone(), &point).unwrap();
    assert_eq!((budget.text(), budget.amounts()), ("Rent".into(), vec![Cell::Number(900.0), Cell::Number(84.2)]));
    let mut preview = budget.workspace.preview(&budget.page, &point).unwrap();
    assert_eq!(paragraphs(&mut preview, &budget.page, &budget.text), Some(vec!["Rent".to_string()]));

    let changed = budget.typed(4, "!");
    let changes = budget.workspace.changes(from_ref(&changed)).unwrap();
    assert_eq!(
        (changes[0].kind.as_str(), changes[0].before.as_deref(), changes[0].after.as_deref()),
        ("Text", Some("Rent"), Some("Rent!"))
    );
}

#[test]
fn deleting_for_good_drops_what_only_earlier_versions_held() {
    let mut budget = Budget::new();
    let page = budget.page.clone();
    let secret = budget.typed(0, "hunter2");
    apply(&mut budget.workspace, splice(&page, &budget.text, 1, 7, "Rent")).unwrap();
    let rename = |title: &str| Mutation::RenamePage { page: page.clone(), title: title.into() };
    apply(&mut budget.workspace, rename("Severance for Ana")).unwrap();
    apply(&mut budget.workspace, rename("Monthly costs")).unwrap();
    let mut media = |bytes: &[u8]| {
        let mut upload = budget.workspace.begin_upload(&owner(), bytes.len() as u64).unwrap();
        budget.workspace.upload(&mut upload, bytes).unwrap();
        let attachment = budget.workspace.finish_upload(upload).unwrap().id;
        let (_, view) = block(
            &mut budget.workspace,
            Mutation::AddMediaBlock {
                id: None,
                page: page.clone(),
                after: None,
                name: "Receipt.pdf".into(),
                media_type: "application/pdf".into(),
                attachment: attachment.clone(),
            },
        );
        (attachment, view)
    };
    let (gone, view) = media(b"the old receipt");
    let (kept, _) = media(b"the new receipt");
    apply(&mut budget.workspace, Mutation::RemoveView { page: page.clone(), view }).unwrap();

    let stranger = Actor::Person(PersonId::new("someone"));
    assert_eq!(budget.workspace.purge(&stranger, &Purge::Page(page.clone())).unwrap_err(), Error::NotAllowed);
    budget.workspace.purge(&owner(), &Purge::Page(page.clone())).unwrap();
    assert_eq!(budget.text(), "Rent");
    let records = budget.records();
    assert!(!records.contains("hunter2") && !records.contains("Severance"));
    assert_eq!(budget.workspace.revert(&owner(), from_ref(&secret)).unwrap_err(), Error::Purged);
    let listed = entries(&mut budget.workspace);
    assert_eq!(listed[0].title, "Deleted the earlier versions of “Monthly costs”");
    assert!(listed.iter().any(|entry| entry.actions.contains(&secret) && entry.purged));
    assert_eq!(budget.workspace.attachment_size(&gone).unwrap(), None);
    assert!(budget.workspace.attachment_size(&kept).unwrap().is_some());

    let table = budget.table.clone();
    apply(&mut budget.workspace, Mutation::DeleteTable { block: table.clone() }).unwrap();
    assert_eq!(entries(&mut budget.workspace)[0].deleted_table, Some(table.clone()));
    budget.workspace.purge(&owner(), &Purge::Table(table.clone())).unwrap();
    assert!(!budget.records().contains("Expenses"));
    assert!(budget.workspace.rows(&table, &all()).is_err());
    assert_eq!(entries(&mut budget.workspace)[0].title, "Deleted a Table for good");
}

#[test]
fn an_agents_changes_wait_for_review_until_the_person_keeps_them() {
    let mut budget = Budget::new();
    let travel = row(&mut budget.workspace, &budget.table);
    let scribe = budget.agent();
    let changed = budget.act(
        &scribe,
        Mutation::SetCell {
            block: budget.table.clone(),
            row: travel.clone(),
            field: budget.amount.clone(),
            value: Cell::Number(2800.0),
        },
    );
    let add = Mutation::AddRow { block: budget.table.clone(), place: Place::Last, cells: Vec::new() };
    let added = budget.act(&scribe, add.clone());
    let Some(Created::Row(catering)) = added.created.clone() else { panic!("a row") };
    row(&mut budget.workspace, &budget.table);
    assert_eq!(budget.pending(), [added.action.clone(), changed.action.clone()]);
    let marks = budget.workspace.review_marks(&budget.page).unwrap();
    assert_eq!(marks.rows, [(budget.table.clone(), catering, added.action.clone())]);
    assert_eq!(marks.cells, [(budget.table.clone(), travel, budget.amount.clone(), changed.action.clone())]);

    assert_eq!(budget.workspace.keep(&scribe, from_ref(&changed.action)).map(drop), Err(Error::NotAllowed));
    budget.workspace.keep(&owner(), from_ref(&changed.action)).unwrap();
    assert_eq!(budget.workspace.keep(&owner(), from_ref(&changed.action)).map(drop), Err(Error::NoChange));
    assert_eq!(budget.pending(), [added.action.clone()]);
    let listed = budget.workspace.entries(&EntryQuery { agents: true, ..query() }).unwrap().entries;
    let review = |action: &ActionId| listed.iter().find(|entry| entry.actions.contains(action)).unwrap().review.clone();
    assert_eq!(review(&changed.action), Some(ReviewState::Kept(owner())));
    assert_eq!(review(&added.action), Some(ReviewState::ToReview));

    budget.workspace.revert(&owner(), from_ref(&added.action)).unwrap();
    assert!(budget.pending().is_empty());
    budget.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(budget.pending(), [added.action]);
}

fn query() -> EntryQuery {
    EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 100,
    }
}

#[test]
fn a_deleted_page_refuses_writes_until_undo_and_a_revert_never_loses_a_page() {
    let (mut workspace, area, trip) = private_page("Trip");
    let (plan, _) = section(&mut workspace, &trip, None, "Plan");
    apply(&mut workspace, Mutation::DeletePage { page: trip.clone() }).unwrap();
    assert_eq!(apply(&mut workspace, splice(&trip, &plan, 1, 0, "Our ")).unwrap_err(), Error::NotFound);
    workspace.undo(&owner()).unwrap().unwrap();
    apply(&mut workspace, splice(&trip, &plan, 1, 0, "Our ")).unwrap();
    assert_eq!(texts(&mut workspace, &trip), [["Our Plan"]]);

    let other = page(&mut workspace, &area, "Other");
    let move_page = |page: &PageId, parent: Option<&PageId>| Mutation::MovePage {
        page: page.clone(),
        parent: parent.cloned(),
        place: Place::Last,
    };
    apply(&mut workspace, move_page(&trip, Some(&other))).unwrap();
    let to_top = apply(&mut workspace, move_page(&trip, None)).unwrap().action;
    apply(&mut workspace, move_page(&other, Some(&trip))).unwrap();
    workspace.revert(&owner(), &[to_top]).unwrap();
    assert_eq!(workspace.pages(&area).unwrap().len(), 2);
}
