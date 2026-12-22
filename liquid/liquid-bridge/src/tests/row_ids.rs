use super::space::{Space, mutation, query, written};
use crate::api::database::{BridgeCellKind, BridgeFieldKind};
use crate::api::workspace::BridgeFound;

#[test]
fn ids_reach_the_app_and_lead_back_to_their_row() {
    let space = Space::new("row-ids");
    let table = space.table("Requests");
    let fields = || {
        space
            .find(query!(Database, block = &table))
            .database
            .unwrap()
            .fields
    };
    let name = fields().remove(0).id;
    let row = space.row(&table);
    space.fill(&table, &row, &name, written(BridgeCellKind::Text, "Quotes"));

    let numbered =
        |prefix: &str| mutation!(AddIdField, block = &table, text = "ID", prefix = prefix);
    let refusal = space.apply(numbered("1")).unwrap_err();
    assert!(refusal.contains("starts with a letter"), "{refusal}");
    let id = space.make(numbered("req")).field.unwrap();
    space.make(mutation!(
        SetPrefix,
        block = &table,
        field = &id,
        prefix = "APP"
    ));
    let first = fields().remove(0);
    assert_eq!(
        (first.id, first.kind, first.prefix.as_str()),
        (id.clone(), BridgeFieldKind::Id, "APP")
    );

    let shown = space.find(query!(Rows, block = &table)).rows.remove(0);
    let cell = shown
        .cells
        .into_iter()
        .find(|cell| cell.field == id)
        .unwrap()
        .value;
    assert_eq!((cell.kind, cell.number), (BridgeCellKind::Id, 1.0));
    assert_eq!((cell.text.as_deref(), cell.shared), (Some("APP-1"), false));
    let typed = mutation!(
        SetCell,
        block = &table,
        row = &row,
        field = &id,
        cell = cell
    );
    space.apply(typed).unwrap_err();

    for asked in ["app 1", "REQ-1"] {
        let hits = space.find(query!(RowsWithId, search = asked)).hits;
        assert_eq!(hits.len(), 1, "{asked}");
        assert_eq!(hits[0].shown_id.as_deref(), Some("APP-1"));
        assert_eq!(hits[0].row_page.as_ref().unwrap().title, "Quotes");
        let hits = space.find(query!(Search, search = asked)).hits;
        assert!(hits.iter().any(|hit| {
            hit.found == BridgeFound::Row && hit.shown_id.as_deref() == Some("APP-1")
        }));
    }
}
