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
        ("Paragraph", Some("Rent"), Some("Rent!"))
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
    let page = budget.page.clone();
    assert!(!versions(&mut budget.workspace, &page).is_empty());
    let added = row(&mut budget.workspace, &budget.table);
    let cell = budget.set(&added, 84.2);
    let held = budget.workspace.page_holding(from_ref(&cell)).unwrap();
    assert_eq!(held, Some(page));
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
    let (kept, _) = workspace.version_documents(&page, &then, &[]).unwrap();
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

fn last_change(workspace: &mut Workspace) -> (Option<String>, Option<String>) {
    let last = workspace.history(None, 1).unwrap().remove(0).id;
    let change = workspace.changes(from_ref(&last)).unwrap().remove(0);
    (change.before, change.after)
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

#[test]
fn trash_tracks_the_current_deletion_and_restores_only_that_branch() {
    let Subpage {
        mut workspace,
        parent,
        page,
        area,
        ..
    } = subpage_with_a_source();
    let first = delete_page(&mut workspace, &parent);
    let list = workspace.trash().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].action, first);
    assert_eq!(list[0].below.len(), 2);
    let mut preview = workspace.preview(&page, &first).unwrap();
    assert_eq!(texts(&mut preview, &page), [["Pack shirts"]]);
    workspace.restore_trash(&owner(), &first).unwrap();
    assert!(workspace.trash().unwrap().is_empty());
    workspace.undo(&owner()).unwrap().unwrap();
    let list = workspace.trash().unwrap();
    assert_eq!(list.len(), 1);
    workspace.restore_trash(&owner(), &list[0].action).unwrap();
    let child = delete_page(&mut workspace, &page);
    let again = delete_page(&mut workspace, &parent);
    let list = workspace.trash().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].action, again);
    assert!(list[0].below.is_empty());
    assert!(list[1].fallback);
    assert!(workspace.purge_trash(&owner(), &first).is_err());
    workspace.purge_trash(&owner(), &again).unwrap();
    workspace.restore_trash(&owner(), &child).unwrap();
    assert_eq!(
        workspace.page_entry(&area, &page).unwrap().unwrap().parent,
        None
    );
    assert_eq!(workspace.sources(&area).unwrap().len(), 1);
}

#[test]
fn trash_displays_a_table_and_refuses_a_stranger_and_stale_deletions() {
    let (mut w, _, page) = private_page("Trip");
    let (table, _) = table(&mut w, &page, "Expenses");
    let hotel = row(&mut w, &table);
    let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    set_cell(&mut w, &table, &hotel, &name, Cell::Text("Hotel".into()));
    let action = delete_table(&mut w, &table);
    let stranger = Actor::Person(PersonId::new("other"));
    assert_eq!(w.purge_trash(&stranger, &action), Err(Error::NotAllowed));
    assert_eq!(w.restore_trash(&stranger, &action), Err(Error::NotAllowed));
    assert_eq!(w.trash_table(&table, 0).unwrap()[1][0], "Hotel");
    w.restore_trash(&owner(), &action).unwrap();
    assert!(w.purge_trash(&owner(), &action).is_err());
    assert!(w.database(&table).unwrap().is_some());
}

#[test]
fn trash_restores_at_the_top_when_the_parent_is_missing_even_if_it_returns() {
    let (mut w, area, home) = private_page("Home");
    page(&mut w, &area, "Other");
    let child = id_of!(
        Page,
        created(&mut w, new_page(&area, Some(&home), "Travel"))
    );
    let old = delete_page(&mut w, &child);
    let parent = delete_page(&mut w, &home);
    w.restore_trash(&owner(), &old).unwrap();
    assert_eq!(w.pages(&area).unwrap()[0].id, child);
    w.restore_trash(&owner(), &parent).unwrap();
    assert_eq!(w.page_entry(&area, &child).unwrap().unwrap().parent, None);
}

