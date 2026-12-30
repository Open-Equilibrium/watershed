use liquid_core::FieldKind;

use super::space::{Space, mutation, query, written};
use crate::api::database::BridgeCellKind;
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
    let second = space.row(&table);
    space.fill(
        &table,
        &second,
        &name,
        written(BridgeCellKind::Text, "old-7"),
    );

    let offer = |table: &str, prefix: Option<&str>| {
        let asked = crate::api::workspace::BridgeQuery {
            search: prefix.map(str::to_owned),
            ..query!(IdOffer, block = table)
        };
        space.find(asked).id_offer.unwrap()
    };
    let first = offer(&table, None);
    assert_eq!((first.prefix.as_str(), first.numbered), ("REQ", false));
    assert_eq!(
        (first.column, first.from_column, first.new_numbers),
        (None, 0, 2)
    );
    let keys = space.table("Keys");
    let key = space
        .find(query!(Database, block = &keys))
        .database
        .unwrap();
    let key = key.fields[0].id.clone();
    for text in ["KEY-4", "KEY-5"] {
        let row = space.row(&keys);
        space.fill(&keys, &row, &key, written(BridgeCellKind::Text, text));
    }
    let keyed = offer(&keys, Some("bug"));
    assert_eq!((keyed.prefix.as_str(), keyed.column), ("BUG", Some(key)));
    assert_eq!((keyed.from_column, keyed.new_numbers), (2, 0));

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
        (id.clone(), FieldKind::Id, "APP")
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

    assert!(offer(&table, None).numbered);

    let rows = space.find(query!(Rows, block = &table)).rows;
    let named = |hits: Vec<crate::api::workspace::BridgeHit>| -> Vec<(String, String)> {
        let rows = hits.into_iter().filter(|hit| hit.found == BridgeFound::Row);
        rows.map(|hit| (hit.row_page.unwrap().row, hit.shown_id.unwrap()))
            .collect()
    };
    for (asked, at) in [("app 1", 0), ("REQ-1", 0), ("app2", 1)] {
        let wanted = [(rows[at].id.clone(), format!("APP-{}", at + 1))];
        let text = format!("We wait for {asked}");
        let ending = space.find(query!(IdAtEnd, search = text.as_str()));
        assert_eq!(ending.text.as_deref(), Some(asked));
        let titles: Vec<_> = ending
            .hits
            .iter()
            .map(|hit| hit.row_page.as_ref().unwrap().title.clone())
            .collect();
        assert_eq!(titles, [["Quotes", "old-7"][at]]);
        assert_eq!(named(ending.hits), wanted);
        let found = space.find(query!(Search, search = asked)).hits;
        assert_eq!(named(found), wanted);
    }
    let none = space.find(query!(IdAtEnd, search = "We wait for APP-3"));
    assert_eq!((none.text.as_deref(), none.hits.len()), (Some("APP-3"), 0));
    let none = space.find(query!(Search, search = "APP-3")).hits;
    assert_eq!(named(none), []);
}
