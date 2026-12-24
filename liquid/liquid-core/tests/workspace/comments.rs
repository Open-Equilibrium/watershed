use liquid_core::{
    ActionId, Actor, AreaId, BlockId, Cell, Comment, CommentId, Created, Document, EntryQuery,
    Error, Found, IndexWrite, MAX_COMMENT, MemoryStore, Mutation, Origin, PageId, Place, Purge,
    Request, RowId, Store, Template, Write,
};

use super::entries;
use crate::common::*;

struct Board {
    w: Workspace,
    area: AreaId,
    page: PageId,
    table: BlockId,
    row: RowId,
    ticket: PageId,
}

fn board() -> Board {
    let (mut w, area, page) = private_page("Ticket board");
    let (tickets, _) = table(&mut w, &page, "Tickets");
    let name = w.database(&tickets).unwrap().unwrap().fields[0].id.clone();
    let bug = row(&mut w, &tickets);
    let title = Cell::Text("CSV export breaks".into());
    set_cell(&mut w, &tickets, &bug, &name, title);
    let ticket = w.row_page(&tickets, &bug).unwrap();
    Board {
        w,
        area,
        page,
        table: tickets,
        row: bug,
        ticket,
    }
}

fn comment(page: &PageId, text: &str, answers: Option<&CommentId>) -> Mutation {
    Mutation::AddComment {
        page: page.clone(),
        text: text.into(),
        answers: answers.cloned(),
        id: None,
    }
}

fn say(w: &mut Workspace, page: &PageId, text: &str, answers: Option<&CommentId>) -> CommentId {
    match created(w, comment(page, text, answers)) {
        Created::Comment(id) => id,
        other => panic!("a comment, got {other:?}"),
    }
}

fn resolve(page: &PageId, comment: &CommentId, resolved: bool) -> Mutation {
    Mutation::ResolveComment {
        page: page.clone(),
        comment: comment.clone(),
        resolved,
    }
}

fn delete(page: &PageId, comment: &CommentId) -> Mutation {
    Mutation::DeleteComment {
        page: page.clone(),
        comment: comment.clone(),
    }
}

fn said(w: &mut Workspace, page: &PageId) -> Vec<String> {
    let listed = w.comments(page).unwrap().into_iter();
    listed.map(|comment| comment.text).collect()
}

fn found(w: &mut Workspace, text: &str) -> Vec<Option<PageId>> {
    let hits = w.search(text, Found::Comment, 10).unwrap().into_iter();
    hits.map(|hit| hit.page).collect()
}

fn on_card(w: &mut Workspace, table: &BlockId) -> Vec<usize> {
    let rows = w.rows(table, &all()).unwrap().rows.into_iter();
    rows.map(|row| row.comments).collect()
}

fn stored(w: &mut Workspace, document: Document) -> Vec<Vec<u8>> {
    let mut store = w.replace_store(MemoryStore::default());
    let chunks = store.chunks(&document).unwrap();
    w.replace_store(store);
    chunks
}

fn holds(w: &mut Workspace, page: &PageId, text: &str) -> bool {
    let chunks = stored(w, Document::Comments(page.clone()));
    let mut doc = automerge::AutoCommit::load(&chunks.concat()).unwrap();
    doc.get_changes(&[]).iter().any(|change| {
        change
            .raw_bytes()
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    })
}

fn titles(w: &mut Workspace, page: &PageId) -> Vec<String> {
    let query = EntryQuery {
        page: Some(page.clone()),
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 50,
    };
    let listed = w.entries(&query).unwrap().entries.into_iter();
    listed.map(|entry| entry.title).collect()
}

fn latest(w: &mut Workspace) -> ActionId {
    entries(w)[0].actions[0].clone()
}

#[test]
fn comments_stand_in_the_order_they_were_written_with_their_answers_below() {
    let mut b = board();
    let first = say(&mut b.w, &b.page, "Which export?", None);
    let second = say(&mut b.w, &b.page, "Looks fixed.", None);
    let answer = say(&mut b.w, &b.page, "The CSV one.", Some(&first));
    say(&mut b.w, &b.page, "Thanks.", Some(&answer));

    let mut w = Workspace::open(b.w.into_store()).unwrap();
    let listed = w.comments(&b.page).unwrap();
    let shown: Vec<(&str, Option<&CommentId>)> = listed
        .iter()
        .map(|comment| (comment.text.as_str(), comment.answers.as_ref()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Which export?", None),
            ("The CSV one.", Some(&first)),
            ("Thanks.", Some(&first)),
            ("Looks fixed.", None),
        ]
    );
    assert_eq!(listed[3].id, second);
    assert!(listed.iter().all(|comment| comment.author == owner()));
    assert!(listed.iter().all(|comment| comment.at > 0));
    assert!(listed.iter().all(|comment| !comment.edited));
}