#[test]
fn deleting_earlier_versions_keeps_separate_deletions() {
    for joined in [false, true] {
        let (mut w, area, review) = private_page("Review");
        let trip = if joined {
            page(&mut w, &area, "Trip")
        } else {
            review.clone()
        };
        let (costs, _) = table(&mut w, &trip, "Costs");
        let deleted = if joined {
            let (plans, view) = table(&mut w, &review, "Plans");
            let join = view_tables(&review, &view, vec![plans, costs.clone()]);
            apply(&mut w, join).unwrap();
            delete_page(&mut w, &trip)
        } else {
            delete_table(&mut w, &costs)
        };
        let remaining = w.views(&review, 0, 10).unwrap();
        w.purge(&owner(), &Purge::Page(review.clone())).unwrap();
        assert_eq!(w.trash().unwrap()[0].action, deleted);
        assert!(
            entries(&mut w)
                .iter()
                .any(|e| e.actions.contains(&deleted) && e.revertable && !e.purged)
        );
        let [mut trash, mut history] = devices(w);
        trash.restore_trash(&owner(), &deleted).unwrap();
        history.revert(&owner(), from_ref(&deleted)).unwrap();
        for w in [&mut trash, &mut history] {
            assert!(w.page_entry(&area, &trip).unwrap().is_some());
            assert!(w.tables().unwrap().iter().any(|known| known.id == costs));
            assert_eq!(w.views(&review, 0, 10).unwrap(), remaining);
        }
    }
}

#[test]
fn trash_keeps_every_shared_table_deletion_restorable() {
    for mut seed in super::undo::seeds(0..0).chain([17, 83, 239, 511]) {
        let (mut w, area, home) = private_page("Home");
        let mut pages = Vec::new();
        for title in ["Trip", "Plan", "Notes"] {
            let p = page(&mut w, &area, title);
            let (t, _) = table(&mut w, &p, title);
            block(&mut w, show_table(&home, &t));
            pages.push((p, t));
        }
        let (own, _) = table(&mut w, &home, "Shared");
        pages.push((home, own));
        for step in 0..18 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let pick = (seed >> 32) as usize;
            let (p, t) = &pages[pick % pages.len()];
            let entries = w.trash().unwrap();
            let selected = entries.get(pick % entries.len().max(1));
            match ((seed >> 16) % 7, selected) {
                (0, Some(e)) => {
                    w.restore_trash(&owner(), &e.action).unwrap();
                }
                (1, Some(e)) => {
                    w.purge_trash(&owner(), &e.action).unwrap();
                    assert_eq!(w.trash().unwrap().len(), entries.len() - 1);
                }
                (2, _) if step > 2 => {
                    w.undo(&owner()).unwrap();
                }
                (3, _) if w.database(t).unwrap().is_some() => {
                    delete_table(&mut w, t);
                }
                (choice, _) if w.page_entry(&area, p).unwrap().is_some() => {
                    if choice == 6 {
                        w.purge(&owner(), &Purge::Page(p.clone())).unwrap();
                        let after = w.trash().unwrap();
                        assert!(
                            after
                                .iter()
                                .map(|e| &e.action)
                                .eq(entries.iter().map(|e| &e.action))
                        );
                    } else {
                        delete_page(&mut w, p);
                    }
                }
                _ => continue,
            }
            for e in w.trash().unwrap() {
                let [next, mut probe] = devices(w);
                w = next;
                probe.restore_trash(&owner(), &e.action).unwrap();
                for item in std::iter::once(e.item).chain(e.below) {
                    match item.target {
                        Purge::Page(id) => assert!(probe.page_entry(&area, &id).unwrap().is_some()),
                        Purge::Table(id) => assert!(probe.database(&id).unwrap().is_some()),
                        _ => panic!("unexpected deletion"),
                    }
                }
            }
        }
    }
}

#[test]
fn trash_keeps_a_page_when_the_other_end_of_a_join_is_purged() {
    let (mut w, area, home) = private_page("Home");
    let other = page(&mut w, &area, "Other");
    section(&mut w, &other, None, "notes");
    let (t, _) = table(&mut w, &other, "Costs");
    let (own, view) = table(&mut w, &home, "Own");
    apply(&mut w, view_tables(&home, &view, vec![own, t.clone()])).unwrap();
    let first = delete_page(&mut w, &other);
    let second = delete_page(&mut w, &home);
    w.purge_trash(&owner(), &second).unwrap();
    w.restore_trash(&owner(), &first).unwrap();
    assert_eq!(texts(&mut w, &other), [["Database"], ["notes"]]);
    assert!(w.database(&t).unwrap().is_some());
}

