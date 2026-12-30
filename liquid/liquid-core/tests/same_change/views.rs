use super::*;
use liquid_core::{Layout, TabSetup};
use serde_json::{Value, json};

pub fn views(repeated: &mut Repeated) {
    let Things {
        mut w,
        page,
        shown,
        below,
        table,
        projects,
        view,
        tab,
        joined,
        title,
        status,
        options,
        theirs,
        number,
        date,
        rows,
        ..
    } = Things::new();
    let their = common::option(&mut w, &projects, &theirs, "Waiting");
    let on = |kind: &str, view: &ViewId, more: Value| {
        change_of(kind, json!({ "page": page, "view": view }), more)
    };
    let of_tab = |kind: &str, mut more: Value| {
        more["tab"] = json!(tab);
        on(kind, &view, more)
    };
    let in_joined = |kind: &str, more: Value| on(kind, &joined, more);
    let new_tab = |after: Option<&TabId>| {
        let setup = TabSetup::of(Layout::Table);
        on("AddTab", &view, json!({ "after": after, "setup": setup }))
    };
    let Created::Tab(last) = created(&mut w, new_tab(Some(&tab))) else {
        panic!("a Tab")
    };
    let chosen = |at: usize| json!({ "Select": options[at % 2] });
    let even = |at: usize| at.is_multiple_of(2);
    let turns = vec![
        same("the same View renamed", |at| {
            on(
                "RenameView",
                &view,
                json!({ "title": format!("View {at}") }),
            )
        }),
        same("the same Block moved", |at| {
            let after = one_of(at, [Some(&below), None]);
            change(
                "MoveViews",
                json!({ "page": page, "first": shown, "last": shown, "after": after }),
            )
        }),
        pair(
            "a Tab added and removed",
            || new_tab(None),
            |tab| on("RemoveTab", &view, json!({ "tab": tab })),
        ),
        same("the same Tab renamed", |at| {
            of_tab("RenameTab", json!({ "name": format!("Tab {at}") }))
        }),
        same("the same Tab changed at once", |at| {
            let layout = one_of(at, ["Board", "Table"]);
            let group = one_of(at, [Some(&status), None]);
            let change = json!({ "name": format!("Tab {at}"), "layout": layout, "group": group });
            of_tab("SetTab", json!({ "change": change }))
        }),
        same("the same Tab laid out", |at| {
            of_tab(
                "SetTabLayout",
                json!({ "layout": one_of(at, ["Board", "Table"]) }),
            )
        }),
        same("the same Tab grouped", |at| {
            of_tab(
                "SetTabGroup",
                json!({ "group": one_of(at, [Some(&status), None]) }),
            )
        }),
        same("the same Tab grouped twice", |at| {
            of_tab(
                "SetTabSubGroup",
                json!({ "group": one_of(at, [Some(&date), None]) }),
            )
        }),
        same("the same Tab by week", |at| {
            of_tab(
                "SetTabGroupUnit",
                json!({ "unit": one_of(at, ["Week", "Month"]) }),
            )
        }),
        same("the same Tab showing a week", |at| {
            of_tab("SetTabWeek", json!({ "week": even(at) }))
        }),
        same("the same Fields on cards", |at| {
            of_tab(
                "SetTabCards",
                json!({ "cards": one_of(at, [Some([&number]), None]) }),
            )
        }),
        same("the same day of a Tab", |at| {
            of_tab(
                "SetTabDate",
                json!({ "date": one_of(at, [Some(&date), None]) }),
            )
        }),
        same("the same Tab sorted", |at| {
            of_tab(
                "SetTabSort",
                json!({ "sorts": [{ "field": number, "descending": even(at) }] }),
            )
        }),
        same("the same Tab filtered", |at| {
            let above = json!({ "Above": { "Number": at as f64 } });
            of_tab(
                "SetTabFilter",
                json!({ "filters": [{ "field": number, "matches": above }] }),
            )
        }),
        same("the same total of a Tab", |at| {
            of_tab(
                "SetTabTotal",
                json!({ "field": number, "total": one_of(at, ["Sum", "Max"]) }),
            )
        }),
        same("the same group folded", |at| {
            of_tab("SetTabFolded", json!({ "folded": [chosen(at)] }))
        }),
        same("the same inner group folded", |at| {
            of_tab("SetTabSubFolded", json!({ "folded": [chosen(at)] }))
        }),
        same("the same limit of a group", |at| {
            let limit = json!({ "field": status, "value": chosen(0), "rows": at % 5 + 1 });
            of_tab("SetTabLimit", limit)
        }),
        same("the same empty groups shown", |at| {
            of_tab(
                "SetTabEmptyGroups",
                json!({ "field": status, "shown": even(at) }),
            )
        }),
        same("the same group hidden", |at| {
            let hidden = json!({ "field": status, "value": chosen(0), "hidden": even(at) });
            of_tab("SetTabHidden", hidden)
        }),
        same("the same Table shown elsewhere", |at| {
            let tables = one_of(at, [[&projects, &table], [&table, &projects]]);
            in_joined("SetViewTables", json!({ "tables": tables }))
        }),
        same("the same column named", |at| {
            in_joined(
                "NameColumn",
                json!({ "column": title, "name": format!("Name {at}") }),
            )
        }),
        same("the same column shown and not", |at| {
            in_joined(
                "ShowColumn",
                json!({ "column": number, "shown": !even(at) }),
            )
        }),
        same("the same values ordered", |at| {
            let values = [&options[(at + 1) % 2], &options[at % 2]];
            in_joined("OrderValues", json!({ "column": status, "values": values }))
        }),
        same("the same Tab moved", |at| {
            of_tab(
                "MoveTab",
                json!({ "after": one_of(at, [Some(&last), None]) }),
            )
        }),
        same("the same Field in a column and apart", |at| {
            let column = one_of(at, [None, Some(&status)]);
            in_joined(
                "JoinField",
                json!({ "table": projects, "field": theirs, "column": column }),
            )
        }),
        same("the same option with another value", |at| {
            let value = &options[at % 2];
            in_joined(
                "JoinValue",
                json!({ "table": projects, "option": their, "value": value }),
            )
        }),
        same("the same row moved in a View", |at| {
            let place = one_of(at, ["Last", "First"]);
            in_joined(
                "MoveViewRow",
                json!({ "block": table, "row": rows[0], "place": place }),
            )
        }),
        same("the same View of another Table", |at| {
            on(
                "SetViewTable",
                &view,
                json!({ "table": one_of(at, [&projects, &table]) }),
            )
        }),
    ];
    repeated.all(w, turns);
}
