#![allow(clippy::unwrap_used)]

mod common;

use common::desk::{Desk, text};
use common::*;
use liquid_core::{
    ActionId, BlockId, Cell, Created, FieldChange, FieldId, FieldKind, FieldMark, Mutation,
    NewOption, NumberFormat, OptionId, Place, Reverted, RowChange, RowId, SectionEdit, Shown,
    TableChange, WorkedOn,
};

fn shaped(field: &FieldId, name: &str, kind: FieldKind) -> FieldChange {
    FieldChange {
        field: field.clone(),
        added: true,
        name: name.into(),
        kind,
        several: false,
        format: NumberFormat::default(),
        link: None,
        formula: String::new(),
        found: true,
    }
}

struct Pasted {
    action: ActionId,
    share: FieldId,
    paid: OptionId,
    row: RowId,
}

fn pasted(desk: &mut Desk, state: &FieldId) -> Pasted {
    let share = FieldId::new().unwrap();
    let paid = OptionId::new().unwrap();
    let row = RowId::new().unwrap();
    let cells = |name: &str, share_of: f64| {
        vec![
            (desk.name.clone(), text(name)),
            (state.clone(), Cell::Select(paid.clone())),
            (share.clone(), Cell::Number(share_of)),
        ]
    };
    let change = TableChange {
        fields: vec![shaped(&share, "Share", FieldKind::Number)],
        options: vec![NewOption {
            field: state.clone(),
            option: paid.clone(),
            name: "Paid".into(),
            color: 1,
        }],
        rows: vec![
            RowChange::of(desk.rows[0].clone(), cells("Kit", 1.)),
            RowChange::of(desk.rows[1].clone(), cells("Prices", 2.)),
            RowChange::new(row.clone(), cells("Gamma", 3.)),
        ],
        ..TableChange::of(desk.table.clone())
    };
    let tables = vec![change];
    let (action, _) = desk.act(Mutation::ChangeTables { tables });
    Pasted {
        action,
        share,
        paid,
        row,
    }
}

fn state_of(desk: &mut Desk) -> FieldId {
    field(&mut desk.w, &desk.table.clone(), "State", FieldKind::Select)
}

#[test]
fn a_paste_is_one_change_to_review_that_marks_all_it_wrote() {
    let mut desk = Desk::new();
    let state = state_of(&mut desk);
    let Pasted {
        action,
        share,
        paid,
        row,
    } = pasted(&mut desk, &state);
    assert_eq!(desk.pending(), std::slice::from_ref(&action));
    let marks = desk.w.review_marks(&desk.page).unwrap();
    let added = |field: &FieldId, option: Option<&OptionId>| FieldMark {
        table: desk.table.clone(),
        field: field.clone(),
        option: option.cloned(),
        action: action.clone(),
        added: true,
        renamed_from: None,
    };
    let mut fields = marks.fields;
    fields.sort_by_key(|mark| mark.option.is_some());
    assert_eq!(fields, [added(&share, None), added(&state, Some(&paid))]);
    let rows = [(desk.table.clone(), row, action.clone())];
    assert_eq!(marks.rows, rows);
    let mut cells: Vec<_> = marks.cells.into_iter().map(|it| (it.1, it.2)).collect();
    let mut wanted: Vec<_> = desk.rows[..2]
        .iter()
        .flat_map(|row| [&desk.name, &state, &share].map(|field| (row.clone(), field.clone())))
        .collect();
    cells.sort();
    wanted.sort();
    assert_eq!(cells, wanted);

    assert_eq!(desk.work(&action), None);
    desk.w.revert(&owner(), &[action]).unwrap();
    assert_eq!(desk.fields(), ["Name", "State"]);
    let names = ["Press kit", "Pricing", "Beta"].map(text);
    assert_eq!(desk.cells(&desk.name.clone()), names);
    assert_eq!(desk.cells(&state), [Cell::Empty, Cell::Empty, Cell::Empty]);
    assert_eq!(desk.pending(), []);
}

#[test]
fn what_people_did_in_a_paste_is_told_and_left() {
    let mut desk = Desk::new();
    let state = state_of(&mut desk);
    let made = pasted(&mut desk, &state);
    let name = desk.name.clone();
    desk.person(desk.set(0, &name, text("Press pack")));
    desk.person(desk.set(2, &made.share, Cell::Number(9.)));
    desk.person(desk.set(2, &state, Cell::Select(made.paid.clone())));
    let ids = [made.action];
    let taken = desk.w.work_reverted_with(&ids).unwrap().unwrap();
    let mut told: Vec<_> = taken
        .work
        .iter()
        .map(|work| (format!("{:?}", work.on), work.name.as_str(), work.values))
        .collect();
    told.sort();
    let wanted = [("Field", "Share", 1), ("Option", "Paid", 1)];
    assert_eq!(
        told,
        wanted.map(|(on, name, values)| (on.to_owned(), name, values))
    );
    let refused = desk.w.revert_told(&owner(), &ids, None).unwrap();
    assert!(matches!(refused, Reverted::Asks(_)));
    let done = desk.w.revert(&owner(), &ids).unwrap();
    assert_eq!(done.left.cells, 1);
    let names = ["Press pack", "Pricing", "Beta"].map(text);
    assert_eq!(desk.cells(&name), names);
    assert_eq!(desk.fields(), ["Name", "State"]);
}