#[test]
fn trash_isolates_a_damaged_source_and_can_clear_it() {
    let (mut w, area, home) = private_page("Home");
    let source = id_of!(
        Source,
        created(
            &mut w,
            Mutation::AddSource {
                area,
                parent: None,
                name: "notes".into(),
                kind: SourceKind::File,
            }
        )
    );
    let removal = apply(
        &mut w,
        Mutation::RemoveSource {
            source: source.clone(),
        },
    )
    .unwrap();
    let deleted = delete_page(&mut w, &home);
    let (mut w, _) = unread_document(w, &Document::Source(source));
    assert_eq!(w.trash().unwrap().len(), 2);
    w.restore_trash(&owner(), &deleted).unwrap();
    w.purge_trash(&owner(), &removal.action).unwrap();
    assert!(w.trash().unwrap().is_empty());
}

#[test]
fn trash_previews_the_current_deletion_even_in_a_group_revert() {
    let (mut w, _, home) = private_page("Home");
    let (b, _) = section(&mut w, &home, None, "old");
    let first = delete_page(&mut w, &home);
    let restored = w.restore_trash(&owner(), &first).unwrap();
    apply(&mut w, splice(&home, &b, 1, 0, "new ")).unwrap();
    let rename = apply(&mut w, rename_page(&home, "Changed")).unwrap();
    w.revert(&owner(), &[rename.action, restored.action])
        .unwrap();
    let current = w.trash().unwrap().remove(0);
    let mut preview = w.preview(&home, &current.action).unwrap();
    w.restore_trash(&owner(), &current.action).unwrap();
    assert_eq!(texts(&mut preview, &home), texts(&mut w, &home));
    assert_eq!(w.pages(&current.area.id).unwrap()[0].title, "Home");
}

#[test]
fn trash_keeps_a_deleted_table_across_purging_its_page_or_earlier_versions() {
    for remove in [false, true] {
        let (mut w, _, home) = private_page("Home");
        let (table, _) = table(&mut w, &home, "Costs");
        let deleted = delete_table(&mut w, &table);
        w.restore_trash(&owner(), &deleted).unwrap();
        let latest = w.undo(&owner()).unwrap().unwrap().action;
        if remove {
            let page = delete_page(&mut w, &home);
            w.purge_trash(&owner(), &page).unwrap();
        } else {
            w.purge(&owner(), &Purge::Page(home)).unwrap();
        }
        let [mut restore, mut empty] = devices(w);
        restore.restore_trash(&owner(), &latest).unwrap();
        assert!(restore.database(&table).unwrap().is_some());
        empty.purge_trash(&owner(), &latest).unwrap();
        assert!(empty.trash().unwrap().is_empty());
    }
}

#[test]
fn trash_purges_hidden_descendants_but_leaves_separate_deletions() {
    use liquid_core::Store;
    let (mut w, area, home) = private_page("Home");
    let (days, _) = table(&mut w, &home, "Days");
    let r = row(&mut w, &days);
    let p = w.row_page(&days, &r).unwrap();
    let (costs, _) = table(&mut w, &p, "Costs");
    let (other, _) = table(&mut w, &p, "Other");
    let separate = delete_table(&mut w, &other);
    remove_row(&mut w, &days, &r);
    let source = listed_source(&mut w, &area, &home);
    w.undo(&owner()).unwrap();
    let deleted = delete_page(&mut w, &home);
    w.purge_trash(&owner(), &deleted).unwrap();
    w.restore_trash(&owner(), &separate).unwrap();
    assert!(w.database(&other).unwrap().is_some());
    let mut store = w.into_store();
    for doc in [
        Document::Source(source),
        Document::Table(costs),
        Document::Page(p),
    ] {
        assert!(store.chunks(&doc).unwrap().is_empty());
    }
}

#[test]
fn trash_can_clear_a_damaged_branch_beside_an_unreadable_area() {
    use liquid_core::Store;
    let (mut w, area_id, home) = private_page("Home");
    let other = area(&mut w, "Other");
    page(&mut w, &other, "Leave alone");
    let trip = page(&mut w, &area_id, "Trip");
    let (t, _) = table(&mut w, &trip, "Costs");
    let row_id = row(&mut w, &t);
    let row_page = w.row_page(&t, &row_id).unwrap();
    section(&mut w, &row_page, None, "notes");
    let deleted = delete_page(&mut w, &trip);
    let clean = delete_page(&mut w, &home);
    let (w, _) = unread(w, &other);
    let doc = Document::Table(t);
    let (mut w, _) = unread_document(w, &doc);
    let list = w.trash().unwrap();
    assert_eq!(list.len(), 2);
    assert!(
        list.iter()
            .any(|e| e.below.iter().any(|item| item.unreadable))
    );
    w.restore_trash(&owner(), &clean).unwrap();
    w.purge_trash(&owner(), &deleted).unwrap();
    let mut store = w.into_store();
    assert!(store.chunks(&doc).unwrap().is_empty());
    assert!(store.chunks(&Document::Page(row_page)).unwrap().is_empty());
}

