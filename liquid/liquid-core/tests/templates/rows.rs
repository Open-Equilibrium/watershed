use super::*;
use liquid_core::{AutomationSetup, Found, Step};

impl Board {
    fn ticket(&mut self) -> RowId {
        let tickets = self.tickets.clone();
        self.w.rows(&tickets, &all()).unwrap().rows[0].id.clone()
    }

    fn written_ticket(&mut self) -> (RowId, PageId) {
        let ticket = self.ticket();
        let page = self.w.row_page(&self.tickets, &ticket).unwrap();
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
    let (ticket, about) = b.written_ticket();
    let (tickets, epics) = (b.tickets.clone(), b.epics.clone());
    let exports = b.w.row_page(&epics, &b.first_epic).unwrap();
    link_to(&mut b.w, &exports, &about);
    show(&mut b.w, &about, &epics);
    let page = b.page.clone();
    link_to(&mut b.w, &page, &about);

    let template = b.save(b.whole());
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
    let exports = b.w.row_page(&own_epics, &b.first_epic).unwrap();
    assert_eq!(b.links(&exports), [new.to_string()]);
    let found = b.w.search("commas", Found::Text, 9).unwrap().len();
    assert_eq!(found, before + 1);

    section(&mut b.w, &new, None, "Only here");
    assert_eq!(texts(&mut b.w, &about).concat().len(), 2);
    let own = b.shown(&template, BlockKind::Database);
    let kept = b.w.row_page(&own, &ticket).unwrap();
    assert_eq!(texts(&mut b.w, &kept).concat().len(), 2);
    assert!(kept != about && kept != new);
    assert_eq!(b.w.written_row_pages(&tickets).unwrap(), [about]);
}

#[test]
fn a_link_to_a_row_nobody_wrote_about_leads_to_the_row_of_the_copy() {
    let mut b = Board::new();
    let ticket = b.ticket();
    let about = b.w.row_page(&b.tickets, &ticket).unwrap();
    let page = b.page.clone();
    link_to(&mut b.w, &page, &about);
    let template = b.save(b.whole());
    let made = b.from(&template);
    for copy in [template, made] {
        let own = b.shown(&copy, BlockKind::Database);
        let row = b.w.row_page(&own, &ticket).unwrap();
        let links = b.links(&copy);
        assert!(links.contains(&row.to_string()));
        assert!(!links.contains(&about.to_string()));
        assert!(b.w.written_row_pages(&own).unwrap().is_empty());
    }
}

#[test]
fn rows_that_stay_out_leave_their_pages_out() {
    let mut b = Board::new();
    b.written_ticket();
    let template = b.save(copied(&[(&b.tickets, false)], true));
    let own = b.shown(&template, BlockKind::Database);
    assert_eq!(b.w.written_row_pages(&own).unwrap(), []);
    assert_eq!(b.w.search("commas", Found::Text, 9).unwrap().len(), 1);
}

#[test]
fn the_page_of_a_row_in_a_template_is_part_of_it() {
    let mut b = Board::new();
    let ticket = b.ticket();
    let template = b.save(b.whole());
    let own = b.shown(&template, BlockKind::Database);
    let page = b.w.row_page(&own, &ticket).unwrap();
    b.w = Workspace::open(b.w.into_store()).unwrap();
    let place = (own.clone(), ticket.clone());
    assert_eq!(b.w.row_of(&page).unwrap(), Some(place));
    assert_eq!(b.w.views(&page, 0, 9).unwrap(), []);
    show(&mut b.w, &page, &own);
    let (inner, _) = table(&mut b.w, &page, "Steps");
    let listed = b.w.tables().unwrap();
    assert!(listed.iter().all(|table| table.id != inner));

    let nested = DuplicatePage {
        id: None,
        page: page.clone(),
        template: true,
        with: copied(&[], true),
    };
    let nested = page_of(created(&mut b.w, nested));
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
    let (ticket, about) = b.written_ticket();
    let elsewhere = area(&mut b.w, "Sales");
    let customers = table_in_area(&mut b.w, &elsewhere, "Customers");
    show(&mut b.w, &about, &customers);
    let template = b.save(b.whole());
    let step = Step::CreatePage {
        template,
        area: b.area.clone(),
        parent: None,
        title: None,
        row: false,
    };
    let setup = Box::new(AutomationSetup {
        name: "Next board".into(),
        trigger: Some(Trigger::RowAdded(b.epics.clone())),
        conditions: Vec::new(),
        steps: vec![step.into()],
        outside: false,
    });
    created(&mut b.w, CreateAutomation { setup });
    let on = b.w.automations().unwrap()[0].id.clone();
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
fn what_the_pages_of_the_rows_show_is_offered_too() {
    let mut b = Board::new();
    let (_, about) = b.written_ticket();
    let area = b.area.clone();
    let comments = table_in_area(&mut b.w, &area, "Comments");
    let link = field(&mut b.w, &comments, "Ticket", Kind::Link);
    let set = SetFieldLink {
        block: comments.clone(),
        field: link,
        table: Some(b.tickets.clone()),
    };
    apply(&mut b.w, set).unwrap();
    show(&mut b.w, &about, &comments);
    let tickets = b.tickets.clone();
    show(&mut b.w, &about, &tickets);
    let page = b.page.clone();
    let told = |b: &mut Board| {
        let parts = b.w.template_choices(&page).unwrap().parts;
        let part = |part: liquid_core::TemplateChoice| (part.name, part.own, part.elsewhere);
        parts.into_iter().map(part).collect::<Vec<_>>()
    };
    let known = |name: &str, own, elsewhere| (name.to_owned(), own, elsewhere);
    let own = [
        known("Tickets", true, 0),
        known("Epics", true, 0),
        known("Comments", true, 0),
    ];
    assert_eq!(told(&mut b), own);
    let notes = common::page(&mut b.w, &area, "Notes");
    show(&mut b.w, &notes, &tickets);
    let shared = [
        known("Tickets", false, 1),
        known("Epics", false, 0),
        known("Comments", false, 1),
    ];
    assert_eq!(told(&mut b), shared);
}

#[test]
fn a_row_page_takes_what_a_template_shows_but_no_pages_below_it() {
    let mut b = Board::new();
    let area = b.area.clone();
    let brief = b.save(b.whole());
    let below = b.children(&brief)[0].0.clone();
    table(&mut b.w, &below, "Only below");
    let ideas = table_in_area(&mut b.w, &area, "Ideas");
    let idea = row(&mut b.w, &ideas);
    let page = b.w.row_page(&ideas, &idea).unwrap();
    let pages = b.w.pages(&area).unwrap();
    let insert = InsertTemplate {
        page: page.clone(),
        after: None,
        template: brief,
    };
    apply(&mut b.w, insert).unwrap();
    assert_eq!(b.w.pages(&area).unwrap(), pages);
    let own = b.shown(&page, BlockKind::Database);
    let title = b.title.clone();
    assert_eq!(b.cells(&own, &title), [Cell::Text("CSV breaks".into())]);
    let names = b.w.tables().unwrap().into_iter().map(|table| table.name);
    let names: Vec<_> = names.collect();
    let brought = ["Epics", "Tickets", "Ideas", "Tickets 2", "Epics 2"];
    assert_eq!(names, brought);
}