#[test]
fn a_comment_needs_a_text_a_page_and_something_to_answer() {
    let mut b = board();
    let first = say(&mut b.w, &b.page, "  Which export?\n", None);
    assert_eq!(said(&mut b.w, &b.page), ["Which export?"]);
    let long = "x".repeat(MAX_COMMENT + 1);
    let unknown = CommentId::new().unwrap();
    let nowhere = PageId::new().unwrap();
    let before = entries(&mut b.w).len();
    let mut taken = comment(&b.page, "Again", None);
    if let Mutation::AddComment { id, .. } = &mut taken {
        *id = Some(first.clone());
    }
    for (change, blank) in [
        (comment(&b.page, " \n", None), true),
        (comment(&b.page, &long, None), false),
        (comment(&b.page, "Yes", Some(&unknown)), false),
        (comment(&nowhere, "Yes", None), false),
        (resolve(&b.page, &unknown, true), false),
        (delete(&b.page, &unknown), false),
        (taken, true),
    ] {
        let refused = apply(&mut b.w, change.clone()).unwrap_err();
        assert_eq!(matches!(refused, Error::Refused(_)), blank, "{change:?}");
    }
    assert_eq!(entries(&mut b.w).len(), before);
    assert_eq!(said(&mut b.w, &b.page), ["Which export?"]);
}

#[test]
fn only_its_writer_changes_a_comment_and_it_says_so() {
    let mut b = board();
    let own = say(&mut b.w, &b.page, "Which exprot?", None);
    let agent = scribe(&mut b.w, Template::CanEdit);
    let from_agent =
        b.w.apply(Request {
            actor: agent,
            origin: liquid_core::Origin::Cli,
            mutation: comment(&b.page, "The CSV one.", Some(&own)),
        })
        .unwrap();
    let Some(Created::Comment(foreign)) = from_agent.created else {
        panic!("a comment")
    };
    let edit = |comment: &CommentId, text: &str| Mutation::EditComment {
        page: b.page.clone(),
        comment: comment.clone(),
        text: text.into(),
    };
    apply(&mut b.w, edit(&own, "Which export?")).unwrap();
    let refused = apply(&mut b.w, edit(&foreign, "Mine now."));
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    let listed = b.w.comments(&b.page).unwrap();
    let shown: Vec<(&str, bool)> = listed
        .iter()
        .map(|comment| (comment.text.as_str(), comment.edited))
        .collect();
    assert_eq!(shown, [("Which export?", true), ("The CSV one.", false)]);
    assert!(matches!(&listed[1].author, Actor::Agent { thread, .. } if thread == "t"));
    assert_eq!(found(&mut b.w, "exprot"), []);
    assert_eq!(found(&mut b.w, "export"), [Some(b.page.clone())]);
}

#[test]
fn a_card_and_the_header_count_what_is_open() {
    let mut b = board();
    let ticket = b.ticket.clone();
    let first = say(&mut b.w, &ticket, "Which export?", None);
    say(&mut b.w, &ticket, "The CSV one.", Some(&first));
    say(&mut b.w, &ticket, "Looks fixed.", None);
    let counts = |w: &mut Workspace| (on_card(w, &b.table), w.open_comments(&ticket).unwrap());
    assert_eq!(counts(&mut b.w), (vec![3], 3));

    apply(&mut b.w, resolve(&ticket, &first, true)).unwrap();
    assert_eq!(counts(&mut b.w), (vec![1], 1));
    let listed = b.w.comments(&ticket).unwrap();
    let resolved: Vec<bool> = listed.iter().map(|comment| comment.resolved).collect();
    assert_eq!(resolved, [true, true, false]);
    assert_eq!(found(&mut b.w, "CSV").len(), 1);
    let mut w = Workspace::open(b.w.into_store()).unwrap();
    assert_eq!(counts(&mut w), (vec![1], 1));

    say(&mut w, &ticket, "Still broken.", Some(&first));
    assert_eq!(counts(&mut w), (vec![4], 4));
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(counts(&mut w), (vec![1], 1));

    let mut store = w.into_store();
    let gone: Vec<IndexWrite> = store
        .indexed_of(Found::Comment)
        .unwrap()
        .into_iter()
        .map(|(id, _)| IndexWrite {
            found: Found::Comment,
            id,
            entry: None,
        })
        .collect();
    assert_eq!(gone.len(), 3);
    store.index(&gone, Some(0)).unwrap();
    let mut w = Workspace::open(store).unwrap();
    assert_eq!(counts(&mut w), (vec![1], 1));
    assert_eq!(found(&mut w, "CSV").len(), 1);
}

