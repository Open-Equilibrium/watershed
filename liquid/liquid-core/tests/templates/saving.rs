use super::brought_templates::{fills, on_new_row, page};
use super::page_template::sets;
use super::*;
use liquid_core::{Document, Match};

impl Board {
    fn drops(&mut self, page: &PageId) {
        apply(&mut self.w, DeletePage { page: page.clone() }).unwrap();
    }

    fn filter_by_this_row(&mut self, page: &PageId, field: &FieldId) {
        let views = self.w.views(page, 0, usize::MAX).unwrap().into_iter();
        let mut shown = views.filter(|view| view.kind == BlockKind::Database);
        let view = shown.next().unwrap();
        let filter = SetTab {
            page: page.clone(),
            view: view.id,
            tab: view.tabs[0].id.clone(),
            change: tab_change(|it| it.filters = Some(vec![filter(field, Match::ThisRow)])),
        };
        apply(&mut self.w, filter).unwrap();
    }

    fn everything(&mut self) -> Vec<String> {
        let mut told = vec![
            format!("{:?}", self.w.every_table().unwrap()),
            format!("{:?}", self.w.automations().unwrap()),
            format!("{:?}", self.w.pages(&self.area).unwrap()),
        ];
        let mut pages: Vec<PageId> = self
            .w
            .pages(&self.area)
            .unwrap()
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        for table in self.w.every_table().unwrap() {
            let id = &table.id;
            told.push(format!("{:?}", self.w.database(id).unwrap()));
            told.push(format!("{:?}", self.w.rows(id, &all()).unwrap().rows));
            told.push(format!("{:?}", self.w.table_views(id).unwrap()));
            pages.extend(self.w.written_row_pages(id).unwrap());
        }
        for page in pages {
            told.push(format!("{:?}", self.w.views(&page, 0, usize::MAX).unwrap()));
            told.push(format!("{:?}", texts(&mut self.w, &page)));
        }
        told
    }

    fn hits(&mut self) -> Vec<String> {
        let mut told = Vec::new();
        for word in ["mine", "tickets", "guide", "exports"] {
            for kind in [liquid_core::Found::Text, liquid_core::Found::Table] {
                told.push(format!("{:?}", self.w.search(word, kind, 20).unwrap()));
            }
        }
        told
    }
}

#[test]
fn a_table_only_the_saved_page_shows_is_copied_and_one_shown_elsewhere_stays_the_same() {
    let mut b = Board::new();
    let template = b.save();
    let own = b.shown(&template, BlockKind::Database);
    assert_ne!(own, b.tickets);
    assert_ne!(b.linked(&own), Some(b.epics.clone()));

    let epics = b.epics.clone();
    let other = b.share(&[&epics]);
    let template = b.save();
    let own = b.shown(&template, BlockKind::Database);
    assert_ne!(own, b.tickets);
    assert_eq!(b.linked(&own), Some(epics));
    b.drops(&other);

    b.share_all();
    let template = b.save();
    assert_eq!(b.shown(&template, BlockKind::Database), b.tickets);
    let preview = b.w.template_preview(&template).unwrap();
    assert_eq!(
        (preview.shared, preview.tables),
        (vec!["Tickets".into()], vec![])
    );
}

#[test]
fn a_page_inside_comes_along_and_its_table_counts_as_shown_here() {
    let mut b = Board::new();
    let (guide, tickets) = (b.guide.clone(), b.tickets.clone());
    show(&mut b.w, &guide, &tickets);
    let template = b.save();
    let own = b.shown(&template, BlockKind::Database);
    assert_ne!(own, tickets);
    let (inside, title) = b.children(&template).remove(0);
    assert_eq!(title, "How we triage");
    assert_eq!(b.shown(&inside, BlockKind::Database), own);
}

#[test]
fn a_saved_template_holds_no_row_and_nothing_written_about_one() {
    let mut b = Board::new();
    let (tickets, epics) = (b.tickets.clone(), b.epics.clone());
    let row = b.first_row(&tickets);
    let about = b.w.row_page(&tickets, &row).unwrap();
    section(&mut b.w, &about, None, "Call Ada");
    let template = b.save();
    let own = b.shown(&template, BlockKind::Database);
    let linked = b.linked(&own).unwrap();
    for (own, from) in [(&own, &tickets), (&linked, &epics)] {
        assert_eq!(b.w.rows(own, &all()).unwrap().count, 0);
        assert_eq!(b.w.written_row_pages(own).unwrap(), []);
        assert_eq!(b.w.rows(from, &all()).unwrap().count, 1);
    }
}