#[test]
fn trash_keeps_a_new_join_when_a_former_member_returns() {
    let (mut w, _, home) = private_page("Home");
    let (a, v) = table(&mut w, &home, "A");
    let (b, _) = table(&mut w, &home, "B");
    let (c, _) = table(&mut w, &home, "C");
    apply(&mut w, view_tables(&home, &v, vec![a.clone(), b.clone()])).unwrap();
    let deleted = delete_table(&mut w, &b);
    apply(&mut w, view_tables(&home, &v, vec![a.clone(), c.clone()])).unwrap();
    w.restore_trash(&owner(), &deleted).unwrap();
    assert!(w.database(&b).unwrap().is_some());
    let view = w.view(&home, &v).unwrap().unwrap();
    assert_eq!(view.tables(), [a, c]);
}

#[test]
fn trash_isolates_a_deletion_received_without_its_action() {
    let (mut w, area, home) = private_page("Home");
    let trip = page(&mut w, &area, "Trip");
    section(&mut w, &trip, None, "notes");
    let [mut here, mut there] = devices(w);
    let remote = delete_page(&mut there, &trip);
    receive(&mut here, &mut there, &Document::Area(area));
    let local = delete_page(&mut here, &home);
    let list = here.trash().unwrap();
    assert_eq!(list.len(), 2);
    assert!(list.iter().any(|e| e.action == remote && e.item.unreadable));
    here.restore_trash(&owner(), &local).unwrap();
    here.purge_trash(&owner(), &remote).unwrap();
    assert!(here.trash().unwrap().is_empty());
}

#[test]
fn trash_keeps_files_until_the_unreadable_page_is_gone() {
    let (mut w, area, home) = private_page("Home");
    section(&mut w, &home, None, "notes");
    let trip = page(&mut w, &area, "Trip");
    let media = file(&mut w, "trip.txt");
    block(
        &mut w,
        Mutation::AddMediaBlock {
            id: None,
            page: trip.clone(),
            after: None,
            name: media.name,
            media_type: media.media_type,
            attachment: media.attachment.clone(),
        },
    );
    let files = delete_page(&mut w, &trip);
    let (mut w, _) = unread_document(w, &Document::Page(home.clone()));
    assert!(matches!(
        w.purge_trash(&owner(), &files),
        Err(Error::Refused(_))
    ));
    assert!(w.attachment_part(&media.attachment, 0).unwrap().is_some());
    let deleted = delete_page(&mut w, &home);
    assert!(
        w.search("notes", liquid_core::Found::Text, 1)
            .unwrap()
            .is_empty()
    );
    w.purge_trash(&owner(), &deleted).unwrap();
    let [mut w, mut missing] = devices(w);
    let table = table_in_area(&mut missing, &area, "Other");
    use liquid_core::{Store, Write};
    let mut store = missing.into_store();
    store
        .migrate(&[Write::Remove {
            document: Document::Table(table),
        }])
        .unwrap();
    let mut missing = Workspace::open(store).unwrap();
    assert!(matches!(
        missing.purge_trash(&owner(), &files),
        Err(Error::Refused(_))
    ));
    assert!(
        missing
            .attachment_part(&media.attachment, 0)
            .unwrap()
            .is_some()
    );
    w.purge_trash(&owner(), &files).unwrap();
    assert!(w.attachment_part(&media.attachment, 0).unwrap().is_none());
}

#[test]
fn trash_clears_unrelated_damaged_tables_independently() {
    let (mut w, _, home) = private_page("Home");
    let mut deleted = Vec::new();
    for name in ["A", "B"] {
        let (t, _) = table(&mut w, &home, name);
        let r = row(&mut w, &t);
        let p = w.row_page(&t, &r).unwrap();
        section(&mut w, &p, None, "notes");
        deleted.push((delete_table(&mut w, &t), Document::Table(t)));
    }
    for (_, doc) in &deleted {
        w = unread_document(w, doc).0;
    }
    for (action, _) in deleted {
        w.purge_trash(&owner(), &action).unwrap();
    }
    assert!(w.trash().unwrap().is_empty());
}

