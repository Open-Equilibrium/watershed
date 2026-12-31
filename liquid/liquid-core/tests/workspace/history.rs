use std::slice::from_ref;

use liquid_core::{
    ActionId, Actor, AgentProfileId, AreaId, BlockId, Cell, Changed, Document, EntryQuery, Error,
    FieldId, FieldKind, MemoryStore, Mutation, NumberFormat, NumberStyle, Operation, Origin,
    PageId, PersonId, Place, Purge, Request, RevertKind, ReviewState, RowId, SectionEdit, SourceId,
    SourceKind, Target, Template,
};
use serde_json::json;

use super::entries;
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
        let set = cell_change(&self.table, row, &self.amount, Cell::Number(value));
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
                host: "desk".into(),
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
            host: "desk".into(),
            host_name: String::new(),
            thread: "t1".into(),
        }
    }

    fn act(&mut self, actor: &Actor, mutation: Mutation) -> liquid_core::Applied {
        apply_as(&mut self.workspace, actor, mutation).unwrap()
    }

    fn pending(&mut self) -> Vec<ActionId> {
        let pending = self.workspace.to_review().unwrap();
        pending.into_iter().map(|item| item.action).collect()
    }
}

#[test]
fn revert_undo_redo_and_restore_each_record_a_new_action() {
    let mut budget = Budget::new();
    let (rent, food) = (
        row(&mut budget.workspace, &budget.table),
        row(&mut budget.workspace, &budget.table),
    );
    let first = budget.set(&rent, 950.0);
    budget.set(&food, 84.2);
    let reverted = budget.workspace.revert(&owner(), from_ref(&first)).unwrap();
    assert!(
        reverted
            .changed
            .contains(&Changed::Table(budget.table.clone()))
    );
    assert_eq!(budget.amounts(), [Cell::Empty, Cell::Number(84.2)]);
    assert_eq!(
        budget.workspace.history(None, 1).unwrap()[0].operation,
        Operation::Revert {
            reverted: vec![first.clone()],
            kind: RevertKind::Revert,
            copied: Vec::new(),
            passed: Vec::new(),
            purged: false,
        }
    );
    assert!(
        entries(&mut budget.workspace)
            .iter()
            .any(|entry| entry.actions == [first.clone()] && entry.undone)
    );

    for (at, key) in ["R", "e", "n", "t"].iter().enumerate() {
        budget.typed(at, key);
    }
    let grouped = entries(&mut budget.workspace).remove(0);
    assert_eq!(
        (grouped.actions.len(), grouped.title.as_str()),
        (4, "Edited text on “Budget”")
    );
    budget.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(budget.text(), "");
    budget.workspace.redo(&owner()).unwrap().unwrap();
    assert_eq!(budget.text(), "Rent");
    assert_eq!(
        entries(&mut budget.workspace)[0].title,
        "Redo: Edited text on “Budget”"
    );

    let point = budget.set(&rent, 900.0);
    budget.typed(4, " due");
    budget.set(&rent, 1.0);
    budget
        .workspace
        .restore(&owner(), &budget.page.clone(), &point)
        .unwrap();
    assert_eq!(
        (budget.text(), budget.amounts()),
        ("Rent".into(), vec![Cell::Number(900.0), Cell::Number(84.2)])
    );
    let mut preview = budget.workspace.preview(&budget.page, &point).unwrap();
    assert_eq!(
        paragraphs(&mut preview, &budget.page, &budget.text),
        Some(vec!["Rent".to_string()])
    );

    let changed = budget.typed(4, "!");
    let changes = budget.workspace.changes(from_ref(&changed)).unwrap();
    assert_eq!(
        (
            changes[0].kind.as_str(),
            changes[0].before.as_deref(),
            changes[0].after.as_deref()
        ),
        ("Text", Some("Rent"), Some("Rent!"))
    );
    let renamed = apply(&mut budget.workspace, rename_page(&budget.page, "Costs"))
        .unwrap()
        .action;
    let changes = budget.workspace.changes(from_ref(&renamed)).unwrap();
    assert_eq!(
        (changes[0].kind.as_str(), changes[0].before.as_deref()),
        ("Page", Some("Budget"))
    );
    row(&mut budget.workspace, &budget.table);
    let added = budget.workspace.history(None, 1).unwrap().remove(0).id;
    let changes = budget.workspace.changes(from_ref(&added)).unwrap();
    assert!(
        changes
            .iter()
            .any(|change| change.kind == "Row" && change.before.is_none())
    );
    let versions = budget.workspace.versions(&budget.page).unwrap();
    assert_eq!((versions.len(), &versions[0].actor), (1, &owner()));
    let added = row(&mut budget.workspace, &budget.table);
    let cell = budget.set(&added, 84.2);
    let held = budget.workspace.page_holding(from_ref(&cell)).unwrap();
    assert_eq!(held, Some(budget.page.clone()));
}