#[test]
fn no_template_that_comes_along_with_a_saved_page_brings_a_row() {
    let mut b = Board::new();
    let (area, tickets) = (b.area.clone(), b.tickets.clone());
    let draft = page(&mut b.w, &area, None, "Report");
    show(&mut b.w, &draft, &tickets);
    let original = table_in_area(&mut b.w, &area, "Moods");
    show(&mut b.w, &draft, &original);
    let report = as_template(&mut b.w, &draft);
    b.drops(&draft);
    let count = |b: &mut Board| -> Vec<(bool, usize)> {
        let mut tables = b.w.every_table().unwrap();
        tables.retain(|table| table.name == "Moods");
        let counted = tables.iter().map(|table| {
            let rows = b.w.rows(&table.id, &all()).unwrap().count;
            (table.template.as_ref() == Some(&report), rows)
        });
        let mut counted: Vec<_> = counted.collect();
        counted.sort_unstable();
        counted
    };
    let moods = b.w.every_table().unwrap().into_iter();
    let mut moods = moods.filter(|table| table.template.as_ref() == Some(&report));
    let moods = moods.next().unwrap().id;
    common::row(&mut b.w, &moods);
    let step = fills(&b, &report);
    on_new_row(&mut b, &tickets, step);
    let template = b.save();
    let preview = b.w.template_preview(&template).unwrap();
    assert_eq!(preview.templates, ["Report"]);
    assert_eq!(count(&mut b), [(false, 0), (false, 0), (true, 1)]);
}

#[test]
fn saving_a_template_again_leaves_its_rows_out_and_duplicating_it_keeps_them() {
    let mut b = Board::new();
    let template = b.filled();
    for (copy, rows) in [
        (as_template(&mut b.w, &template), 0),
        (doubled(&mut b.w, &template), 1),
    ] {
        let own = b.shown(&copy, BlockKind::Database);
        assert_eq!(b.w.rows(&own, &all()).unwrap().count, rows);
        let listed = b.w.pages(&b.area).unwrap().into_iter();
        assert!(listed.clone().any(|page| page.id == copy && page.template));
    }
}

#[test]
fn a_template_names_each_shared_table_it_uses_also_one_only_linked_or_behind_a_chart() {
    let mut b = Board::new();
    let (area, epics, board) = (b.area.clone(), b.epics.clone(), b.page.clone());
    b.share(&[&epics]);
    let sales = table_in_area(&mut b.w, &area, "Sales");
    chart(
        &mut b.w,
        &board,
        ChartSource::Table(sales),
        ChartValue::Count,
    );
    let template = b.save();
    let preview = b.w.template_preview(&template).unwrap();
    assert_eq!(preview.shared, ["Epics", "Sales"]);
}

#[test]
fn a_page_that_is_deleted_no_longer_keeps_a_table_shared() {
    let mut b = Board::new();
    let other = b.share_all();
    b.drops(&other);
    let template = b.save();
    assert_ne!(b.shown(&template, BlockKind::Database), b.tickets);
}

#[test]
fn the_page_of_a_row_that_shows_a_table_keeps_it_shared_unless_its_table_is_copied() {
    let mut b = Board::new();
    let (tickets, epics, area) = (b.tickets.clone(), b.epics.clone(), b.area.clone());
    let row = b.first_row(&tickets);
    let about = b.w.row_page(&tickets, &row).unwrap();
    show(&mut b.w, &about, &epics);
    show(&mut b.w, &about, &tickets);
    let template = b.save();
    let own = b.shown(&template, BlockKind::Database);
    assert_ne!(own, tickets);
    assert_ne!(b.linked(&own), Some(epics));

    let customers = table_in_area(&mut b.w, &area, "Customers");
    let customer = common::row(&mut b.w, &customers);
    let customer = b.w.row_page(&customers, &customer).unwrap();
    show(&mut b.w, &customer, &tickets);
    let template = b.save();
    assert_eq!(b.shown(&template, BlockKind::Database), tickets);
}

#[test]
fn a_table_linked_from_several_is_copied_only_with_all_of_them_in_any_order() {
    for swapped in [false, true] {
        let (mut w, area, page) = private_page("Plan");
        let (first, _) = table(&mut w, &page, "First");
        let mut names = ["Left", "Right"];
        if swapped {
            names.reverse();
        }
        for name in names {
            table_in_area(&mut w, &area, name);
        }
        let (left, right) = (table_id(&mut w, "Left"), table_id(&mut w, "Right"));
        let mut links = [(&first, &left), (&first, &right), (&right, &left)];
        if swapped {
            links.reverse();
        }
        for (at, (from, to)) in links.into_iter().enumerate() {
            let made = field(&mut w, from, &format!("Link {at}"), Kind::Link);
            set_field_link(&mut w, from, &made, to);
        }
        let own = |w: &mut Workspace| {
            let template = as_template(w, &page);
            let tables = w.every_table().unwrap().into_iter();
            let own = tables.filter(|table| table.template.as_ref() == Some(&template));
            let mut own: Vec<_> = own.map(|table| table.name).collect();
            own.sort();
            own
        };
        assert_eq!(own(&mut w), ["First", "Left", "Right"], "{swapped}");
        let notes = common::page(&mut w, &area, "Notes");
        show(&mut w, &notes, &right);
        assert_eq!(own(&mut w), ["First"], "{swapped}");
    }
}