#[test]
fn commenting_a_row_does_not_write_its_page() {
    let mut b = board();
    say(&mut b.w, &b.ticket, "Which export?", None);
    assert!(!b.w.rows(&b.table, &all()).unwrap().rows[0].page);
    assert!(stored(&mut b.w, Document::Page(b.ticket.clone())).is_empty());
    let mut w = Workspace::open(b.w.into_store()).unwrap();
    assert_eq!(said(&mut w, &b.ticket), ["Which export?"]);
    assert_eq!(on_card(&mut w, &b.table), [1]);
}

#[test]
fn reading_the_comments_of_a_page_without_any_stores_nothing() {
    let mut b = board();
    assert_eq!(b.w.comments(&b.page).unwrap(), Vec::<Comment>::new());
    assert_eq!(b.w.open_comments(&b.page).unwrap(), 0);
    assert!(stored(&mut b.w, Document::Comments(b.page.clone())).is_empty());
    let nowhere = PageId::new().unwrap();
    assert_eq!(b.w.comments(&nowhere), Err(Error::NotFound));
}

#[test]
fn two_devices_that_comment_first_end_with_both_comments() {
    let b = board();
    let store = b.w.into_store();
    let mut desk = Workspace::open(store.clone()).unwrap();
    let mut laptop = Workspace::open(store).unwrap();
    say(&mut desk, &b.page, "From the desk.", None);
    say(&mut laptop, &b.page, "From the laptop.", None);
    let document = Document::Comments(b.page.clone());
    let sent = stored(&mut laptop, document.clone()).into_iter();
    let writes: Vec<Write> = sent
        .map(|chunk| Write::Append {
            document: document.clone(),
            chunk,
        })
        .collect();
    let mut store = desk.into_store();
    store.migrate(&writes).unwrap();
    let mut desk = Workspace::open(store).unwrap();
    let mut both = said(&mut desk, &b.page);
    both.sort();
    assert_eq!(both, ["From the desk.", "From the laptop."]);
}

#[test]
fn deleting_a_comment_takes_its_answers_and_undo_brings_them_back() {
    let mut b = board();
    let first = say(&mut b.w, &b.page, "Which export?", None);
    let answer = say(&mut b.w, &b.page, "The CSV one.", Some(&first));
    say(&mut b.w, &b.page, "Looks fixed.", None);
    apply(&mut b.w, delete(&b.page, &first)).unwrap();
    assert_eq!(said(&mut b.w, &b.page), ["Looks fixed."]);
    assert_eq!(found(&mut b.w, "CSV"), []);
    let late = apply(&mut b.w, comment(&b.page, "Late", Some(&first)));
    assert_eq!(late, Err(Error::NotFound));

    b.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(said(&mut b.w, &b.page).len(), 3);
    assert_eq!(found(&mut b.w, "CSV").len(), 1);
    apply(&mut b.w, delete(&b.page, &answer)).unwrap();
    assert_eq!(said(&mut b.w, &b.page), ["Which export?", "Looks fixed."]);
    assert_eq!(b.w.open_comments(&b.page).unwrap(), 2);
}

