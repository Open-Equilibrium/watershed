use crate::common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AgentProfileId, BlockId, Cell, FieldKind, ImportedFile, TableImport, Target, Template,
};
use serde_json::{Value, json};

struct Desk {
    w: Workspace,
    agent: Actor,
    costs: BlockId,
}

fn desk() -> Desk {
    let (mut w, area, _) = private_page("Office");
    let (costs, name) = titled_table(&mut w, &area, "Costs");
    let amount = field(&mut w, &costs, "Amount", FieldKind::Number);
    for (text, number) in [("Rent", 950.0), ("Power", 96.0)] {
        let row = filled_row(&mut w, &costs, &name, Cell::Text(text.into()));
        set_cell(&mut w, &costs, &row, &amount, Cell::Number(number));
    }
    let agent = scribe(&mut w, Template::CanEdit);
    Desk { w, agent, costs }
}

impl Desk {
    fn import(&mut self, files: &[(&str, &str)], args: Value) -> Result<Value, Failure> {
        let files = files.iter().map(|(name, text)| ImportedFile {
            name: (*name).into(),
            bytes: text.as_bytes().to_vec(),
        });
        let import = TableImport::of(files.collect()).unwrap();
        (self.w).agent_import(&self.agent, &args, &import, &mut Vec::new())
    }

    fn rows(&mut self, table: &str) -> Vec<Value> {
        let args = json!({"table": table});
        let (listed, _) = self.w.cli(owner(), "table rows", args).unwrap();
        let rows = listed["rows"].as_array().unwrap().iter();
        rows.map(|row| row["cells"].clone()).collect()
    }

    fn actions(&mut self) -> usize {
        self.w.history(None, 100).unwrap().len()
    }

    fn name(&mut self) -> String {
        let database = self.w.database(&self.costs).unwrap().unwrap();
        database.fields[0].name.clone()
    }

    fn narrow(&mut self, grants: &[&BlockId], allows: liquid_core::Allows) {
        let tables = grants.iter().map(|table| Target::Table((*table).clone()));
        self.allow(tables.map(|table| grant(table, allows)).collect());
    }

    fn allow(&mut self, grants: Vec<liquid_core::Grant>) {
        let role = role(&mut self.w, grants, Vec::new());
        allow_role(&mut self.w, role);
        let profile = AgentProfileId::new("scribe");
        let agent = self
            .w
            .agent_actor("desk", "t", Some(&profile), &mut Vec::new());
        self.agent = agent.unwrap();
    }
}

#[test]
fn a_first_line_with_an_address_is_a_row_and_no_line_of_names() {
    let mut desk = desk();
    let files = [(
        "People.csv",
        "Mira,mira@mira.at\nJon,jon@jon.at\nAda,ada@ada.at\n",
    )];
    let told = desk.import(&files, json!({"dry-run": true})).unwrap();
    let file = &told["files"][0];
    assert_eq!(
        (&file["rows"], &file["columns"][1]["kind"]),
        (&json!(3), &json!("email"))
    );
}

#[test]
fn a_dry_run_tells_an_agent_what_an_import_changes_and_writes_nothing() {
    let mut desk = desk();
    let name = desk.name();
    let may = format!("{name};Amount;Note\nRent;1.240,50;up\nPower;96;\nWater;30;new\n");
    let files = [("may.csv", may.as_str())];
    let before = (desk.actions(), desk.rows("Costs"));
    let dry = json!({"into": "Costs", "decimal-comma": true, "dry-run": true});
    let told = desk.import(&files, dry).unwrap();
    let file = &told["files"][0];
    assert_eq!(
        (&file["added"], &file["changed"], &file["same"]),
        (&json!(1), &json!(1), &json!(1)),
    );
    assert_eq!(file["same_by"], json!(name));
    assert_eq!(file["changes"][0]["row"], "Rent");
    assert_eq!(
        file["changes"][0]["cells"]["Amount"],
        json!(["950", "1.240,5"])
    );
    assert_eq!(file["columns"][2]["to"], "a new field");
    assert_eq!(told["dry_run"], true);
    assert_eq!((desk.actions(), desk.rows("Costs")), before);

    let done = json!({"into": "Costs", "decimal-comma": true, "leave-out": ["Note"]});
    let told = desk.import(&files, done).unwrap();
    assert!(told["action"].is_string());
    assert_eq!(told["files"][0]["columns"][2]["to"], "left out");
    assert_eq!(told["tables"][0]["added"], 1);
    assert_eq!(told["tables"][0]["changed"], 1);
    assert_eq!(desk.actions(), before.0 + 1, "one change");
    let rows = desk.rows("Costs");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["Amount"], 1240.5);
    assert_eq!(rows[1], before.1[1]);
    assert_eq!(rows[2], json!({name: "Water", "Amount": 30.0}));
}

