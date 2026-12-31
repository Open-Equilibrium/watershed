use super::*;
use liquid_core::Found;

impl Board {
    fn written_ticket(&mut self, tickets: &BlockId) -> (RowId, PageId) {
        let ticket = self.first_row(tickets);
        let page = self.w.row_page(tickets, &ticket).unwrap();
        section(&mut self.w, &page, None, "Fields with commas");
        (ticket, page)
    }

    pub(super) fn links(&mut self, page: &PageId) -> Vec<String> {
        links(&mut self.w, page)
    }
}

pub(super) fn links(w: &mut Workspace, page: &PageId) -> Vec<String> {
    let mut links = Vec::new();
    for view in w.views(page, 0, usize::MAX).unwrap() {
        let Some(text) = w.section(page, &view.block).unwrap() else {
            continue;
        };
        let runs = text.into_iter().flat_map(|paragraph| paragraph.runs);
        links.extend(runs.flat_map(|run| run.marks).filter_map(|mark| {
            let TextMark::Link(link) = mark else {
                return None;
            };
            Some(link.strip_prefix(PAGE_LINK)?.to_owned())
        }));
    }
    links
}

#[test]
fn the_pages_of_the_rows_come_along_and_point_at_what_is_new() {
    let mut b = Board::new();
    let template = b.filled();
    let tickets = b.shown(&template, BlockKind::Database);
    let epics = b.linked(&tickets).unwrap();
    let (ticket, about) = b.written_ticket(&tickets);
    let first_epic = b.first_row(&epics);
    let exports = b.w.row_page(&epics, &first_epic).unwrap();
    link_to(&mut b.w, &exports, &about);
    show(&mut b.w, &about, &epics);
    link_to(&mut b.w, &template, &about);

    let before = b.w.search("commas", Found::Text, 9).unwrap().len();
    let page = b.from(&template);
    let own = b.shown(&page, BlockKind::Database);
    let own_epics = b.linked(&own).unwrap();
    let new = b.w.row_page(&own, &ticket).unwrap();
    assert!(b.w.rows(&own, &all()).unwrap().rows[0].page);
    let written = texts(&mut b.w, &new).concat();
    assert_eq!(written, ["Database", "Fields with commas"]);
    assert_eq!(b.shown(&new, BlockKind::Database), own_epics);
    let shown = b.w.table_views(&own_epics).unwrap();
    assert!(shown.iter().any(|(shown, _)| *shown == new));
    assert!(b.links(&page).contains(&new.to_string()));
    let exports = b.w.row_page(&own_epics, &first_epic).unwrap();
    assert_eq!(b.links(&exports), [new.to_string()]);
    let found = b.w.search("commas", Found::Text, 9).unwrap().len();
    assert_eq!(found, before + 1);

    section(&mut b.w, &new, None, "Only here");
    assert_eq!(texts(&mut b.w, &about).concat().len(), 2);
    assert_ne!(about, new);
    assert_eq!(b.w.written_row_pages(&tickets).unwrap(), [about]);
}

#[test]
fn the_page_of_a_row_in_a_template_is_part_of_it() {
    let mut b = Board::new();
    let template = b.filled();
    let own = b.shown(&template, BlockKind::Database);
    let ticket = b.first_row(&own);
    let page = b.w.row_page(&own, &ticket).unwrap();
    b.w = Workspace::open(b.w.into_store()).unwrap();
    let place = (own.clone(), ticket.clone());
    assert_eq!(b.w.row_of(&page).unwrap(), Some(place));
    assert_eq!(b.w.views(&page, 0, 9).unwrap(), []);
    show(&mut b.w, &page, &own);
    let (inner, _) = table(&mut b.w, &page, "Steps");
    let listed = b.w.tables().unwrap();
    assert!(listed.iter().all(|table| table.id != inner));

    let nested = as_template(&mut b.w, &page);
    let pages = b.w.pages(&b.area).unwrap();
    let entry = pages.iter().find(|entry| entry.id == nested).unwrap();
    assert!(entry.template);
    assert_eq!(entry.title, "CSV breaks");
    let shown = b.w.views(&nested, 0, 9).unwrap();
    assert_eq!(shown.len(), 2);
    assert!(shown.iter().all(|view| view.block != own));

    let made = b.from(&template);
    let tickets = b.shown(&made, BlockKind::Database);
    let new = b.w.row_page(&tickets, &ticket).unwrap();
    let shown = b.w.views(&new, 0, 9).unwrap();
    assert!(shown.iter().any(|view| view.block == tickets));
    assert!(shown.iter().all(|view| view.block != inner));
}

#[test]
fn a_step_that_makes_a_page_marks_the_rows_that_have_one() {
    let mut b = Board::new();
    let template = b.filled();
    let tickets = b.shown(&template, BlockKind::Database);
    let (ticket, about) = b.written_ticket(&tickets);
    let elsewhere = area(&mut b.w, "Sales");
    let customers = table_in_area(&mut b.w, &elsewhere, "Customers");
    show(&mut b.w, &about, &customers);
    let step = page_step(&template, &b.area, false);
    let added = Trigger::RowAdded(b.epics.clone());
    let on = automate(&mut b.w, rule("Next board", added, vec![step]));
    let run = |b: &mut Board| b.w.test(&owner(), &on).unwrap().outcome;
    run(&mut b).unwrap();
    let made = b.w.tables().unwrap();
    let made = made.iter().find(|table| table.name == "Tickets 2").unwrap();
    let new = b.w.row_page(&made.id, &ticket).unwrap();
    assert_eq!(b.w.written_row_pages(&made.id).unwrap(), [new]);

    let protect = ProtectTable {
        table: customers,
        roles: Vec::new(),
    };
    apply(&mut b.w, protect).unwrap();
    let refused = run(&mut b).unwrap_err();
    assert!(
        matches!(&refused, Error::Denied { table, .. } if table == "Customers"),
        "{refused:?}"
    );
}

#[test]
fn copied_links_follow_a_row_that_moved_between_tables() {
    let (mut w, _, page) = private_page("Board");
    let (from, _) = table(&mut w, &page, "Requests");
    let (to, _) = table(&mut w, &page, "Tickets");
    let other = row(&mut w, &to);
    let first = row(&mut w, &from);
    let kept = w.row_page(&from, &first).unwrap();
    section(&mut w, &kept, None, "Steps");
    let moved = MoveRows {
        from,
        rows: vec![first],
        to: to.clone(),
        fields: vec![],
        apart: false,
    };
    let ids = id_of!(Rows, created(&mut w, moved));
    let source = w.row_page(&to, &other).unwrap();
    link_to(&mut w, &source, &kept);
    let (copy, _) = block(&mut w, duplicate_table(&page, &to, "Copy"));
    let target = w.row_page(&copy, &ids[0]).unwrap();
    let copied = w.row_page(&copy, &other).unwrap();
    assert_eq!(links(&mut w, &copied), [target.to_string()]);
}