#[test]
fn trash_keeps_a_moved_page_when_neither_table_can_be_read() {
    use liquid_core::Store;
    let (mut w, _, home) = private_page("Home");
    let (a, _) = table(&mut w, &home, "A");
    let (b, _) = table(&mut w, &home, "B");
    let r = row(&mut w, &a);
    let p = w.row_page(&a, &r).unwrap();
    section(&mut w, &p, None, "important");
    super::moved_rows::move_rows(&mut w, &a, &[r], &b, vec![]);
    w.purge(&owner(), &Purge::Table(a.clone())).unwrap();
    let first = delete_table(&mut w, &a);
    let second = delete_table(&mut w, &b);
    let (w, _) = unread_document(w, &Document::Table(a));
    let db = Document::Table(b);
    let (mut w, good) = unread_document(w, &db);
    w.purge_trash(&owner(), &first).unwrap();
    let mut store = w.into_store();
    let bad = store.chunks(&db).unwrap();
    store.replace(&db, &bad, good).unwrap().unwrap();
    let mut w = Workspace::open(store).unwrap();
    w.restore_trash(&owner(), &second).unwrap();
    assert_eq!(texts(&mut w, &p), [["important"]]);
}

#[test]
fn trash_preview_reports_an_unreadable_page() {
    let (mut w, _, home) = private_page("Home");
    section(&mut w, &home, None, "notes");
    let other = area(&mut w, "Other");
    let t = table_in_area(&mut w, &other, "Trips");
    let (mut preview, _) = unread_document(w, &Document::Page(home));
    let (_, losses) = preview.deletion(&table_deletion(&t)).unwrap();
    assert!(
        losses[0]
            .dependents
            .contains(&liquid_core::Dependent::Unreadable)
    );
}

#[test]
fn trash_keeps_a_row_claimed_by_a_move_received_only_at_the_destination() {
    let (mut w, ar, _) = private_page("Home");
    let a = table_in_area(&mut w, &ar, "A");
    let b = table_in_area(&mut w, &ar, "B");
    let r = row(&mut w, &a);
    let p = w.row_page(&a, &r).unwrap();
    section(&mut w, &p, None, "important");
    let [mut w, mut peer] = devices(w);
    let moved = super::moved_rows::move_rows(&mut peer, &a, &[r], &b, vec![]);
    receive(&mut w, &mut peer, &Document::Table(b.clone()));
    let del = delete_table(&mut w, &a);
    w.purge_trash(&owner(), &del).unwrap();
    let mut w = Workspace::open(w.into_store()).unwrap();
    let page = w.row_page(&b, &moved[0]).unwrap();
    assert_eq!(texts(&mut w, &page), [["important"]]);
}

#[test]
fn trash_removes_a_moved_page_and_comments_only_with_the_last_owner() {
    use super::moved_rows::{comment, move_rows};
    use Step::{Back, Drop, To};
    use liquid_core::Store;
    enum Step {
        To(usize),
        Back(usize),
        Drop(usize),
    }
    for steps in [
        &[To(1), To(2), Drop(2), Drop(1), Drop(0)][..],
        &[To(1), To(2), Drop(0), To(3), Drop(2), Drop(3), Drop(1)],
        &[To(1), To(2), Back(1), Drop(1), Drop(2), Drop(0)],
        &[
            To(1),
            To(2),
            To(3),
            To(0),
            Drop(1),
            Drop(0),
            Drop(3),
            Drop(2),
        ],
    ] {
        let (mut w, area, _) = private_page("Home");
        let tables = ["A", "B", "C", "D"].map(|name| table_in_area(&mut w, &area, name));
        let mut at = 0;
        let mut rows = vec![row(&mut w, &tables[at])];
        let page = w.row_page(&tables[at], &rows[0]).unwrap();
        section(&mut w, &page, None, "notes");
        comment(&mut w, &page, "reply").unwrap();
        let docs = [
            Document::Page(page.clone()),
            Document::Comments(page.clone()),
        ];
        let mut gone = false;
        for step in steps {
            match *step {
                To(to) => {
                    rows = move_rows(&mut w, &tables[at], &rows, &tables[to], vec![]);
                    at = to;
                    assert_eq!(w.row_page(&tables[at], &rows[0]).unwrap(), page);
                }
                Back(to) => {
                    let moved = latest(&mut w);
                    w.revert(&owner(), &[moved]).unwrap();
                    at = to;
                }
                Drop(i) => {
                    let deleted = delete_table(&mut w, &tables[i]);
                    w.purge_trash(&owner(), &deleted).unwrap();
                    gone |= i == at;
                }
            }
            let mut store = w.into_store();
            for doc in &docs {
                assert_eq!(store.chunks(doc).unwrap().is_empty(), gone, "{doc:?}");
            }
            w = Workspace::open(store).unwrap();
        }
        assert!(w.trash().unwrap().is_empty());
    }
}