#[test]
fn an_agent_imports_files_as_new_tables_that_link_each_other() {
    let mut desk = desk();
    let files = [
        (
            "Customers.csv",
            "Name,City\nNorth Ltd,Graz\nSouth Ltd,Linz\n",
        ),
        (
            "Invoices.csv",
            "No.,Customer\nINV-1,North Ltd\nINV-2,South Ltd\n",
        ),
    ];
    let told = desk.import(&files, json!({})).unwrap();
    assert_eq!(told["tables"][1]["name"], "Invoices");
    assert_eq!(told["files"][1]["columns"][1]["links_to"], "Customers");
    assert_eq!(desk.rows("Invoices")[0]["Customer"][0]["name"], "North Ltd");
}

#[test]
fn an_agent_imports_into_the_area_it_names() {
    let mut desk = desk();
    let office = desk.w.areas().unwrap()[0].id.clone();
    let shop = area(&mut desk.w, "Shop");
    let target = |area: &liquid_core::AreaId| Target::Area(area.clone());
    let files = [("Orders.csv", "No.\nA-1\n")];
    let areas = |desk: &mut Desk| {
        let listed = desk.w.cli(desk.agent.clone(), "areas", json!({}));
        listed.unwrap().0
    };

    desk.allow(vec![
        grant(target(&office), READ),
        grant(target(&shop), EDIT),
    ]);
    let both = json!([
        {"id": office.to_string(), "name": "Private"},
        {"id": shop.to_string(), "name": "Shop"},
    ]);
    assert_eq!(areas(&mut desk), both);
    let there = json!({"area": shop.to_string()});
    desk.import(&files, there.clone()).unwrap();
    let tables = desk.w.tables().unwrap();
    let made = tables.iter().find(|table| table.name == "Orders").unwrap();
    assert_eq!(made.area, shop);
    let before = desk.actions();
    let page = json!({"area": shop.to_string(), "under": "Office"});
    let table = json!({"area": shop.to_string(), "into": "Costs"});
    for (args, code) in [
        (json!({"area": office.to_string()}), "denied"),
        (json!({"area": "Nope"}), "not_found"),
        (page, "usage"),
        (table, "usage"),
    ] {
        let refused = desk.import(&files, args.clone()).unwrap_err();
        assert_eq!(refused.code, code, "{args}");
    }
    assert_eq!(desk.actions(), before);

    desk.allow(vec![grant(target(&office), EDIT)]);
    assert_eq!(areas(&mut desk), json!([both[0]]));
    assert_eq!(desk.import(&files, there).unwrap_err().code, "not_found");
}

#[test]
fn a_column_name_that_two_columns_share_is_refused_with_the_way_to_go() {
    let mut desk = desk();
    let name = desk.name();
    let text = format!("{name},Net,Net,Gross\nRent,1,2,3\n");
    let files = [("a.csv", text.as_str())];
    let map = |pair: &str| json!({"into": "Costs", "map": [pair], "dry-run": true});
    for args in [
        map("Net=Amount"),
        json!({"into": "Costs", "leave-out": ["Net"]}),
    ] {
        let refused = desk.import(&files, args).unwrap_err();
        assert_eq!(refused.code, "ambiguous");
        for told in ["a.csv", "2, 3", "copy"] {
            assert!(refused.error.contains(told), "{}", refused.error);
        }
    }
    let told = desk.import(&files, map("Gross=Amount")).unwrap();
    assert_eq!(told["files"][0]["columns"][3]["to"], "Amount");
}