#[test]
fn restoring_a_version_hides_a_view_that_showed_a_deleted_table_as_its_preview_does() {
    let (mut workspace, area, page) = private_page("Trip");
    let (expenses, shown) = table(&mut workspace, &page, "Expenses");
    let point = apply(
        &mut workspace,
        Mutation::RenameView {
            page: page.clone(),
            view: shown.clone(),
            title: "Costs".into(),
        },
    )
    .unwrap()
    .action;
    let income = table_in_area(&mut workspace, &area, "");
    apply(
        &mut workspace,
        Mutation::SetViewTable {
            page: page.clone(),
            view: shown.clone(),
            table: income,
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::RenameView {
            page: page.clone(),
            view: shown,
            title: "Income".into(),
        },
    )
    .unwrap();
    let names: Vec<String> = workspace
        .tables()
        .unwrap()
        .into_iter()
        .map(|table| table.name)
        .collect();
    assert_eq!(names, ["Expenses", "Income"]);
    apply(&mut workspace, Mutation::DeleteTable { block: expenses }).unwrap();
    let databases = |workspace: &mut Workspace| {
        workspace
            .views(&page, 0, usize::MAX)
            .unwrap()
            .into_iter()
            .filter(|view| view.kind == liquid_core::BlockKind::Database)
            .count()
    };
    let mut preview = workspace.preview(&page, &point).unwrap();
    assert_eq!(databases(&mut preview), 0);
    workspace.restore(&owner(), &page, &point).unwrap();
    assert_eq!(databases(&mut workspace), 0);
}

#[test]
fn deleting_for_good_drops_what_only_earlier_versions_held() {
    let mut budget = Budget::new();
    let page = budget.page.clone();
    let secret = budget.typed(0, "hunter2");
    apply(
        &mut budget.workspace,
        splice(&page, &budget.text, 1, 7, "Rent"),
    )
    .unwrap();
    let rename = |title: &str| rename_page(&page, title);
    apply(&mut budget.workspace, rename("Severance for Ana")).unwrap();
    apply(&mut budget.workspace, rename("Monthly costs")).unwrap();
    let mut media = |bytes: &[u8]| {
        let mut upload = budget
            .workspace
            .begin_upload(&owner(), bytes.len() as u64)
            .unwrap();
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
    apply(&mut budget.workspace, remove_view(&page, &view)).unwrap();

    let area = budget.workspace.areas().unwrap()[0].id.clone();
    let child = new_page(&area, Some(&page), "Packing list");
    let child = apply(&mut budget.workspace, child).unwrap().action;
    let source = Mutation::AddSource {
        area,
        parent: Some(page.clone()),
        name: "list.txt".into(),
        kind: SourceKind::File,
    };
    let source = apply(&mut budget.workspace, source).unwrap().action;
    let stranger = Actor::Person(PersonId::new("someone"));
    assert_eq!(
        budget
            .workspace
            .purge(&stranger, &Purge::Page(page.clone()))
            .unwrap_err(),
        Error::NotAllowed
    );
    budget
        .workspace
        .purge(&owner(), &Purge::Page(page.clone()))
        .unwrap();
    assert_eq!(budget.text(), "Rent");
    let records = budget.records();
    assert!(!records.contains("hunter2") && !records.contains("Severance"));
    assert_eq!(
        budget
            .workspace
            .revert(&owner(), from_ref(&secret))
            .unwrap_err(),
        Error::Purged
    );
    let listed = entries(&mut budget.workspace);
    assert_eq!(
        listed[0].title,
        "Deleted the earlier versions of “Monthly costs”"
    );
    assert!(
        listed
            .iter()
            .any(|entry| entry.actions.contains(&secret) && entry.purged)
    );
    for kept in [&child, &source] {
        assert!(listed.iter().any(|e| e.actions.contains(kept) && !e.purged));
    }
    assert_eq!(budget.workspace.attachment_size(&gone).unwrap(), None);
    assert!(budget.workspace.attachment_size(&kept).unwrap().is_some());

    let table = budget.table.clone();
    apply(&mut budget.workspace, table_deletion(&table)).unwrap();
    assert_eq!(
        entries(&mut budget.workspace)[0].deleted_table,
        Some(table.clone())
    );
    budget
        .workspace
        .purge(&owner(), &Purge::Table(table.clone()))
        .unwrap();
    assert!(!budget.records().contains("Expenses"));
    assert!(budget.workspace.rows(&table, &all()).is_err());
    assert_eq!(
        entries(&mut budget.workspace)[0].title,
        "Deleted a Table for good"
    );
}

#[test]
fn a_change_deleted_for_good_still_tells_what_kind_it_was() {
    let mut budget = Budget::new();
    let (page, costs) = (budget.page.clone(), budget.table.clone());
    let (others, view) = table(&mut budget.workspace, &page, "Income");
    let row = row(&mut budget.workspace, &costs);
    let (_, text) = section(&mut budget.workspace, &page, None, "");
    let changes = [
        moved_rows(&costs, vec![row], &others),
        view_tables(&page, &view, vec![others.clone(), costs]),
        Mutation::AddColumn {
            page: page.clone(),
            view: view.clone(),
            tables: vec![others.clone()],
            name: "Note".into(),
            kind: FieldKind::Text,
            column: None,
        },
        Mutation::PasteMarkdown {
            ours: false,
            page: page.clone(),
            view: text,
            at: 1,
            delete: 0,
            text: "Rent".into(),
        },
        Mutation::RenameView {
            page: page.clone(),
            view,
            title: "All".into(),
        },
    ];
    let made = changes.map(|change| apply(&mut budget.workspace, change).unwrap().action);
    for target in [Purge::Table(others), Purge::Page(page)] {
        budget.workspace.purge(&owner(), &target).unwrap();
    }
    let listed = entries(&mut budget.workspace);
    let told = made.map(|action| {
        let entry = listed.iter().find(|entry| entry.actions.contains(&action));
        entry.unwrap().title.clone()
    });
    let kinds = [
        "Changed rows",
        "Changed a Table",
        "Changed fields",
        "Edited text",
        "Changed a Block",
    ];
    assert_eq!(
        told,
        kinds.map(|kind| format!("{kind} · content deleted for good"))
    );
}

#[test]
fn an_agents_changes_wait_for_review_until_the_person_keeps_them() {
    let mut budget = Budget::new();
    let travel = row(&mut budget.workspace, &budget.table);
    let scribe = budget.agent();
    let changed = budget.act(
        &scribe,
        cell_change(&budget.table, &travel, &budget.amount, Cell::Number(2800.0)),
    );
    assert!(changed.changed.contains(&Changed::Reviews));
    let add = new_row(&budget.table, Vec::new());
    let added = budget.act(&scribe, add);
    for told in [&changed, &added] {
        assert!(told.changed.contains(&Changed::Reviews));
    }
    let catering = id_of!(Row, added.created.clone().unwrap());
    row(&mut budget.workspace, &budget.table);
    assert_eq!(
        budget.pending(),
        [added.action.clone(), changed.action.clone()]
    );
    let marks = budget.workspace.review_marks(&budget.page).unwrap();
    assert_eq!(
        marks.rows,
        [(budget.table.clone(), catering, added.action.clone())]
    );
    assert_eq!(
        marks.cells,
        [(
            budget.table.clone(),
            travel,
            budget.amount.clone(),
            changed.action.clone()
        )]
    );

    assert_eq!(
        budget
            .workspace
            .keep(&scribe, from_ref(&changed.action))
            .map(drop),
        Err(Error::NotAllowed)
    );
    budget
        .workspace
        .keep(&owner(), from_ref(&changed.action))
        .unwrap();
    assert_eq!(
        budget
            .workspace
            .keep(&owner(), from_ref(&changed.action))
            .map(drop),
        Err(Error::NoChange)
    );
    assert_eq!(budget.pending(), from_ref(&added.action));
    let listed = budget
        .workspace
        .entries(&EntryQuery {
            agents: true,
            ..newest(100)
        })
        .unwrap()
        .entries;
    let review = |action: &ActionId| {
        listed
            .iter()
            .find(|entry| entry.actions.contains(action))
            .unwrap()
            .review
            .clone()
    };
    assert_eq!(review(&changed.action), Some(ReviewState::Kept(owner())));
    assert_eq!(review(&added.action), Some(ReviewState::ToReview));

    budget
        .workspace
        .revert(&owner(), from_ref(&added.action))
        .unwrap();
    assert!(budget.pending().is_empty());
    budget.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(budget.pending(), [added.action]);
}

#[test]
fn a_deleted_page_refuses_writes_until_undo() {
    let (mut workspace, _, trip) = private_page("Trip");
    let (plan, _) = section(&mut workspace, &trip, None, "Plan");
    apply(&mut workspace, Mutation::DeletePage { page: trip.clone() }).unwrap();
    assert_eq!(
        apply(&mut workspace, splice(&trip, &plan, 1, 0, "Our ")).unwrap_err(),
        Error::NotFound
    );
    workspace.undo(&owner()).unwrap().unwrap();
    apply(&mut workspace, splice(&trip, &plan, 1, 0, "Our ")).unwrap();
    assert_eq!(texts(&mut workspace, &trip), [["Our Plan"]]);
}

fn listed_source(workspace: &mut Workspace, area: &AreaId, parent: &PageId) -> SourceId {
    let add = Mutation::AddSource {
        area: area.clone(),
        parent: Some(parent.clone()),
        name: "list.txt".into(),
        kind: SourceKind::File,
    };
    id_of!(Source, created(workspace, add))
}

fn removed_source(workspace: &mut Workspace, area: &AreaId, parent: &PageId) -> SourceId {
    let source = listed_source(workspace, area, parent);
    let remove = Mutation::RemoveSource {
        source: source.clone(),
    };
    apply(workspace, remove).unwrap();
    source
}

struct Subpage {
    workspace: Workspace,
    area: AreaId,
    parent: PageId,
    page: PageId,
    source: SourceId,
}

fn subpage_with_a_source() -> Subpage {
    let (mut workspace, area, parent) = private_page("Trip");
    let create = new_page(&area, Some(&parent), "Packing list");
    let page = id_of!(Page, created(&mut workspace, create));
    section(&mut workspace, &page, None, "Pack shirts");
    let source = listed_source(&mut workspace, &area, &page);
    Subpage {
        workspace,
        area,
        parent,
        page,
        source,
    }
}

fn delete_page(workspace: &mut Workspace, page: &PageId) -> ActionId {
    let delete = Mutation::DeletePage { page: page.clone() };
    apply(workspace, delete).unwrap().action
}

fn placed(workspace: &mut Workspace, area: &AreaId) -> Vec<(SourceId, Option<PageId>, bool)> {
    let sources = workspace.placed_sources(area).unwrap().into_iter();
    sources
        .map(|source| (source.id, source.parent, source.gone))
        .collect()
}

#[test]
fn a_subpage_comes_back_with_its_text_once_its_parent_was_deleted_for_good() {
    let Subpage {
        mut workspace,
        area,
        parent,
        page,
        source,
    } = subpage_with_a_source();
    let deleted = delete_page(&mut workspace, &page);
    delete_page(&mut workspace, &parent);
    workspace.purge(&owner(), &Purge::Page(parent)).unwrap();
    workspace.revert(&owner(), &[deleted]).unwrap();
    let gone = [(source.clone(), Some(page.clone()), true)];
    for _ in 0..2 {
        assert_eq!(texts(&mut workspace, &page), [["Pack shirts"]]);
        assert_eq!(placed(&mut workspace, &area), gone);
        assert!(workspace.sources(&area).unwrap().is_empty());
        let rename = Mutation::RenameSource {
            source: source.clone(),
            name: "found.txt".into(),
        };
        assert_eq!(apply(&mut workspace, rename), Err(Error::NotFound));
        workspace = Workspace::open(workspace.into_store()).unwrap();
    }

    let again = delete_page(&mut workspace, &page);
    workspace.revert(&owner(), &[again]).unwrap();
    assert_eq!(placed(&mut workspace, &area), gone);
    let beside = listed_source(&mut workspace, &area, &page);
    let remove = Mutation::RemoveSource { source };
    apply(&mut workspace, remove).unwrap();
    assert_eq!(
        placed(&mut workspace, &area),
        [(beside, Some(page.clone()), false)]
    );
    delete_page(&mut workspace, &page);
    workspace.purge(&owner(), &Purge::Page(page)).unwrap();
    assert_eq!(placed(&mut workspace, &area), []);
}

#[test]
fn a_source_deleted_for_good_stays_gone_when_its_page_or_an_earlier_version_comes_back() {
    let Subpage {
        mut workspace,
        area,
        page,
        source,
        ..
    } = subpage_with_a_source();
    let then = workspace.history(None, 1).unwrap()[0].id.clone();
    let deleted = delete_page(&mut workspace, &page);
    let kept = workspace.version_documents(&page, &then).unwrap();
    let mut old = Workspace::open(MemoryStore::holding(kept.clone())).unwrap();
    assert_eq!(old.sources(&area).unwrap()[0].name, "list.txt");
    let without = kept
        .into_iter()
        .filter(|(document, _)| !matches!(document, Document::Source(_)));
    let mut broken = Workspace::open(MemoryStore::holding(without.collect())).unwrap();
    assert_eq!(broken.placed_sources(&area), Err(Error::NotFound));

    workspace
        .purge(&owner(), &Purge::Source(source.clone()))
        .unwrap();
    let mut old = workspace.preview(&page, &then).unwrap();
    let gone = [(source, Some(page), true)];
    assert_eq!(placed(&mut old, &area), gone);
    workspace.revert(&owner(), &[deleted]).unwrap();
    assert_eq!(placed(&mut workspace, &area), gone);
}

#[test]
fn deleting_a_page_for_good_keeps_the_sources_of_a_subpage_brought_back_from_it() {
    let Subpage {
        mut workspace,
        parent,
        page,
        source,
        ..
    } = subpage_with_a_source();
    let remove = Mutation::RemoveSource {
        source: source.clone(),
    };
    apply(&mut workspace, remove).unwrap();
    let deleted = delete_page(&mut workspace, &page);
    delete_page(&mut workspace, &parent);
    workspace.revert(&owner(), &[deleted]).unwrap();
    workspace.purge(&owner(), &Purge::Page(parent)).unwrap();
    workspace.purge(&owner(), &Purge::Source(source)).unwrap();
}

#[test]
fn a_page_among_pages_that_contain_each_other_is_deleted_for_good_only_once_moved_out() {
    let move_page = |page: &PageId, parent: Option<&PageId>| Mutation::MovePage {
        page: page.clone(),
        parent: parent.cloned(),
        place: Place::Last,
    };
    let delete_page = |page: &PageId| Mutation::DeletePage { page: page.clone() };
    for deleted_together in [false, true] {
        let (mut workspace, area, trip) = private_page("Trip");
        let other = page(&mut workspace, &area, "Other");
        let child = page(&mut workspace, &area, "Child");
        apply(&mut workspace, move_page(&trip, Some(&other))).unwrap();
        let to_top = apply(&mut workspace, move_page(&trip, None))
            .unwrap()
            .action;
        apply(&mut workspace, move_page(&other, Some(&trip))).unwrap();
        apply(&mut workspace, move_page(&child, Some(&trip))).unwrap();
        let sources = [&other, &child].map(|page| removed_source(&mut workspace, &area, page));

        let deletions = if deleted_together {
            let together = apply(&mut workspace, delete_page(&trip)).unwrap().action;
            workspace.revert(&owner(), &[to_top]).unwrap();
            vec![together]
        } else {
            workspace.revert(&owner(), &[to_top]).unwrap();
            assert_eq!(workspace.pages(&area).unwrap().len(), 3);
            [&trip, &child]
                .map(|page| apply(&mut workspace, delete_page(page)).unwrap().action)
                .to_vec()
        };
        for inside in [&trip, &child] {
            let refused = workspace.purge(&owner(), &Purge::Page(inside.clone()));
            assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
        }

        let mut workspace = Workspace::open(workspace.into_store()).unwrap();
        for deletion in deletions {
            workspace.revert(&owner(), &[deletion]).unwrap();
        }
        assert_eq!(workspace.pages(&area).unwrap().len(), 3);
        apply(&mut workspace, move_page(&trip, None)).unwrap();
        apply(&mut workspace, move_page(&other, None)).unwrap();
        apply(&mut workspace, delete_page(&trip)).unwrap();
        workspace.purge(&owner(), &Purge::Page(trip)).unwrap();
        let left = workspace.pages(&area).unwrap();
        assert_eq!((left.len(), &left[0].id), (1, &other));
        let [kept, gone] = sources.map(|source| workspace.purge(&owner(), &Purge::Source(source)));
        assert!(kept.is_ok());
        assert_eq!(gone.unwrap_err(), Error::NotFound);
    }
}

#[test]
fn reverting_a_style_change_takes_back_only_that_style() {
    use liquid_core::TextMark;
    let (mut workspace, _, page) = private_page("Trip");
    let (block, _) = section(&mut workspace, &page, None, "Pack shirts");
    let edit = |edit| section_edit(&page, &block, edit);
    let runs = |workspace: &mut Workspace| -> Vec<(String, Vec<TextMark>)> {
        workspace.section(&page, &block).unwrap().unwrap()[0]
            .runs
            .iter()
            .map(|run| (run.text.clone(), run.marks.clone()))
            .collect()
    };
    let bold = SectionEdit::Mark {
        start: 1,
        end: 5,
        mark: TextMark::Bold,
    };
    let bold = apply(&mut workspace, edit(bold)).unwrap().action;
    let italic = |start, end| SectionEdit::Mark {
        start,
        end,
        mark: TextMark::Italic,
    };
    apply(&mut workspace, edit(italic(6, 12))).unwrap();
    workspace.revert(&owner(), from_ref(&bold)).unwrap();
    let italic_shirts = vec![
        ("Pack ".to_owned(), Vec::new()),
        ("shirts".to_owned(), vec![TextMark::Italic]),
    ];
    assert_eq!(runs(&mut workspace), italic_shirts);
    let plain = SectionEdit::Unmark {
        start: 6,
        end: 12,
        mark: TextMark::Italic,
    };
    let plain = apply(&mut workspace, edit(plain)).unwrap().action;
    assert_eq!(
        runs(&mut workspace),
        [("Pack shirts".to_owned(), Vec::new())]
    );
    workspace.revert(&owner(), from_ref(&plain)).unwrap();
    assert_eq!(runs(&mut workspace), italic_shirts);
}

#[test]
fn the_versions_of_a_page_begin_with_the_page() {
    let (mut w, area, _) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let add = new_row(&costs, Vec::new());
    let scribe = scribe(&mut w, liquid_core::Template::CanEdit);
    apply_as(&mut w, &scribe, add).unwrap();
    let later = page(&mut w, &area, "Later");
    apply(&mut w, show_table(&later, &costs)).unwrap();
    let versions = w.versions(&later).unwrap();
    assert_eq!(versions.len(), 1);
}

#[test]
fn a_file_replaced_by_one_of_the_same_name_reads_as_a_change() {
    let mut budget = Budget::new();
    let (table, person) = (budget.table.clone(), owner());
    let files = field(&mut budget.workspace, &table, "Receipt", FieldKind::File);
    let trip = row(&mut budget.workspace, &table);
    let mut put = |bytes: &[u8]| {
        let workspace = &mut budget.workspace;
        let mut upload = workspace.begin_upload(&person, bytes.len() as u64).unwrap();
        workspace.upload(&mut upload, bytes).unwrap();
        let report = liquid_core::Media {
            name: "report.pdf".into(),
            media_type: "application/pdf".into(),
            attachment: workspace.finish_upload(upload).unwrap().id,
            size: bytes.len() as u64,
        };
        set_cell(workspace, &table, &trip, &files, Cell::Files(vec![report]));
        last_change(workspace)
    };
    put(b"draft");
    assert_eq!(
        put(b"final"),
        (
            Some("report.pdf".into()),
            Some("report.pdf (new file)".into())
        )
    );
}

#[test]
fn files_added_and_removed_leave_the_others_in_a_cell_as_they_are() {
    let mut budget = Budget::new();
    let (table, person) = (budget.table.clone(), owner());
    let files = field(&mut budget.workspace, &table, "Receipt", FieldKind::File);
    let trip = row(&mut budget.workspace, &table);
    let at = |field: &FieldId| (table.clone(), trip.clone(), field.clone());
    let workspace = &mut budget.workspace;
    let mut stored = |name: &str, bytes: &[u8]| {
        let mut upload = workspace.begin_upload(&person, bytes.len() as u64).unwrap();
        workspace.upload(&mut upload, bytes).unwrap();
        liquid_core::Media {
            name: name.into(),
            media_type: "application/pdf".into(),
            attachment: workspace.finish_upload(upload).unwrap().id,
            size: bytes.len() as u64,
        }
    };
    let [one, copy, other] = [
        stored("one.pdf", b"same"),
        stored("copy.pdf", b"same"),
        stored("other.pdf", b"other"),
    ];
    let mut change = |add: &[&liquid_core::Media], remove: Option<(&liquid_core::Media, usize)>| {
        let add = add.iter().copied().cloned().collect();
        let done = workspace.change_files(owner(), Origin::Ui, at(&files), add, remove);
        let shown = workspace.rows(&table, &all()).unwrap().rows.remove(0);
        let held: Vec<_> = match shown.cells.into_iter().find(|(field, _)| *field == files) {
            Some((_, Cell::Files(files))) => files.into_iter().map(|file| file.name).collect(),
            _ => Vec::new(),
        };
        (held.join(" "), done.err())
    };
    let done = |held: &str| (held.to_string(), None);
    assert_eq!(change(&[&one], None), done("one.pdf"));
    assert_eq!(
        change(&[&copy, &other, &one], None),
        done("one.pdf copy.pdf other.pdf one.pdf")
    );
    assert_eq!(
        change(&[], Some((&one, 1))),
        done("one.pdf copy.pdf other.pdf")
    );
    let gone = ("one.pdf copy.pdf other.pdf".into(), Some(Error::NoChange));
    assert_eq!(change(&[], Some((&one, 1))), gone);
    assert_eq!(change(&[], Some((&copy, 0))), done("one.pdf other.pdf"));
    assert_eq!(change(&[], Some((&one, 0))), done("other.pdf"));
    assert_eq!(change(&[], Some((&other, 0))), done(""));
}

fn last_change(workspace: &mut Workspace) -> (Option<String>, Option<String>) {
    let last = workspace.history(None, 1).unwrap().remove(0).id;
    let change = workspace.changes(from_ref(&last)).unwrap().remove(0);
    (change.before, change.after)
}

#[test]
fn a_changed_field_reads_with_its_format_formula_and_linked_table() {
    let mut budget = Budget::new();
    let table = budget.table.clone();
    let amount = field(&mut budget.workspace, &table, "Price", FieldKind::Number);
    let format =
        |style: NumberStyle, decimals: Option<u8>, thousands: bool| Mutation::SetFieldFormat {
            block: table.clone(),
            field: amount.clone(),
            format: NumberFormat {
                style,
                decimals,
                thousands,
            },
        };
    let euro = NumberStyle::Currency("EUR".into());
    apply(&mut budget.workspace, format(euro.clone(), None, true)).unwrap();
    assert_eq!(
        last_change(&mut budget.workspace),
        (
            Some("Price (Number)".into()),
            Some("Price (Number: EUR)".into())
        )
    );
    apply(&mut budget.workspace, format(euro, Some(1), false)).unwrap();
    assert_eq!(
        last_change(&mut budget.workspace).1.as_deref(),
        Some("Price (Number: EUR, 1 decimal, no thousands separator)")
    );
    apply(
        &mut budget.workspace,
        format(NumberStyle::Percent, Some(2), true),
    )
    .unwrap();
    assert_eq!(
        last_change(&mut budget.workspace).1.as_deref(),
        Some("Price (Number: Percent, 2 decimals)")
    );

    let page = budget.page.clone();
    let (projects, _) = super::table(&mut budget.workspace, &page, "Projects");
    let rate = field(&mut budget.workspace, &projects, "Rate", FieldKind::Number);
    let project = field(&mut budget.workspace, &table, "Project", FieldKind::Link);
    set_field_link(&mut budget.workspace, &table, &project, &projects);
    assert_eq!(
        last_change(&mut budget.workspace),
        (
            Some("Project (Link)".into()),
            Some("Project (Link: Projects)".into())
        )
    );

    let total = field(&mut budget.workspace, &table, "Total", FieldKind::Formula);
    let formula = Mutation::SetFieldFormula {
        block: table.clone(),
        field: total,
        formula: format!("{{{amount}}} * SUM({{{project}}}.{{{rate}}})"),
    };
    apply(&mut budget.workspace, formula).unwrap();
    assert_eq!(
        last_change(&mut budget.workspace),
        (
            Some("Total (Formula)".into()),
            Some("Total (Formula: {Price} * SUM({Project}.{Rate}))".into())
        )
    );
}

#[test]
fn an_agent_does_not_learn_the_title_of_a_linked_row_its_role_hides() {
    let (mut workspace, tickets) = linked_ticket();
    let edit = grant(Target::Table(tickets.clone()), EDIT);
    let narrow = role(&mut workspace, vec![edit], Vec::new());
    let actor = scribe(&mut workspace, Template::CanView);
    allow_role(&mut workspace, narrow);
    let mut read = |command: &str, args| {
        let answer = workspace.cli(actor.clone(), command, args);
        answer.map(|(answer, _)| answer)
    };
    let table = json!({"table": tickets.to_string()});
    let rows = read("table rows", table.clone()).unwrap();
    let row = &rows["rows"][0]["id"];
    let set = json!({"table": tickets.to_string(), "rows": [row], "set": ["Name=Fix it"]});
    read("row set", set).unwrap();
    let own = read("history", json!({"mine": true})).unwrap();
    assert_eq!(own.as_array().unwrap().len(), 1);
    for answer in [rows, own, read("table read", table).unwrap()] {
        assert!(!answer.to_string().contains("Launch"), "{answer}");
    }
    let whole = read("history", json!({})).unwrap_err();
    assert_eq!(whole.code, "denied");
}

fn linked_ticket() -> (Workspace, BlockId) {
    let (mut workspace, area, _) = private_page("Work");
    let [tickets, epics] =
        ["Tickets", "Epics"].map(|name| table_in_area(&mut workspace, &area, name));
    let named = |w: &mut Workspace, table: &BlockId, name: &str| {
        let title = w.database(table).unwrap().unwrap().fields[0].id.clone();
        filled_row(w, table, &title, Cell::Text(name.into()))
    };
    let ticket = named(&mut workspace, &tickets, "Fix login");
    let epic = named(&mut workspace, &epics, "Launch");
    let untitled = row(&mut workspace, &epics);
    let link = field(&mut workspace, &tickets, "Epic", FieldKind::Link);
    set_field_link(&mut workspace, &tickets, &link, &epics);
    let both = Cell::Links(vec![epic, untitled]);
    set_cell(&mut workspace, &tickets, &ticket, &link, both);
    (workspace, tickets)
}

#[test]
fn undo_takes_back_only_what_the_person_did_and_leaves_what_an_automation_did() {
    let mut budget = Budget::new();
    budget.typed(0, "Rent");
    let automated = Request {
        actor: owner(),
        origin: Origin::Automation,
        mutation: splice(&budget.page, &budget.text, 1, 0, "!"),
    };
    budget.workspace.apply(automated).unwrap();
    budget.typed(5, "s");
    budget.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(budget.text(), "!Rent");
}

#[test]
fn a_changed_link_reads_as_the_titles_of_the_rows_it_points_to() {
    let (mut workspace, _) = linked_ticket();
    assert_eq!(
        last_change(&mut workspace),
        (
            Some("Fix login".into()),
            Some("Fix login, Launch, Untitled".into())
        )
    );
}

#[test]
fn a_page_counts_its_renames_as_edits_and_no_other_pages() {
    let mut budget = Budget::new();
    let area = budget.workspace.areas().unwrap()[0].id.clone();
    let other = crate::common::page(&mut budget.workspace, &area, "Trips");
    let page = budget.page.clone();
    let scribe = budget.agent();
    let costs = budget.act(&scribe, rename_page(&page, "Costs")).action;
    apply(&mut budget.workspace, rename_page(&other, "Travel")).unwrap();
    let bills = apply(&mut budget.workspace, rename_page(&page, "Bills")).unwrap();
    let undo = budget.workspace.undo(&owner()).unwrap().unwrap();
    let nested = Mutation::MovePage {
        page: page.clone(),
        parent: Some(other),
        place: Place::Last,
    };
    apply(&mut budget.workspace, nested).unwrap();

    let query = |limit| EntryQuery {
        page: Some(page.clone()),
        ..newest(limit)
    };
    let latest = budget.workspace.entries(&query(3)).unwrap().entries;
    let shown: Vec<_> = latest.into_iter().map(|entry| entry.actions).collect();
    assert_eq!(
        shown,
        [vec![undo.action], vec![bills.action], vec![costs.clone()]]
    );
    let versions = budget.workspace.versions(&page).unwrap();
    assert!(versions.iter().all(|version| version.after != costs));
}

#[test]
fn typing_after_a_mark_leaves_it_revertible_and_reports_the_edits() {
    let (mut w, _, page) = private_page("Notes");
    let (block, _) = section(&mut w, &page, None, "Some words about the plan");
    let mark = SectionEdit::Mark {
        start: 1,
        end: 5,
        mark: liquid_core::TextMark::Bold,
    };
    let marked = apply(&mut w, section_edit(&page, &block, mark)).unwrap();
    let edits: Vec<_> = (0..60)
        .map(|at| {
            let edit = section_edit(&page, &block, letters(8 + at, 0, "x"));
            apply(&mut w, edit).unwrap().action
        })
        .collect();
    assert!(!w.changes(&edits).unwrap().is_empty());
    assert_eq!(w.later_change(&[marked.action]).unwrap(), None);
}