#[test]
fn comments_leave_the_search_with_their_page_and_come_back_with_it() {
    let mut b = board();
    let under = page(&mut b.w, &b.area, "Notes");
    say(&mut b.w, &under, "zebra", None);
    say(&mut b.w, &b.ticket, "zebra", None);
    let sorted = |mut pages: Vec<Option<PageId>>| {
        pages.sort();
        pages
    };
    let both = sorted(vec![Some(under.clone()), Some(b.ticket.clone())]);
    assert_eq!(sorted(found(&mut b.w, "zebra")), both);
    for (gone, left) in [
        (
            Mutation::DeletePage {
                page: under.clone(),
            },
            &b.ticket,
        ),
        (
            Mutation::RemoveRow {
                block: b.table.clone(),
                row: b.row.clone(),
            },
            &under,
        ),
        (
            Mutation::DeleteTable {
                block: b.table.clone(),
            },
            &under,
        ),
    ] {
        apply(&mut b.w, gone).unwrap();
        assert_eq!(found(&mut b.w, "zebra"), [Some(left.clone())]);
        b.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(sorted(found(&mut b.w, "zebra")), both);
        assert_eq!(on_card(&mut b.w, &b.table), [1]);
    }
}

#[test]
fn a_moved_page_keeps_its_comments_and_a_copy_starts_without() {
    let mut b = board();
    let under = page(&mut b.w, &b.area, "Notes");
    let first = say(&mut b.w, &under, "Which export?", None);
    let there = Mutation::MovePage {
        page: under.clone(),
        parent: Some(b.page.clone()),
        place: Place::Last,
    };
    apply(&mut b.w, there).unwrap();
    assert_eq!(b.w.comments(&under).unwrap()[0].id, first);
    let copy = Mutation::DuplicatePage {
        page: under.clone(),
        template: false,
        id: None,
        with: Default::default(),
    };
    let Created::Page(copied) = created(&mut b.w, copy) else {
        panic!("a Page")
    };
    assert!(said(&mut b.w, &copied).is_empty());
}

#[test]
fn restoring_a_version_leaves_the_comments_alone() {
    let mut b = board();
    let (text, _) = section(&mut b.w, &b.page, None, "Plan");
    let then = latest(&mut b.w);
    apply(&mut b.w, splice(&b.page, &text, 5, 0, " B")).unwrap();
    let versions = b.w.versions(&b.page).unwrap();
    say(&mut b.w, &b.page, "Which plan?", None);
    assert_eq!(b.w.versions(&b.page).unwrap(), versions);
    b.w.restore(&owner(), &b.page, &then).unwrap();
    assert_eq!(texts(&mut b.w, &b.page)[0], ["Plan"]);
    assert_eq!(said(&mut b.w, &b.page), ["Which plan?"]);
}

#[test]
fn history_names_what_happened_to_the_comments_of_a_page() {
    let mut b = board();
    let ticket = b.ticket.clone();
    let first = say(&mut b.w, &ticket, "hunter2", None);
    say(&mut b.w, &ticket, "Really?", Some(&first));
    apply(&mut b.w, resolve(&ticket, &first, true)).unwrap();
    apply(&mut b.w, resolve(&ticket, &first, false)).unwrap();
    apply(&mut b.w, delete(&ticket, &first)).unwrap();
    let on = "“CSV export breaks”";
    assert_eq!(
        titles(&mut b.w, &ticket)[..5],
        [
            format!("Deleted a comment on {on}"),
            format!("Reopened a comment on {on}"),
            format!("Resolved a comment on {on}"),
            format!("Answered a comment on {on}"),
            format!("Commented on {on}"),
        ]
    );
    let elsewhere = titles(&mut b.w, &b.page).concat();
    assert!(!elsewhere.contains("comment"), "{elsewhere}");
    let listed = b.w.history(None, 100).unwrap();
    assert!(!format!("{listed:?}").contains("hunter2"));
    let shown = b.w.changes(std::slice::from_ref(&listed[4].id)).unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].kind, "Comment");
    assert_eq!(shown[0].after.as_deref(), Some("hunter2"));
    for (at, before, after) in [
        (2, "hunter2", "hunter2 (resolved)"),
        (1, "hunter2 (resolved)", "hunter2"),
    ] {
        let shown = b.w.changes(std::slice::from_ref(&listed[at].id)).unwrap();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].before.as_deref(), Some(before));
        assert_eq!(shown[0].after.as_deref(), Some(after));
    }
}