#[test]
fn an_import_an_agent_words_wrongly_is_refused_and_writes_nothing() {
    let mut desk = desk();
    let name = desk.name();
    let text = format!("{name},Amount\nRent,1\n");
    let one = [("a.csv", text.as_str())];
    let two = [one[0], one[0]];
    let long: String = (0..=20_000).map(|at| format!("{at}\n")).collect();
    let long = [("log.csv", long.as_str())];
    let before = desk.actions();
    type Files<'a> = &'a [(&'a str, &'a str)];
    let short = [("a.csv", "Amount\n1\n")];
    let cut = [("a.csv", "Amount\n\"1")];
    let cases: [(Files, Value, &str); 13] = [
        (&cut, json!({"into": "Costs"}), "refused"),
        (&cut, json!({"dry-run": true}), "refused"),
        (&one, json!({"into": "Nope"}), "not_found"),
        (&one, json!({"into": "Costs", "under": "Office"}), "usage"),
        (&one, json!({"same": "Amount"}), "usage"),
        (&one, json!({"add-all": true}), "usage"),
        (&two, json!({"into": "Costs"}), "usage"),
        (
            &one,
            json!({"into": "Costs", "leave-out": ["Nope"]}),
            "not_found",
        ),
        (
            &one,
            json!({"into": "Costs", "map": ["Amount=Nope"]}),
            "not_found",
        ),
        (&one, json!({"map": ["Amount=Amount"]}), "usage"),
        (&short, json!({"into": "Costs", "same": name}), "refused"),
        (
            &one,
            json!({"into": "Costs", "map": [format!("{name}=Amount"), "Amount=Amount".to_owned()]}),
            "refused",
        ),
        (&long, json!({"dry-run": true}), "limit"),
    ];
    for (files, args, code) in cases {
        let failure = desk.import(files, args.clone()).unwrap_err();
        assert_eq!(failure.code, code, "{args}: {}", failure.error);
    }
    assert_eq!(desk.actions(), before);
}

#[test]
fn an_agent_neither_imports_nor_exports_what_its_role_does_not_let_it_read() {
    let mut desk = desk();
    let costs = desk.costs.clone();
    let area = desk.w.areas().unwrap()[0].id.clone();
    let (salaries, first) = titled_table(&mut desk.w, &area, "Salaries");
    let secret = filled_row(&mut desk.w, &salaries, &first, Cell::Text("Board".into()));
    let paid = field(&mut desk.w, &costs, "Paid from", FieldKind::Link);
    set_field_link(&mut desk.w, &costs, &paid, &salaries);
    let owned = desk.w.rows(&costs, &all()).unwrap().rows[0].id.clone();
    set_cell(
        &mut desk.w,
        &costs,
        &owned,
        &paid,
        Cell::Links(vec![secret]),
    );

    let export = |desk: &mut Desk| {
        let args = json!({"table": "Costs"});
        desk.w.cli(desk.agent.clone(), "table export", args)
    };
    let (whole, _) = export(&mut desk).unwrap();
    assert!(whole["text"].as_str().unwrap().contains("Board"));
    assert_eq!(whole["rows"], 2);

    desk.narrow(&[&costs], EDIT);
    let (told, _) = export(&mut desk).unwrap();
    assert_eq!(told["hidden"], json!(["Paid from"]));
    let text = told["text"].as_str().unwrap();
    assert!(text.contains("Rent") && !text.contains("Board") && !text.contains("Paid"));

    let name = desk.name();
    let file = format!("{name},Paid from\nRent,Nobody\n");
    let files = [("a.csv", file.as_str())];
    for dry in [true, false] {
        let args = json!({"into": "Costs", "dry-run": dry});
        let failure = desk.import(&files, args).unwrap_err();
        assert_eq!(failure.code, "denied");
    }
    let args = json!({"into": "Salaries", "dry-run": true});
    assert_eq!(desk.import(&files, args).unwrap_err().code, "not_found");

    desk.narrow(&[&costs], READ);
    let file = format!("{name},Amount\nRent,1\n");
    let files = [("a.csv", file.as_str())];
    let failure = desk.import(&files, json!({"into": "Costs"})).unwrap_err();
    assert_eq!(failure.code, "denied");

    desk.narrow(&[&costs], SUGGEST);
    let told = desk.import(&files, json!({"into": "Costs"})).unwrap();
    assert!(told["proposal"].is_string());
    assert_eq!(desk.rows("Costs")[0]["Amount"], 950.0);
    let told = told_in_proposals(&mut desk.w, &desk.agent);
    assert!(told.contains("“Costs”: 1 row changed"), "{told}");
    let long: String = (0..9_000).map(|at| format!("Item {at},{at}\n")).collect();
    let long = format!("{name},Amount\n{long}");
    let refused = desk.import(&[("long.csv", &long)], json!({"into": "Costs"}));
    assert_eq!(refused.unwrap_err().code, "limit");
    assert_eq!(desk.w.proposals().unwrap().len(), 1);
}