#[test]
fn trash_keeps_a_page_when_only_the_departure_of_a_return_move_arrived() {
    use super::moved_rows::move_rows;
    use liquid_core::Store;
    let (mut w, area, _) = private_page("Home");
    let [a, b] = ["A", "B"].map(|name| table_in_area(&mut w, &area, name));
    let r = row(&mut w, &a);
    let p = w.row_page(&a, &r).unwrap();
    section(&mut w, &p, None, "notes");
    let [mut w, mut peer] = devices(w);
    let moved = move_rows(&mut peer, &a, &[r], &b, vec![]);
    move_rows(&mut peer, &b, &moved, &a, vec![]);
    receive(&mut w, &mut peer, &Document::Table(b));
    let deleted = delete_table(&mut w, &a);
    w.purge_trash(&owner(), &deleted).unwrap();
    let stored = w.into_store().chunks(&Document::Page(p)).unwrap();
    assert!(!stored.is_empty());
}

#[test]
fn trash_keeps_an_earlier_page_until_its_last_table_is_gone() {
    use super::moved_rows::{move_apart, move_rows};
    use liquid_core::Store;
    for (partial, purged) in [(false, false), (false, true), (true, true)] {
        let (mut w, home, _) = private_page("Home");
        let other = area(&mut w, "Other");
        let [a, b] = ["A", "B"].map(|name| table_in_area(&mut w, &home, name));
        let c = table_in_area(&mut w, &other, "C");
        let r = row(&mut w, &a);
        let p = w.row_page(&a, &r).unwrap();
        section(&mut w, &p, None, "notes");
        let [mut behind, mut w] = devices(w);
        let there = move_rows(&mut w, &a, &[r], &b, vec![]);
        let apart = move_apart(&mut w, &b, &there[0], &c);
        let copy = w.row_page(&c, &apart).unwrap();
        if partial {
            for doc in [
                Document::Table(b.clone()),
                Document::Table(c.clone()),
                Document::Page(copy.clone()),
            ] {
                receive(&mut behind, &mut w, &doc);
            }
            w = behind;
        }
        if purged {
            w.purge(&owner(), &Purge::Table(b.clone())).unwrap();
        }
        let deleted = delete_table(&mut w, &a);
        w.purge_trash(&owner(), &deleted).unwrap();
        let mut w = Workspace::open(w.into_store()).unwrap();
        assert_eq!(w.earlier_page(&copy).unwrap().unwrap().page, p);
        assert_eq!(texts(&mut w, &p), [["notes"]]);
        for table in [b, c] {
            let deleted = delete_table(&mut w, &table);
            w.purge_trash(&owner(), &deleted).unwrap();
        }
        let chunks = w.into_store().chunks(&Document::Page(p)).unwrap();
        assert!(chunks.is_empty(), "{partial} {purged}");
    }
}

#[test]
fn trash_keeps_the_page_of_a_row_another_device_brought_back() {
    use super::moved_rows::move_rows;
    let (mut w, area, _) = private_page("Home");
    let [a, b, c] = ["A", "B", "C"].map(|name| table_in_area(&mut w, &area, name));
    let r = row(&mut w, &a);
    let p = w.row_page(&a, &r).unwrap();
    section(&mut w, &p, None, "notes");
    let there = move_rows(&mut w, &a, from_ref(&r), &b, vec![]);
    let moved = latest(&mut w);
    let [mut w, mut peer] = devices(w);
    move_rows(&mut w, &b, &there, &c, vec![]);
    peer.revert(&owner(), &[moved]).unwrap();
    receive(&mut w, &mut peer, &Document::Table(a.clone()));
    assert_eq!(w.rows(&a, &all()).unwrap().rows[0].id, r);
    let deleted = delete_table(&mut w, &c);
    w.purge_trash(&owner(), &deleted).unwrap();
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(w.row_page(&a, &r).unwrap(), p);
    assert_eq!(texts(&mut w, &p), [["notes"]]);
}
