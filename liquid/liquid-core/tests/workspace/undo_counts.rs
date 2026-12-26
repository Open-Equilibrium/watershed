use liquid_core::{
    BlockId, Cell, ChartSource, ChartValue, Document, FieldId, FieldKind, Left, Mutation, Place,
    RowId, SectionEdit,
};

use crate::common::*;
use crate::workspace::undo_steps::{Guest, NOTHING};

fn first_field(w: &mut Workspace, table: &BlockId) -> FieldId {
    w.database(table).unwrap().unwrap().fields[0].id.clone()
}

fn fills(g: &mut Guest, table: &BlockId, row: &RowId, field: &FieldId, value: Cell) {
    g.adds(Mutation::SetCell {
        block: table.clone(),
        row: row.clone(),
        field: field.clone(),
        value,
    });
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
fn a_value_others_wrote_in_a_row_without_a_page_is_counted_when_it_is_hidden() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let made = g.w.history(None, 1).unwrap()[0].id.clone();
    let name = first_field(&mut g.w, &costs);
    let hotel = row(&mut g.w, &costs);
    fills(&mut g, &costs, &hotel, &name, Cell::Text("Hotel".into()));
    assert_eq!(g.undone(), hides(1));
    assert_eq!(g.redone(), NOTHING);
    let left = g.w.revert(&owner(), &[made]).unwrap().left;
    assert_eq!(left, hides(1));
}

#[test]
fn what_a_revert_takes_back_is_not_counted_as_hidden_with_it() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let name = first_field(&mut g.w, &costs);
    let rows = [(); 2].map(|()| row(&mut g.w, &costs));
    for row in &rows {
        fills(&mut g, &costs, row, &name, Cell::Text("Hotel".into()));
    }
    let both: Vec<_> = g.w.history(None, 2).unwrap();
    let both: Vec<_> = both.into_iter().map(|action| action.id).collect();
    assert_eq!(g.w.revert(&owner(), &both).unwrap().left, NOTHING);
}

#[test]
fn the_count_of_rewritten_words_does_not_depend_on_their_order() {
    for (partly, wholly) in [(7, 18), (18, 7)] {
        let (mut g, _, trip) = Guest::new();
        let (block, _) = section(&mut g.w, &trip, None, "First  and later . Bye");
        let insert = |at, insert: &str| SectionEdit::Splice {
            at,
            delete: 0,
            insert: insert.into(),
        };
        let edits = vec![insert(23, " soon"), insert(18, "Paris"), insert(7, "Milan")];
        let page = trip.clone();
        apply(
            &mut g.w,
            Mutation::EditSection {
                page,
                block: block.clone(),
                edits,
            },
        )
        .unwrap();
        let text = texts(&mut g.w, &trip).concat().concat();
        assert_eq!(text, "First Milan and later Paris. Bye soon");
        let place = |text: &str, word: &str| text.find(word).unwrap() + 1;
        let words = if partly < wholly {
            ["Milan", "Paris"]
        } else {
            ["Paris", "Milan"]
        };
        let at = place(&text, words[1]);
        g.adds(splice(&trip, &block, at, 5, "Porto"));
        let at = place(&text, words[0]);
        g.adds(splice(&trip, &block, at + 3, 2, "us"));
        assert_eq!(g.undone().texts, 1, "{words:?}");
    }
}

#[test]
fn a_value_that_only_shows_a_change_elsewhere_is_no_change_by_others() {
    let (mut g, area, trip) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let from = ChartSource::Table(costs.clone());
    let chart = chart(&mut g.w, &trip, from, ChartValue::Count);
    let plan = page(&mut g.w, &area, "Plan");
    let made = g.w.history(None, 1).unwrap()[0].id.clone();
    let (sum, _) = section(&mut g.w, &plan, None, "Sum ");
    let value = SectionEdit::Value {
        at: 5,
        formula: format!("SUM({{{trip}.{chart}}})"),
    };
    let edit = Mutation::EditSection {
        page: plan.clone(),
        block: sum,
        edits: vec![value],
    };
    apply(&mut g.w, edit).unwrap();
    let add = Mutation::AddRow {
        block: costs,
        place: Place::Last,
        cells: Vec::new(),
    };
    g.adds(add);
    let row = g.w.history(None, 1).unwrap().remove(0);
    let refreshed = |(document, _): &(Document, _)| *document == Document::Page(plan.clone());
    assert!(row.changes.iter().any(refreshed));
    let left = g.w.revert(&owner(), &[made]).unwrap().left;
    assert_eq!(left, NOTHING);
}
