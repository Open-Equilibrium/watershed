use super::space::{Space, mutation, query, written};
use crate::api::database::{BridgeCellKind, BridgeFieldCell, BridgeFieldKind, BridgeRow};
use crate::api::joined::BridgeColumnMember;
use crate::api::workspace::{BridgeDependentKind, BridgeResource, BridgeResourceKind};

struct Sheet {
    table: String,
    title: String,
    status: String,
    backlog: String,
    row: String,
}

fn sheet(space: &Space, name: &str, first: &str) -> Sheet {
    let table = space.table(name);
    let database = space.find(query!(Database, block = &table)).database;
    let title = database.unwrap().fields[0].id.clone();
    let status = space.field(&table, "Status", BridgeFieldKind::Select);
    let backlog = mutation!(AddOption, block = &table, field = &status, text = "Backlog");
    let backlog = space.make(backlog).option.unwrap();
    let row = space.row(&table);
    space.fill(&table, &row, &title, written(BridgeCellKind::Text, first));
    space.fill(
        &table,
        &row,
        &status,
        written(BridgeCellKind::Select, &backlog),
    );
    Sheet {
        table,
        title,
        status,
        backlog,
        row,
    }
}

fn named(rows: &[BridgeRow]) -> Vec<(&str, &str)> {
    rows.iter()
        .map(|row| {
            let name = row.cells.iter().find_map(|cell| cell.value.text.as_deref());
            let texts = row
                .cells
                .iter()
                .find(|cell| cell.value.kind == BridgeCellKind::Text);
            (
                row.table.as_deref().unwrap(),
                texts.map_or(name.unwrap(), |cell| cell.value.text.as_deref().unwrap()),
            )
        })
        .collect()
}