#[test]
fn a_kind_a_paste_turned_comes_back_with_every_value() {
    let mut desk = Desk::new();
    let code = FieldId::new().unwrap();
    let held = ["12", "7", "x"].map(text);
    let rows = |cells: &[Cell]| -> Vec<RowChange> {
        let rows = desk.rows.iter().zip(cells);
        rows.map(|(row, cell)| RowChange::of(row.clone(), vec![(code.clone(), cell.clone())]))
            .collect()
    };
    let change = |fields: Vec<FieldChange>, cells: &[Cell]| TableChange {
        fields,
        rows: rows(cells),
        ..TableChange::of(desk.table.clone())
    };
    let made = change(vec![shaped(&code, "Code", FieldKind::Text)], &held);
    let turned = FieldChange {
        added: false,
        ..shaped(&code, "Code", FieldKind::Number)
    };
    let numbers = [Cell::Number(12.), Cell::Number(7.), Cell::Number(0.)];
    let turned = change(vec![turned], &numbers);
    desk.person(Mutation::ChangeTables { tables: vec![made] });
    let tables = vec![turned];
    let (action, waits) = desk.act(Mutation::ChangeTables { tables });
    let action = match waits {
        Some(Created::Proposal(id)) => {
            let waiting = desk.w.proposals().unwrap().remove(0);
            assert_eq!(waiting.id, id);
            let loss = desk.w.proposed_loss(&waiting).unwrap().unwrap();
            let by = liquid_core::Permission::Owner;
            let done = desk.w.approve_told(&owner(), &by, &id, Some(&loss.mark));
            done.unwrap().action
        }
        _ => action,
    };
    assert_eq!(desk.cells(&code), numbers);
    assert_eq!(desk.work(&action), None);
    desk.person(desk.set(1, &code, Cell::Number(8.)));
    assert_eq!(desk.work(&action).unwrap().work[0].on, WorkedOn::Kind);
    desk.w.undo(&owner()).unwrap().unwrap();
    desk.w.revert(&owner(), &[action]).unwrap();
    assert_eq!(desk.cells(&code), held);
}

#[test]
fn a_pasted_table_goes_with_its_revert_unless_a_person_worked_in_it() {
    let mut desk = Desk::new();
    let pasted = |desk: &mut Desk| -> (ActionId, BlockId) {
        let fields = [FieldId::new().unwrap(), FieldId::new().unwrap()];
        let first = FieldChange {
            added: false,
            ..shaped(&fields[0], "Customer", FieldKind::Text)
        };
        let cells = vec![
            (fields[0].clone(), text("Aster")),
            (fields[1].clone(), Cell::Number(4.)),
        ];
        let change = TableChange {
            fields: vec![first, shaped(&fields[1], "Sum", FieldKind::Number)],
            rows: vec![RowChange::new(RowId::new().unwrap(), cells)],
            ..TableChange::of(BlockId::new().unwrap())
        };
        let table = change.table.clone();
        let paste = Mutation::PasteTable {
            page: desk.page.clone(),
            after: None,
            name: "Orders".into(),
            change,
            id: None,
        };
        (desk.act(paste).0, table)
    };
    let (plain, table) = pasted(&mut desk);
    let blocks = [(table.clone(), plain.clone())];
    assert_eq!(desk.w.review_marks(&desk.page).unwrap().blocks, blocks);
    assert_eq!(desk.work(&plain), None);
    desk.w.revert(&owner(), &[plain]).unwrap();
    assert!(desk.w.tables().unwrap().iter().all(|it| it.id != table));

    let (worked, table) = pasted(&mut desk);
    desk.person(Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    });
    let taken = desk.work(&worked).unwrap();
    let told = (taken.work[0].on, taken.work[0].name.as_str());
    assert_eq!(told, (WorkedOn::Table, "Orders"));
}

#[test]
fn a_result_written_by_itself_is_no_change_to_review_and_no_work() {
    let mut desk = Desk::new();
    let folder = Folder::new("agent-paste-ledger");
    let path = folder.0.join("ledger.csv");
    let spend = |sum: &str| std::fs::write(&path, format!("Date,Sum\n2026-10-24,{sum}\n")).unwrap();
    spend("900");
    let area = area(&mut desk.w, "Finance");
    let added = desk
        .w
        .add_source(&owner(), &area, None, path.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let Shown::Table(read) = desk.w.source_file(&source, "").unwrap().shown else {
        panic!("a table")
    };
    let formula = format!("SUM({{{source}.{}}})", read.columns[1].id);
    let value = |page, block| Mutation::EditSection {
        page,
        block,
        edits: vec![SectionEdit::Value {
            at: 1,
            formula: formula.clone(),
        }],
    };
    let page = desk.page.clone();
    let (own, view) = section(&mut desk.w, &page, None, " spent");
    desk.person(value(page.clone(), own.clone()));
    let Some(Created::Block { block: theirs, .. }) = desk
        .act(Mutation::AddSection {
            page: page.clone(),
            after: Some(view),
            text: " in all".into(),
            id: None,
        })
        .1
    else {
        panic!("a section")
    };
    let (valued, _) = desk.act(value(page.clone(), theirs.clone()));
    let pending = desk.pending();
    let marks = desk.w.review_marks(&page).unwrap();
    let shown =
        |desk: &mut Desk, block: &BlockId| paragraphs(&mut desk.w, &page, block).unwrap().concat();
    spend("750");
    desk.w.source_changed(&source).unwrap();
    assert_eq!(shown(&mut desk, &own), "750 spent");
    assert_eq!(shown(&mut desk, &theirs), "750 in all");
    assert_eq!(desk.pending(), pending);
    assert_eq!(desk.w.review_marks(&page).unwrap(), marks);
    assert_eq!(desk.work(&valued), None);
    desk.w.revert(&owner(), &[valued]).unwrap();
    assert_eq!(shown(&mut desk, &theirs), " in all");
    assert_eq!(shown(&mut desk, &own), "750 spent");
}
