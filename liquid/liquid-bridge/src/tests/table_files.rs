use liquid_channel::MAX_TABLE_FILE_BYTES;
use liquid_core::{Actor, FieldKind};
use serde_json::{Value, json};

use super::space::{Space, mutation, query, region};
use crate::api::table_files::{BridgeImportPlace, read_table_files};

#[test]
fn a_file_is_imported_exported_and_updates_the_table_it_came_from() {
    let space = Space::new("table_files");
    let pages = space.pages().len();
    let invoices = "Number;Amount;Note\r\nINV-1;1.240,00 €;=1+1\r\nINV-2;860,00 €;\r\n";
    let files = read_table_files(vec![space.file("Invoices.csv", invoices)]).unwrap();
    let place = BridgeImportPlace {
        area: Some(space.area.clone()),
        parent: None,
        page: None,
    };
    let done = space.import_tables(&files, Some(place), None, region());
    let done = done.unwrap();
    assert_eq!(done.sheets[0].columns[1].kind, FieldKind::Number);
    assert_eq!((done.tables[0].added, done.tables[0].changed), (2, 0));
    assert_eq!(files.progress().done, 2);
    let table = done.tables[0].table.clone();
    let rows = || space.find(query!(Rows, block = &table)).rows.len();
    assert_eq!(rows(), 2);
    let ids = mutation!(
        AddIdField,
        block = &table,
        text = "ID",
        prefix = "INV",
        last = true
    );
    space.apply(ids).unwrap();

    let whole = space.whole_table(table.clone()).unwrap();
    let export = space
        .export_cells(whole.range, whole.names, false, None)
        .unwrap();
    assert_eq!((export.rows, export.fields), (2, 4));
    let text = String::from_utf8(export.bytes).unwrap();
    assert_eq!(
        text,
        "\u{feff}Number,Amount,Note,ID\r\nINV-1,1240.00,'=1+1,INV-1\r\nINV-2,860.00,,INV-2\r\n"
    );
    let again = text.replace("860.00", "870.00");
    let later = read_table_files(vec![space.file("later.csv", again.clone())]).unwrap();
    later.cancel();
    let into = || Some(table.clone());
    let canceled = space.import_tables(&later, None, into(), region());
    assert!(canceled.unwrap_err().contains("cancel"));
    let later = read_table_files(vec![space.file("Later.csv", again)]).unwrap();
    let done = space.import_tables(&later, None, into(), region()).unwrap();
    let shown = &done.sheets[0];
    assert_eq!((shown.added, shown.changed, shown.same), (0, 1, 1));
    space.undo().unwrap();
    space.undo().unwrap();
    space.undo().unwrap();
    assert_eq!(space.pages().len(), pages);
}

#[test]
fn files_an_agent_sends_are_read_to_their_stated_size_and_imported() {
    let space = Space::new("table_files_sent");
    let owner = space.with_core(|core| core.owner().clone()).unwrap();
    let sent = |files: Value, mut body: &[u8]| {
        let args = json!({"files": files});
        (space.door()).import_tables_for(&|_| Ok(Actor::Person(owner.clone())), &args, &mut body)
    };
    let text = b"Name,City\nMira,Graz\n";
    let one = |bytes: u64| json!([{"name": "People.csv", "bytes": bytes}]);
    let size = text.len() as u64;
    let refused = [
        (json!([]), "usage"),
        (json!([{"name": "a.csv"}]), "bad_request"),
        (one(size + 1), "bad_request"),
        (one(MAX_TABLE_FILE_BYTES as u64 + 1), "limit"),
    ];
    for (files, code) in refused {
        assert_eq!(sent(files.clone(), text).unwrap_err().code, code, "{files}");
    }
    let told = sent(one(size), text).unwrap();
    assert_eq!(told["tables"][0]["name"], "People");
    assert_eq!(told["tables"][0]["added"], 1);
}

#[test]
fn a_table_in_a_page_version_can_still_be_exported() {
    let space = Space::new("export-version");
    let table = space.table("Orders");
    space.row(&table);
    space.table_view(&space.page, &table);
    let version = space.version(&space.page);
    let whole = version.whole_table(table).unwrap();
    let export = version
        .export_cells(whole.range, whole.names, false, None)
        .unwrap();
    assert_eq!(export.rows, 1);
}
