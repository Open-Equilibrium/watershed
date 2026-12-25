use liquid_channel::MAX_TABLE_FILE_BYTES;
use liquid_core::Actor;
use serde_json::{Value, json};

use super::space::{Space, query};
use crate::api::cells::BridgeRegion;
use crate::api::database::BridgeFieldKind;
use crate::api::table_files::{
    BridgeColumnChoice, BridgeColumnTo, BridgeImportChoices, BridgeImportPlace, BridgeSheetChoices,
    read_table_files,
};

fn region() -> BridgeRegion {
    BridgeRegion {
        decimal: ",".into(),
        group: ".".into(),
        day_first: true,
        currency: "EUR".into(),
        language: "de".into(),
        months: Vec::new(),
    }
}

fn sheet() -> BridgeSheetChoices {
    BridgeSheetChoices {
        skip: false,
        separator: None,
        named: None,
        into: None,
        add_all: false,
        same_by: None,
        columns: Vec::new(),
    }
}

#[test]
fn a_file_is_checked_imported_exported_and_updates_the_table_it_came_from() {
    let space = Space::new("table_files");
    let pages = space.pages().len();
    let invoices = "No.;Amount;Note\r\nINV-1;1.240,00 €;=1+1\r\nINV-2;860,00 €;\r\n";
    let files = read_table_files(vec![space.file("Invoices.csv", invoices)]).unwrap();
    let place = || {
        Some(BridgeImportPlace {
            area: Some(space.area.clone()),
            parent: None,
            page: None,
        })
    };
    let left_out = BridgeColumnChoice {
        to: Some(BridgeColumnTo::LeaveOut),
        field: None,
        name: None,
        kind: None,
        address: None,
        several: false,
        table: None,
        turned: false,
        misfits: None,
    };
    let kept = BridgeColumnChoice {
        to: None,
        ..left_out.clone()
    };
    let named = BridgeColumnChoice {
        name: Some("Number".into()),
        ..kept.clone()
    };
    let choices = |third: BridgeColumnChoice| BridgeImportChoices {
        sheets: vec![BridgeSheetChoices {
            columns: vec![named.clone(), kept.clone(), third],
            ..sheet()
        }],
        starts: false,
    };
    let check = |third| space.check_import(&files, place(), choices(third), region());
    let checked = check(left_out).unwrap().sheets.remove(0);
    let kinds = checked.columns.iter().map(|it| (it.field.as_str(), it.to));
    let wanted = [
        ("Number", BridgeColumnTo::New),
        ("Amount", BridgeColumnTo::New),
        ("Note", BridgeColumnTo::LeaveOut),
    ];
    assert_eq!(kinds.collect::<Vec<_>>(), wanted);
    let checked = check(kept.clone()).unwrap();
    assert_eq!(checked.sheets[0].columns[1].kind, BridgeFieldKind::Number);
    assert_eq!(checked.rows, 2);
    let import = |digest: &str| {
        let choices = choices(kept.clone());
        space.import_tables(&files, place(), choices, region(), digest.into())
    };
    let again = import("else").unwrap();
    assert_eq!(
        (again.changed.unwrap(), again.applied),
        (checked.clone(), None)
    );
    let done = import(&checked.digest).unwrap();
    assert_eq!((done.tables[0].added, done.tables[0].changed), (2, 0));
    assert_eq!(files.progress().done, 2);
    let table = done.tables[0].table.clone();
    let rows = || space.find(query!(Rows, block = &table)).rows.len();
    assert_eq!(rows(), 2);

    let whole = space.whole_table(table.clone()).unwrap();
    let export = space.export_cells(whole.range, whole.names).unwrap();
    assert_eq!((export.rows, export.fields), (2, 3));
    let text = String::from_utf8(export.bytes).unwrap();
    assert_eq!(
        text,
        "\u{feff}Number,Amount,Note\r\nINV-1,1240.00,'=1+1\r\nINV-2,860.00,\r\n"
    );
    let later = space.file("later.csv", text.replace("860.00", "870.00"));
    let later = read_table_files(vec![later]).unwrap();
    let choices = || BridgeImportChoices {
        sheets: vec![BridgeSheetChoices {
            into: Some(table.clone()),
            ..sheet()
        }],
        starts: false,
    };
    let checked = space
        .check_import(&later, None, choices(), region())
        .unwrap();
    let shown = &checked.sheets[0];
    assert_eq!((shown.added, shown.changed, shown.same), (0, 1, 1));
    later.cancel();
    let canceled = space.import_tables(&later, None, choices(), region(), checked.digest);
    assert_eq!(canceled.unwrap_err(), "it was canceled");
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
