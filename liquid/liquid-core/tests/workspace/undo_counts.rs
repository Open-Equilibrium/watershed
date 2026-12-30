use liquid_core::ActionId;
use liquid_core::{BlockId, Cell, FieldId, FieldKind, Left, Mutation, RowId, SectionEdit};

use crate::common::*;
use crate::workspace::undo_steps::{Guest, NOTHING};

fn first_field(w: &mut Workspace, table: &BlockId) -> FieldId {
    w.database(table).unwrap().unwrap().fields[0].id.clone()
}

fn fills(g: &mut Guest, table: &BlockId, row: &RowId, field: &FieldId, value: Cell) {
    g.adds(cell_change(table, row, field, value));
}

fn hides(hidden: usize) -> Left {
    Left { hidden, ..NOTHING }
}

#[test]
fn undoing_a_field_counts_the_values_others_wrote_in_it() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let rows = [(); 3].map(|()| row(&mut g.w, &costs));
    let amount = field(&mut g.w, &costs, "Amount", FieldKind::Text);
    for row in &rows {
        fills(&mut g, &costs, row, &amount, Cell::Text("900".into()));
    }
    for hidden in [3, 0] {
        assert_eq!(g.undone(), hides(hidden));
        assert_eq!(g.redone(), NOTHING);
        let shown = g.w.rows(&costs, &all()).unwrap().rows;
        assert!(shown.iter().all(|row| row.cells.len() == 1));
    }
}

#[test]
fn undoing_an_option_counts_the_rows_others_gave_it() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let rows = [(); 3].map(|()| row(&mut g.w, &costs));
    let state = field(&mut g.w, &costs, "State", FieldKind::Select);
    let open = option(&mut g.w, &costs, &state, "Open");
    let paid = option(&mut g.w, &costs, &state, "Paid");
    for (row, option) in rows.iter().zip([&open, &paid, &paid]) {
        fills(&mut g, &costs, row, &state, Cell::Select(option.clone()));
    }
    assert_eq!(g.undone(), hides(2));
    assert_eq!(g.redone(), NOTHING);
    g.undone();
    assert_eq!(g.undone(), hides(1));
}

#[test]
fn only_values_others_wrote_and_that_stay_hidden_are_counted() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let name = first_field(&mut g.w, &costs);
    let hotel = || Cell::Text("Hotel".into());
    for row in [(); 2].map(|()| row(&mut g.w, &costs)) {
        fills(&mut g, &costs, &row, &name, hotel());
    }
    let filled = g.w.history(None, 2).unwrap().into_iter();
    let filled: Vec<ActionId> = filled.map(|action| action.id).collect();
    assert_eq!(g.w.revert(&owner(), &filled).unwrap().left, NOTHING);
    let added = row(&mut g.w, &costs);
    fills(&mut g, &costs, &added, &name, hotel());
    assert_eq!(g.undone(), hides(1));
}

#[test]
fn the_count_of_rewritten_words_does_not_depend_on_their_order() {
    for words in [["Milan", "Paris"], ["Paris", "Milan"]] {
        let (mut g, _, trip) = Guest::new();
        let (block, _) = section(&mut g.w, &trip, None, "First  and later . Bye");
        let insert = |at, insert: &str| SectionEdit::Splice {
            at,
            delete: 0,
            insert: insert.into(),
        };
        let edits = Mutation::EditSection {
            page: trip.clone(),
            block: block.clone(),
            edits: vec![insert(23, " soon"), insert(18, "Paris"), insert(7, "Milan")],
        };
        apply(&mut g.w, edits).unwrap();
        let text = texts(&mut g.w, &trip).concat().concat();
        let place = |word: &str| text.find(word).unwrap() + 1;
        g.adds(splice(&trip, &block, place(words[1]), 5, "Porto"));
        g.adds(splice(&trip, &block, place(words[0]) + 3, 2, "us"));
        assert_eq!(g.undone().texts, 1, "{words:?}");
    }
}