#[test]
fn a_long_comment_still_tells_that_it_was_resolved() {
    let mut b = board();
    let ticket = b.ticket.clone();
    let long = say(&mut b.w, &ticket, &"a".repeat(400), None);
    let done = apply(&mut b.w, resolve(&ticket, &long, true)).unwrap();
    let shown = b.w.changes(&[done.action]).unwrap().remove(0);
    let cut = format!("{}…", "a".repeat(300));
    assert_eq!(shown.before, Some(cut.clone()));
    assert_eq!(shown.after, Some(format!("{cut} (resolved)")));
}

#[test]
fn one_comment_reads_as_it_does_among_all() {
    let mut b = board();
    let ticket = b.ticket.clone();
    let first = say(&mut b.w, &ticket, "Broken", None);
    let answer = say(&mut b.w, &ticket, "Since when?", Some(&first));
    apply(&mut b.w, resolve(&ticket, &first, true)).unwrap();
    for said in b.w.comments(&ticket).unwrap() {
        assert!(said.resolved);
        let alone = b.w.comment(&ticket, &said.id).unwrap();
        assert_eq!(alone, Some(said));
    }
    apply(&mut b.w, delete(&ticket, &first)).unwrap();
    for gone in [first, answer] {
        assert_eq!(b.w.comment(&ticket, &gone).unwrap(), None);
    }
}

#[test]
fn every_document_is_found_by_its_key() {
    let b = board();
    let block = b.table.clone();
    let documents = [
        Document::Workspace,
        Document::Area(b.area),
        Document::Page(b.page),
        Document::Table(block.clone()),
        Document::App(block.clone()),
        Document::Code(block),
        Document::Comments(b.ticket),
    ];
    for document in documents {
        assert_eq!(Document::parse(&document.key()), Some(document));
    }
}

#[test]
fn a_comment_id_in_use_on_another_page_is_refused() {
    let mut b = board();
    let first = say(&mut b.w, &b.page, "Which export?", None);
    let again = |page: &PageId| Mutation::AddComment {
        page: page.clone(),
        text: "Another".into(),
        answers: None,
        id: Some(first.clone()),
    };
    for resolved in [false, true] {
        if resolved {
            apply(&mut b.w, resolve(&b.page, &first, true)).unwrap();
        }
        for page in [&b.page, &b.ticket] {
            let refused = apply(&mut b.w, again(page));
            assert!(matches!(refused, Err(Error::Refused(_))));
        }
        assert_eq!(said(&mut b.w, &b.page), ["Which export?"]);
        assert!(said(&mut b.w, &b.ticket).is_empty());
        let open = usize::from(!resolved);
        assert_eq!(b.w.open_comments(&b.page).unwrap(), open);
        assert_eq!(found(&mut b.w, "export"), [Some(b.page.clone())]);
    }
}

#[test]
fn an_agents_comment_can_be_reverted_and_waits_for_no_review() {
    let mut b = board();
    let agent = scribe(&mut b.w, Template::CanEdit);
    let before = b.w.to_review().unwrap().len();
    let said_it = b.w.apply(Request {
        actor: agent,
        origin: liquid_core::Origin::Cli,
        mutation: comment(&b.page, "The CSV one.", None),
    });
    let action = said_it.unwrap().action;
    assert_eq!(b.w.to_review().unwrap().len(), before);
    b.w.revert(&owner(), &[action]).unwrap();
    assert!(said(&mut b.w, &b.page).is_empty());
    assert!(found(&mut b.w, "CSV").is_empty());
}

#[test]
fn deleting_the_versions_of_a_page_keeps_its_comments_and_forgets_the_deleted_ones() {
    let mut b = board();
    for page in [b.page.clone(), b.ticket.clone()] {
        let first = say(&mut b.w, &page, "hunter1", None);
        say(&mut b.w, &page, "hunter2", Some(&first));
        say(&mut b.w, &page, "Stays", None);
        apply(&mut b.w, delete(&page, &first)).unwrap();
        let orphaned = say(&mut b.w, &page, "Asked", None);
        let asked = latest(&mut b.w);
        say(&mut b.w, &page, "hunter3", Some(&orphaned));
        b.w.revert(&owner(), &[asked]).unwrap();
        assert!(holds(&mut b.w, &page, "hunter2"));

        b.w.purge(&owner(), &Purge::Page(page.clone())).unwrap();
        let mut w = Workspace::open(b.w.into_store()).unwrap();
        assert_eq!(said(&mut w, &page), ["Stays"]);
        assert_eq!(w.open_comments(&page).unwrap(), 1);
        for gone in ["hunter1", "hunter2", "hunter3"] {
            assert!(!holds(&mut w, &page, gone), "{gone}");
        }
        assert!(holds(&mut w, &page, "Stays"));
        say(&mut w, &page, "Goes on", None);
        assert_eq!(said(&mut w, &page), ["Stays", "Goes on"]);
        b.w = w;
    }
}

