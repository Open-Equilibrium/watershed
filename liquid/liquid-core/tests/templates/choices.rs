use super::*;
use liquid_core::TemplateChoice;

impl Board {
    fn choices(&mut self, page: &PageId) -> Vec<TemplateChoice> {
        self.w.template_choices(page).unwrap().parts
    }
}

fn said(choice: &TemplateChoice) -> (&str, bool, usize, usize) {
    (&choice.name, choice.own, choice.rows, choice.elsewhere)
}

#[test]
fn a_table_only_this_page_shows_starts_as_its_own_copy() {
    let mut b = Board::new();
    let page = b.page.clone();
    let choices = b.choices(&page);
    let told: Vec<_> = choices.iter().map(said).collect();
    assert_eq!(told, [("Tickets", true, 1, 0), ("Epics", true, 1, 0)]);
    assert_eq!(choices[1].under, Some(b.tickets.clone()));
    let pages = b.w.template_choices(&page).unwrap().pages;
    assert_eq!(pages, ["How we triage"]);

    let area = b.area.clone();
    let notes = common::page(&mut b.w, &area, "Notes");
    let show = AddTableView {
        page: notes,
        after: None,
        table: b.epics.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(&mut b.w, show).unwrap();
    let choices = b.choices(&page);
    let told: Vec<_> = choices.iter().map(said).collect();
    assert_eq!(told, [("Tickets", true, 1, 0), ("Epics", false, 1, 1)]);
}

#[test]
fn a_template_from_before_gets_its_own_tables_in_place() {
    let mut b = Board::new();
    let template = b.save(Copied::default());
    let shared = b.w.template_preview(&template).unwrap();
    assert_eq!((shared.shared.len(), shared.tables.len()), (1, 0));
    let change = SetTemplateTables {
        page: template.clone(),
        with: copied(&[(&b.tickets, false), (&b.epics, false)], false),
    };
    let changed = apply(&mut b.w, change).unwrap();
    let own = b.shown(&template, BlockKind::Database);
    assert_ne!(own, b.tickets);
    let chart = b.shown(&template, BlockKind::Chart);
    let setup = b.w.chart(&template, &chart).unwrap().unwrap().setup;
    assert_eq!(setup.source, Some(ChartSource::Table(own.clone())));
    let preview = b.w.template_preview(&template).unwrap();
    assert_eq!((preview.shared.len(), preview.tables.len()), (0, 2));
    let views = b.w.views(&template, 0, usize::MAX).unwrap().len();
    assert_eq!(
        views,
        b.w.views(&b.page.clone(), 0, usize::MAX).unwrap().len()
    );
    assert_eq!(b.w.tables().unwrap().len(), 2);
    b.w.revert(&owner(), &[changed.action]).unwrap();
    assert_eq!(b.shown(&template, BlockKind::Database), b.tickets);
}
