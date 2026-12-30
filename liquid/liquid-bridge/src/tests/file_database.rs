use super::app::test_app_runtime;
use crate::api::file_database::FileDatabase;

#[test]
fn a_database_file_opens_in_the_worker_and_refusals_come_back_as_codes() {
    let runtime = test_app_runtime();
    let opened = FileDatabase::open(&runtime, b"").unwrap();
    let contents = opened.contents();
    assert!(contents.tables.is_empty() && !contents.separate_log);
    for (table, page) in [(0, 0), (0, -1)] {
        let refused = opened.page(table, page).unwrap_err();
        assert_eq!(refused, "database-table-missing");
    }
    let refused = FileDatabase::open(&runtime, b"no database").err();
    assert_eq!(refused.as_deref(), Some("preview-failed"));
    let file = include_bytes!("../../../../tests/fixtures/small.sqlite");
    let opened = FileDatabase::open(&runtime, file).unwrap();
    let refused = opened.page(0, -1).unwrap_err();
    assert_eq!(refused, "database-table-missing");
}