#[test]
fn a_table_filtered_by_this_row_stays_the_same_so_every_row_can_start_from_the_template() {
    let mut b = Board::new();
    let epics = b.epics.clone();
    let epic = b.first_epic.clone();
    let about = b.w.row_page(&epics, &epic).unwrap();
    let (steps, _) = table(&mut b.w, &about, "Steps");
    let link = field(&mut b.w, &steps, "Epic", Kind::Link);
    set_field_link(&mut b.w, &steps, &link, &epics);
    b.filter_by_this_row(&about, &link);
    let template = as_template(&mut b.w, &about);
    assert_eq!(b.shown(&template, BlockKind::Database), steps);
    apply(&mut b.w, sets(&epics, Some(&template))).unwrap();
}

#[test]
fn deleting_a_template_takes_a_table_added_on_another_device_to_a_lost_page() {
    let mut b = Board::new();
    let template = b.save();
    let sub = page(&mut b.w, &b.area, Some(&template), "Notes");
    let [mut a, mut other] = devices(b.w);
    apply(&mut a, DeletePage { page: sub.clone() }).unwrap();
    let (late, _) = table(&mut other, &sub, "Late");
    for doc in [
        Document::Workspace,
        Document::Area(b.area),
        Document::Page(sub),
        Document::Table(late.clone()),
    ] {
        receive(&mut a, &mut other, &doc);
    }
    assert!(a.database(&late).unwrap().is_some());
    apply(&mut a, DeletePage { page: template }).unwrap();
    assert!(a.database(&late).unwrap().is_none());
}

#[test]
fn taking_back_the_use_of_a_template_leaves_only_what_others_did_meanwhile() {
    for on_row in [None, Some(false), Some(true)] {
        let mut b = Board::new();
        let template = b.filled();
        let (area, tickets, title) = (b.area.clone(), b.tickets.clone(), b.title.clone());
        let page = match on_row {
            Some(true) => {
                let row = b.first_row(&tickets);
                b.w.row_page(&tickets, &row).unwrap()
            }
            _ => page(&mut b.w, &area, None, "Notes"),
        };
        let (written, view) = section(&mut b.w, &page, None, "Mine");
        show(&mut b.w, &page, &tickets);
        let documents = [
            Document::Workspace,
            Document::Area(area.clone()),
            Document::Page(page.clone()),
            Document::Table(tickets.clone()),
        ];
        let before = (b.everything(), b.hits());
        let store = b.w.into_store();
        let [desk, mut laptop] = devices(Workspace::open(store).unwrap());
        b.w = desk;
        let insert = InsertTemplate {
            page: page.clone(),
            after: Some(view),
            template: template.clone(),
        };
        let used = |b: &mut Board| match on_row {
            None => b.make(&template).action,
            Some(_) => apply(&mut b.w, insert.clone()).unwrap().action,
        };
        let first = used(&mut b);
        assert_ne!(b.everything(), before.0);
        b.w.revert(&owner(), &[first]).unwrap();
        assert_eq!((b.everything(), b.hits()), before, "{on_row:?}");
        let again = used(&mut b);

        apply(&mut laptop, splice(&page, &written, 1, 4, "Also mine")).unwrap();
        section(&mut laptop, &page, None, "Mine from the laptop");
        let row = common::row(&mut laptop, &tickets);
        let text = Cell::Text("Mine too".into());
        set_cell(&mut laptop, &tickets, &row, &title, text);
        for document in &documents {
            receive(&mut b.w, &mut laptop, document);
        }
        b.w.revert(&owner(), &[again]).unwrap();
        let undone = b.everything();
        b.w = laptop;
        assert_eq!(undone, b.everything(), "{on_row:?}");
    }
}

#[test]
fn taking_back_a_named_use_of_a_template_keeps_the_newer_change() {
    let mut b = Board::new();
    let template = b.filled();
    let used = b.make(&template);
    let tables = b.w.every_table().unwrap().len();
    apply(&mut b.w, rename_page(&b.guide, "Renamed after")).unwrap();
    b.w.revert(&owner(), &[used.action]).unwrap();
    let board = b.page.clone();
    assert_eq!(b.children(&board)[0].1, "Renamed after");
    assert_eq!(b.w.every_table().unwrap().len(), tables - 2);
}