#[test]
fn deleting_for_good_takes_the_comments_along() {
    let mut b = board();
    let under = page(&mut b.w, &b.area, "Notes");
    let other = row(&mut b.w, &b.table);
    let stays = b.w.row_page(&b.table, &other).unwrap();
    for page in [&under, &b.ticket, &stays] {
        say(&mut b.w, page, "hunter2", None);
    }
    let kept =
        |w: &mut Workspace, page: &PageId| !stored(w, Document::Comments(page.clone())).is_empty();
    let gone = Mutation::DeletePage {
        page: under.clone(),
    };
    apply(&mut b.w, gone).unwrap();
    assert!(kept(&mut b.w, &under));
    b.w.purge(&owner(), &Purge::Page(under.clone())).unwrap();
    assert!(!kept(&mut b.w, &under));

    let gone = Mutation::RemoveRow {
        block: b.table.clone(),
        row: b.row.clone(),
    };
    apply(&mut b.w, gone).unwrap();
    let mut w = Workspace::open(b.w.into_store()).unwrap();
    w.purge(&owner(), &Purge::Table(b.table.clone())).unwrap();
    assert!(!kept(&mut w, &b.ticket));
    assert_eq!(said(&mut w, &stays), ["hunter2"]);

    let gone = Mutation::DeleteTable {
        block: b.table.clone(),
    };
    apply(&mut w, gone).unwrap();
    w.purge(&owner(), &Purge::Table(b.table.clone())).unwrap();
    assert!(!kept(&mut w, &stays));
    assert!(found(&mut w, "hunter2").is_empty());
}

#[test]
fn an_exported_page_ends_with_its_comments() {
    let mut b = board();
    section(&mut b.w, &b.page, None, "Plan");
    let first = say(&mut b.w, &b.page, "Which *export*?\nThis one?", None);
    say(&mut b.w, &b.page, "The CSV one.", Some(&first));
    apply(&mut b.w, resolve(&b.page, &first, true)).unwrap();
    let export = b.w.export_markdown(&b.page, false).unwrap();
    let (_, comments) = export.files[0].text.split_once("## Comments\n\n").unwrap();
    let day = |line: &str| line.replace(char::is_numeric, "0");
    assert_eq!(
        day(comments),
        "- benni, 0000-00-00 00:00 UTC, resolved: Which \\*export\\*?\\\n  This one?\n  - benni, 0000-00-00 00:00 UTC: The CSV one.\n"
    );
    let page = b.area_page();
    let bare = b.w.export_markdown(&page, false).unwrap();
    assert!(!bare.files[0].text.contains("Comments"));
}

impl Board {
    fn area_page(&mut self) -> PageId {
        page(&mut self.w, &self.area.clone(), "Empty")
    }
}

#[test]
fn undoing_a_resolve_that_was_reopened_since_is_no_conflict() {
    let mut b = board();
    let scribe = scribe(&mut b.w, Template::CanEdit);
    let first = say(&mut b.w, &b.page, "Which export?", None);
    apply(&mut b.w, resolve(&b.page, &first, true)).unwrap();
    let reopened = b.w.apply(Request {
        actor: scribe,
        origin: liquid_core::Origin::Cli,
        mutation: resolve(&b.page, &first, false),
    });
    reopened.unwrap();

    b.w.undo(&owner()).unwrap().unwrap();

    assert!(b.w.comments(&b.page).unwrap().is_empty());
}

#[test]
fn undoing_a_comment_whose_area_cannot_be_read_waits_until_it_can() {
    let mut b = board();
    say(&mut b.w, &b.page, "Check this", None);
    let newest = b.w.history(None, 1).unwrap()[0].id.clone();
    let (mut w, whole) = unread(b.w, &b.area);
    assert!(matches!(w.undo(&owner()), Err(Error::Document(_))));
    assert_eq!(w.history(None, 1).unwrap()[0].id, newest);

    let mut w = read_again(w, &b.area, whole);
    assert_eq!(w.open_comments(&b.page).unwrap(), 1);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(w.open_comments(&b.page).unwrap(), 0);
    assert!(w.search("Check", Found::Comment, 5).unwrap().is_empty());
}

