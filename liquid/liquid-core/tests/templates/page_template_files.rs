use super::page_template::{Customers, told_on};
use super::*;
use liquid_core::{Changed, Shown, SourceId};
use serde_json::json;

const NOT_COMPUTED: &str = "Not computed yet: Liquid cannot read a Source it uses.";

fn spend(path: &std::path::Path, sum: u32) {
    std::fs::write(path, format!("Date,Amount\n2026-10-24,{sum}\n")).unwrap();
}

fn hears(w: &mut Workspace, page: &PageId, source: &SourceId) -> bool {
    let block = w.views(page, 0, 10).unwrap()[1].block.clone();
    w.source_changed(source).unwrap();
    told_on(w, page, &[Changed::Source(source.clone())])
        .contains(&Changed::Block(page.clone(), block))
}

#[test]
fn a_number_of_a_template_follows_its_file_on_the_pages_that_show_it() {
    let mut c = Customers::new();
    let folder = Folder::new("page-template-file");
    let path = folder.0.join("ledger.csv");
    spend(&path, 900);
    let added =
        c.w.add_source(&owner(), &c.area, None, path.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let Shown::Table(csv) = c.w.source_file(&source, "").unwrap().shown else {
        panic!("a table")
    };
    c.change_template("");
    let sum = EditSection {
        page: c.template.clone(),
        block: c.agenda.clone(),
        edits: vec![SectionEdit::Value {
            at: 1,
            formula: format!("SUM({{{source}.{}}})", csv.columns[1].id),
        }],
    };
    apply(&mut c.w, sum).unwrap();
    let page = c.page();
    let block = c.w.views(&page, 0, 10).unwrap()[1].block.clone();
    let read = |w: &mut Workspace| {
        let named = json!({"page": page.to_string()});
        w.cli(owner(), "page read", named).unwrap().0
    };

    assert_eq!(c.texts()[1], "900");
    assert_eq!(read(&mut c.w).get("problem"), None);
    c.w.values_shown(&page, &block).unwrap();
    let sources = c.w.sources_of_values(&page, &block).unwrap();
    assert_eq!(sources, std::slice::from_ref(&source));

    spend(&path, 950);
    assert!(hears(&mut c.w, &page, &source));
    assert_eq!(c.texts()[1], "950");

    std::fs::remove_file(&path).unwrap();
    assert!(hears(&mut c.w, &page, &source));
    assert_eq!(c.texts()[1], "–");
    assert_eq!(read(&mut c.w)["problem"], NOT_COMPUTED);

    spend(&path, 990);
    assert!(hears(&mut c.w, &page, &source));
    assert_eq!(c.texts()[1], "990");
    assert_eq!(read(&mut c.w).get("problem"), None);
    assert!(!c.written());
}
