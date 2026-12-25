use liquid_core::{BlockId, Cell, FieldId, Mutation, RowId, SectionEdit};

use super::space::{Space, mutation, number};
use crate::api::database::{BridgeCellKind, BridgeFieldKind};
use crate::api::history::BridgeActorKind;
use crate::api::versions::{BridgeEarlierKind, BridgeVersionChange as Change};

#[test]
fn a_version_tells_what_its_author_changed() {
    let space = Space::new("version-changes");
    let (page, block) = (&space.page, &space.block);
    let table = space.table("Budget");
    let amount = space.field(&table, "Amount", BridgeFieldKind::Number);
    let row = space.row(&table);
    space.fill(&table, &row, &amount, number(100.0));
    space.make(mutation!(
        AddTableView,
        page = page,
        after = &space.view,
        block = &table,
        text = ""
    ));
    let first = space.versions(page).remove(0).after;
    let alone = space.version_changes(page.clone(), first.clone()).unwrap();
    assert!(alone.before.is_none() && !alone.deleted && alone.parts.is_empty());

    space.as_scribe(Mutation::EditSection {
        page: space.page_id(),
        block: BlockId::parse(block).unwrap(),
        edits: vec![SectionEdit::Splice {
            at: 1,
            delete: 4,
            insert: "Six".into(),
        }],
    });
    space.as_scribe(Mutation::SetCell {
        block: BlockId::parse(&table).unwrap(),
        row: RowId::parse(&row).unwrap(),
        field: FieldId::parse(&amount).unwrap(),
        value: Cell::Number(250.0),
    });
    let to = space.versions(page).remove(0).after;
    let changes = space.version_changes(page.clone(), to.clone()).unwrap();
    let before = changes.before.unwrap();
    assert_eq!(before.after, first);
    assert_eq!(before.actor.kind, BridgeActorKind::Person);
    let [text, budget] = &changes.parts[..] else {
        panic!("a text and a Table: {:?}", changes.parts)
    };
    let pieces = &text.paragraph.as_ref().unwrap().pieces;
    let pieces: Vec<_> = pieces
        .iter()
        .map(|piece| (piece.change, piece.text.as_str()))
        .collect();
    assert_eq!(
        pieces,
        [
            (Change::Removed, "Five"),
            (Change::Added, "Six"),
            (Change::Same, " days")
        ]
    );
    let shown = budget.block.as_ref().unwrap();
    assert_eq!(
        (budget.change, shown.name.as_str()),
        (Change::Changed, "Budget")
    );
    let shown = shown.table.as_ref().unwrap();
    let rows = space.version_rows(page.clone(), to, table.clone()).unwrap();
    assert_eq!((&rows, shown.more), (&shown.rows, 0));
    let cell = &rows[0].cells[0];
    assert_eq!(cell.field.name, "Amount");
    assert_eq!(
        (cell.before.cell.number, cell.after.cell.number),
        (100.0, 250.0)
    );
    assert_eq!(cell.after.cell.kind, BridgeCellKind::Number);

    let result = |formula: String| {
        let result = space.earlier_result(page.clone(), first.clone(), formula);
        result.unwrap()
    };
    let sum = result(format!("SUM({{{table}.{amount}}})"));
    assert_eq!(
        (sum.kind, sum.text.as_str()),
        (BridgeEarlierKind::Shown, "100")
    );
    space.make(mutation!(DeleteTable, block = &table));
    let gone = result(format!("SUM({{{table}.{amount}}})"));
    assert_eq!(gone.kind, BridgeEarlierKind::Deleted);
}