#[test]
fn what_has_a_commented_row_is_deleted_for_good_beside_an_area_that_cannot_be_read() {
    let (mut w, _, habits) = app_workspace();
    let work = area(&mut w, "Work");
    let source = r#"import { app, table, text } from "liquid:app";
const habits = table("Habits", { name: text() });
export default app({ tables: { habits }, queries: {}, actions: {} });"#;
    let (app, _) = create_app(&mut w, &habits, source);
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let owned = w.tables().unwrap()[0].id.clone();
    let (costs, _) = table(&mut w, &habits, "Costs");
    let pages = [&owned, &costs].map(|table| {
        let row = row(&mut w, table);
        let page = w.row_page(table, &row).unwrap();
        say(&mut w, &page, "Check this", None);
        page
    });
    let delete = Mutation::DeleteTable {
        block: costs.clone(),
    };
    apply(&mut w, delete).unwrap();
    w.revert(&owner(), &[made]).unwrap();
    let (mut w, _) = unread(w, &work);
    w.purge(&owner(), &Purge::App(app)).unwrap();
    w.purge(&owner(), &Purge::Table(costs)).unwrap();
    let mut store = w.into_store();
    for page in pages {
        let said = store.chunks(&Document::Comments(page)).unwrap();
        assert!(said.is_empty());
    }
}

#[test]
fn the_history_of_a_row_with_only_a_comment_is_deleted_for_good_after_a_restart() {
    let mut b = board();
    let said = say(&mut b.w, &b.ticket, "Check this", None);
    let delete = Mutation::DeleteComment {
        page: b.ticket.clone(),
        comment: said,
    };
    apply(&mut b.w, delete).unwrap();
    let mut w = Workspace::open(b.w.into_store()).unwrap();
    let kept = w.purge(&owner(), &Purge::Page(b.ticket));
    assert!(kept.is_ok(), "{kept:?}");
}

#[test]
fn undoing_a_comment_on_a_deleted_row_works_beside_an_area_that_cannot_be_read() {
    let mut b = board();
    let work = area(&mut b.w, "Work");
    let said = comment(&b.ticket, "Check this", None);
    let said = apply(&mut b.w, said).unwrap().action;
    let delete = Mutation::RemoveRow {
        block: b.table.clone(),
        row: b.row.clone(),
    };
    let gone = apply(&mut b.w, delete).unwrap().action;
    let (mut w, _) = unread(b.w, &work);
    w.revert(&owner(), &[said]).unwrap();
    w.revert(&owner(), &[gone]).unwrap();
    assert!(w.comments(&b.ticket).unwrap().is_empty());
}

#[test]
fn undoing_a_comment_tells_that_an_answer_of_another_goes_with_it() {
    let mut b = board();
    let writer = scribe(&mut b.w, Template::CanEdit);
    let top = say(&mut b.w, &b.page, "Check this", None);
    let answer = Request {
        actor: writer,
        origin: Origin::Cli,
        mutation: comment(&b.page, "Checked", Some(&top)),
    };
    b.w.apply(answer).unwrap();
    let undone = b.w.undo(&owner()).unwrap().unwrap();
    assert!(b.w.comments(&b.page).unwrap().is_empty());
    assert_eq!(undone.left.hidden, 1);
}

#[test]
fn undoing_a_comment_tells_that_another_resolved_and_reopened_it() {
    let mut b = board();
    let writer = scribe(&mut b.w, Template::CanEdit);
    let top = say(&mut b.w, &b.page, "Check this", None);
    for resolved in [true, false] {
        let turn = Request {
            actor: writer.clone(),
            origin: Origin::Cli,
            mutation: Mutation::ResolveComment {
                page: b.page.clone(),
                comment: top.clone(),
                resolved,
            },
        };
        b.w.apply(turn).unwrap();
    }
    let undone = b.w.undo(&owner()).unwrap().unwrap();
    assert!(b.w.comments(&b.page).unwrap().is_empty());
    assert_eq!(undone.left.hidden, 2);
}