#[test]
fn matching_uses_the_mapped_column() {
    let mut d = desk();
    let name = d.name();
    let args = json!({"into": "Costs", "same": name, "map": [format!("Item={name}")]});
    d.import(&[("May.csv", "Item,Amount\nRent,980\n")], args)
        .unwrap();
    let rows = d.rows("Costs");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["Amount"], 980.0);
}

#[test]
fn a_waiting_import_can_create_its_own_select_column() {
    for into in [false, true] {
        let mut d = desk();
        let area = d.w.areas().unwrap()[0].id.clone();
        d.allow(vec![grant(Target::Area(area), SUGGEST)]);
        let csv = format!(
            "{},Phase\nA,Todo\nB,Done\nC,Todo\nD,Done\nE,Todo\nF,Done\n",
            d.name()
        );
        let args = if into {
            json!({"into":"Costs","add-all":true})
        } else {
            json!({})
        };
        let told = d.import(&[("May.csv", &csv)], args).unwrap();
        assert_eq!(told["files"][0]["columns"][1]["kind"], "select");
        let id = d.w.proposals().unwrap().remove(0).id;
        field(&mut d.w, &d.costs, "Note", FieldKind::Text);
        d.w = Workspace::open(d.w.into_store()).unwrap();
        d.w.approve(&owner(), &liquid_core::Permission::Owner, &id)
            .unwrap();
        let rows = d.rows(if into { "Costs" } else { "May" });
        assert_eq!(rows.last().unwrap()["Phase"], "Done");
    }
}

#[test]
fn a_waiting_import_only_needs_the_names_it_adds() {
    for (existing, collision) in [(false, true), (true, true), (true, false)] {
        let mut d = desk();
        let phase = existing.then(|| field(&mut d.w, &d.costs, "Phase", FieldKind::Select));
        d.narrow(&[&d.costs.clone()], SUGGEST);
        let csv = format!("{},Phase\nRent,Todo\n", d.name());
        d.import(&[("May.csv", &csv)], json!({"into":"Costs"}))
            .unwrap();
        let id = d.w.proposals().unwrap().remove(0).id;
        if let Some(phase) = phase {
            option(
                &mut d.w,
                &d.costs,
                &phase,
                if collision { "Todo" } else { "Done" },
            );
        } else {
            field(&mut d.w, &d.costs, "Phase", FieldKind::Text);
        }
        d.w = Workspace::open(d.w.into_store()).unwrap();
        let result = d.w.approve(&owner(), &liquid_core::Permission::Owner, &id);
        if collision {
            assert!(matches!(result, Err(liquid_core::Error::Refused(_))));
            assert!(d.rows("Costs")[0]["Phase"].is_null());
        } else {
            result.unwrap();
            assert_eq!(d.rows("Costs")[0]["Phase"], "Todo");
        }
    }
}