#[test]
fn a_view_over_two_tables_reads_moves_and_adds_rows_of_both() {
    let space = Space::new("joined");
    let page = &space.page;
    let tickets = sheet(&space, "Tickets", "Login fails");
    let requests = sheet(&space, "Requests", "Refund");
    let view = mutation!(
        AddTableView,
        page = page,
        block = &tickets.table,
        text = "All"
    );
    let view = space.make(view).view.unwrap();
    let chosen = vec![tickets.table.clone(), requests.table.clone()];
    let told = query!(JoinedTables, page = page, view = &view, tables = chosen);
    let told = space.find(told).joined.unwrap();
    space.make(mutation!(
        SetViewTables,
        page = page,
        view = &view,
        tables = vec![tickets.table.clone(), requests.table.clone()]
    ));
    let shown = space.views().into_iter().find(|shown| shown.id == view);
    assert_eq!(
        shown.unwrap().tables,
        [tickets.table.clone(), requests.table.clone()]
    );
    let joined = space
        .find(query!(JoinedTables, page = page, view = &view))
        .joined
        .unwrap();
    assert_eq!(joined, told);
    let names: Vec<_> = joined.tables.iter().map(|table| &*table.name).collect();
    assert_eq!(names, ["Tickets", "Requests"]);
    assert_eq!(joined.tables[1].fields[1].id, requests.status);
    let status = &joined.columns[2];
    assert_eq!((&*status.field.name, status.members.len()), ("Status", 2));
    let backlog = status
        .values
        .iter()
        .find(|value| value.option == requests.backlog)
        .unwrap();
    assert_eq!(backlog.value, status.field.options[0].id);

    let own = &tickets.status;
    let column = |field: &str| {
        let asked = query!(JoinedTables, page = page, view = &view);
        let columns = space.find(asked).joined.unwrap().columns;
        let holds = |member: &BridgeColumnMember| member.field == field;
        let mut columns = columns.into_iter();
        columns
            .find(|column| column.members.iter().any(holds))
            .unwrap()
    };
    let shared = column(own).field.id;
    let join = |column: Option<&str>| {
        let mut join = mutation!(
            JoinField,
            page = page,
            view = &view,
            block = &requests.table,
            field = &requests.status
        );
        join.column = column.map(Into::into);
        space.make(join);
    };
    join(None);
    assert_ne!(column(&requests.status).field.id, shared);
    join(Some(&shared));
    assert_eq!(column(&requests.status).field.id, shared);
    let value = |option: &str| {
        let values = column(own).values;
        let mut values = values.into_iter();
        values.find(|value| value.option == option).unwrap().value
    };
    let before = value(&requests.backlog);
    space.make(mutation!(
        JoinValue,
        page = page,
        view = &view,
        block = &requests.table,
        option = &requests.backlog
    ));
    assert_ne!(value(&requests.backlog), before);
    space.make(mutation!(
        JoinValue,
        page = page,
        view = &view,
        block = &requests.table,
        option = &requests.backlog,
        value = &before
    ));
    assert_eq!(value(&requests.backlog), before);

    let conversion = query!(
        Conversion,
        block = &tickets.table,
        field = &tickets.title,
        field_kind = BridgeFieldKind::Number
    );
    let told = space.find(conversion).conversion.unwrap();
    assert_eq!((told.values, told.fitting), (1, 0));
    assert_eq!(told.kept, ["Login fails"]);

    let rows = || space.find(query!(Rows, page = page, view = &view)).rows;
    let both = [
        (&*tickets.table, "Login fails"),
        (&*requests.table, "Refund"),
    ];
    assert_eq!(named(&rows()), both);

    space.make(mutation!(
        MoveViewRow,
        page = page,
        view = &view,
        block = &requests.table,
        row = &requests.row
    ));
    let added = mutation!(
        AddViewRow,
        page = page,
        view = &view,
        block = &tickets.table,
        after = &requests.row,
        after_table = &requests.table,
        cells = vec![BridgeFieldCell {
            field: tickets.title.clone(),
            value: written(BridgeCellKind::Text, "Dark mode"),
        }]
    );
    assert!(space.make(added).row.is_some());
    assert_eq!(
        named(&rows()),
        [
            (&*requests.table, "Refund"),
            (&*tickets.table, "Dark mode"),
            (&*tickets.table, "Login fails"),
        ]
    );
    let dependents = space.find(query!(TableDependents, block = &requests.table));
    let kinds: Vec<_> = dependents
        .dependents
        .iter()
        .map(|dependent| (dependent.kind, &*dependent.name))
        .collect();
    assert_eq!(kinds, [(BridgeDependentKind::View, "All")]);
    let heard = space.hear(
        1,
        BridgeResource {
            kind: BridgeResourceKind::Table,
            area: None,
            page: None,
            block: Some(requests.table.clone()),
        },
    );
    let before = heard.lock().unwrap().len();
    space.fill(
        &requests.table,
        &requests.row,
        &requests.title,
        written(BridgeCellKind::Text, "Refund now"),
    );
    assert_eq!(heard.lock().unwrap().len(), before + 1);
    assert_eq!(named(&rows())[0].1, "Refund now");

    let waiting = mutation!(
        AddOption,
        block = &requests.table,
        field = &requests.status,
        text = "Waiting"
    );
    let waiting = space.make(waiting).option.unwrap();
    let printer = space.row(&requests.table);
    for (field, value) in [
        (
            &requests.title,
            written(BridgeCellKind::Text, "Printer jams"),
        ),
        (&requests.status, written(BridgeCellKind::Select, &waiting)),
    ] {
        space.fill(&requests.table, &printer, field, value);
    }
    let joined = query!(JoinedTables, page = page, view = &view);
    let status = &space.find(joined).joined.unwrap().columns[2];
    let shown_as = |option: &str| {
        let value = status.values.iter().find(|value| value.option == option);
        value.map(|value| value.value.as_str())
    };
    let offered: Vec<_> = status
        .field
        .options
        .iter()
        .filter(|option| option.name == "Waiting")
        .map(|option| Some(&*option.id))
        .collect();
    assert_eq!(offered, [shown_as(&waiting)]);
    let groups = query!(Groups, page = page, view = &view, field = &status.field.id);
    let groups = space.find(groups).groups;
    let told: Vec<_> = groups
        .iter()
        .map(|group| (group.value.text.as_deref(), named(&group.rows)))
        .collect();
    assert_eq!(
        told,
        [
            (None, vec![(&*tickets.table, "Dark mode")]),
            (
                shown_as(&tickets.backlog),
                vec![
                    (&*requests.table, "Refund now"),
                    (&*tickets.table, "Login fails"),
                ]
            ),
            (shown_as(&waiting), vec![(&*requests.table, "Printer jams")]),
        ]
    );
    assert_eq!(shown_as(&requests.backlog), shown_as(&tickets.backlog));
}
