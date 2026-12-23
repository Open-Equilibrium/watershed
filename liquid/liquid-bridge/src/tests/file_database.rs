use super::app::test_app_runtime;
use crate::api::file_database::FileDatabase;

#[test]
fn a_table_is_read_page_by_page() {
    let file = include_bytes!("../../../../tests/fixtures/small.sqlite");
    let opened = FileDatabase::open(&test_app_runtime(), file).unwrap();
    let contents = opened.contents();
    let [people] = &contents.tables[..] else {
        panic!("one table: {:?}", contents.tables);
    };
    assert_eq!((people.name.as_str(), people.rows), ("People", 60));
    assert_eq!(contents.size, file.len() as i64);
    let last = opened.page(0, 1).unwrap();
    assert_eq!(last.columns, ["id", "name"]);
    assert_eq!(last.rows.len(), 10);
    assert_eq!(last.rows[9], ["60", "Person 60"]);
    for page in [-1, i64::MAX] {
        assert_eq!(
            opened.page(0, page).unwrap_err(),
            "This table is unavailable."
        );
    }
}

#[test]
fn a_database_file_opens_in_the_worker_and_refusals_come_back_in_words() {
    let runtime = test_app_runtime();
    let opened = FileDatabase::open(&runtime, b"").unwrap();
    let contents = opened.contents();
    assert!(contents.tables.is_empty() && !contents.separate_log);
    for (table, page) in [(0, 0), (0, -1)] {
        let refused = opened.page(table, page).unwrap_err();
        assert_eq!(refused, "This table is unavailable.");
    }
    let refused = FileDatabase::open(&runtime, b"no database").err();
    assert_eq!(refused.as_deref(), Some("Could not preview this file."));
}
