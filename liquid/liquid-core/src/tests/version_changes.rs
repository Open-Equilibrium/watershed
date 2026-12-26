use std::collections::BTreeMap;

use super::wander::{Dice, Wander};
use super::*;
use crate::clock::fixed;
use crate::{
    Cell, ChartKind, ChartSetup, ChartSource, ChartValue, EarlierResult, FieldId, Filter, Match,
    MovingDate, OptionId, PartChange, PartShown, Piece, PieceChange, RowChanged, RowId,
    SectionEdit, TextMark, TextStyle, VersionBefore, VersionChanges, VersionPart,
};

const START: i64 = 1_790_000_000;
const APART: i64 = 600;

struct Trip {
    w: Workspace<Flaky>,
    page: PageId,
    now: i64,
}

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

impl Trip {
    fn new() -> Self {
        fixed::set(START);
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        Self {
            w,
            page,
            now: START,
        }
    }

    fn later(&mut self) {
        self.now += APART;
        fixed::set(self.now);
    }

    fn text(&mut self, after: Option<&ViewId>, text: &str) -> (BlockId, ViewId) {
        let page = self.page.clone();
        add_text(&mut self.w, &page, after.cloned(), text)
    }

    fn edit(&mut self, block: &BlockId, edits: Vec<SectionEdit>) {
        let edit = Mutation::EditSection {
            page: self.page.clone(),
            block: block.clone(),
            edits,
        };
        apply(&mut self.w, edit).unwrap();
    }

    fn replace(&mut self, block: &BlockId, was: &str, now: &str) {
        let paragraphs = self.w.section(&self.page.clone(), block).unwrap().unwrap();
        let mut at = 0;
        for paragraph in paragraphs {
            let text: String = paragraph.runs.iter().map(|run| &*run.text).collect();
            if let Some(found) = text.find(was) {
                let within = text[..found].encode_utf16().count();
                let splice = SectionEdit::Splice {
                    at: at + 1 + within,
                    delete: was.encode_utf16().count(),
                    insert: now.into(),
                };
                return self.edit(block, vec![splice]);
            }
            at += 1 + text.encode_utf16().count();
        }
        panic!("{was} is not there");
    }

    fn table(&mut self, name: &str) -> (BlockId, FieldId) {
        let table = commands::table_on(&mut self.w, &self.page.clone(), name);
        let title = self.w.database(&table).unwrap().unwrap().fields[0]
            .id
            .clone();
        (table, title)
    }

    fn field(&mut self, table: &BlockId, name: &str, kind: FieldKind) -> FieldId {
        let add = Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        };
        let Created::Field(field) = created(&mut self.w, add) else {
            panic!("a field")
        };
        field
    }

    fn row(&mut self, table: &BlockId, cells: Vec<(FieldId, Cell)>) -> RowId {
        let add = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells,
        };
        let Created::Row(row) = created(&mut self.w, add) else {
            panic!("a row")
        };
        row
    }

    fn set(&mut self, table: &BlockId, row: &RowId, field: &FieldId, value: Cell) {
        let set = Mutation::SetCell {
            block: table.clone(),
            row: row.clone(),
            field: field.clone(),
            value,
        };
        apply(&mut self.w, set).unwrap();
    }

    fn newest(&mut self) -> ActionId {
        self.w.versions(&self.page).unwrap().remove(0).after
    }

    fn changes(&mut self) -> VersionChanges {
        let to = self.newest();
        self.w.version_changes(&self.page, &to).unwrap()
    }
}

fn signed(pieces: &[Piece]) -> String {
    let pieces = pieces.iter().map(|piece| match piece.change {
        PieceChange::Same => piece.text.clone(),
        PieceChange::Removed => format!("[-{}-]", piece.text),
        PieceChange::Added => format!("[+{}+]", piece.text),
    });
    pieces.collect()
}

fn told(part: &VersionPart) -> String {
    let shown = match &part.shown {
        PartShown::Paragraph(paragraph) => signed(&paragraph.pieces),
        PartShown::Block(block) => format!("{:?} {}", block.view.kind, block.name),
    };
    let mut told = match part.change {
        PartChange::Same => shown,
        change => format!("{change:?} {shown}"),
    };
    if let Some(moved) = &part.moved {
        let way = if moved.up { "up" } else { "down" };
        told = format!("Moved {way} from below {:?}: {told}", moved.below);
    }
    if part.joined {
        told = format!("… {told}");
    }
    if !part.notes.is_empty() {
        told = format!("{told} ({})", part.notes.join(" · "));
    }
    told
}

fn all(changes: &VersionChanges) -> Vec<String> {
    changes.parts.iter().map(told).collect()
}

#[test]
fn a_changed_paragraph_marks_its_words_and_names_its_formatting() {
    let mut trip = Trip::new();
    let (block, _) = trip.text(
        None,
        "We meet in Hallstatt from June 10 to 12.\nBring your passport.\nGetting there",
    );
    trip.later();
    trip.replace(&block, "10 to 12", "17 to 19");
    let bold = SectionEdit::Mark {
        start: 53,
        end: 61,
        mark: TextMark::Bold,
    };
    let heading = SectionEdit::Style {
        at: 62,
        style: TextStyle::Heading(2),
    };
    trip.edit(&block, vec![bold, heading]);
    let changes = trip.changes();
    assert_eq!(
        all(&changes),
        [
            "Changed We meet in Hallstatt from June [-10 to 12-][+17 to 19+].",
            "Changed Bring your passport. (Bold)",
            "Changed Getting there (Text → Heading 2)",
        ]
    );
    assert!(matches!(changes.before, VersionBefore::Version(_)));
}

#[test]
fn a_paragraph_little_is_left_of_stands_whole_before_and_after() {
    let mut trip = Trip::new();
    let was = "On Thursday evening we could go to the inn at the market square.";
    let now = "Thursday: dinner on the boat at 7 PM, with all of us.";
    let (block, _) = trip.text(None, was);
    trip.later();
    trip.replace(&block, was, now);
    let changes = trip.changes();
    assert_eq!(all(&changes), [format!("Changed [-{was}-][+{now}+]")]);
    let PartShown::Paragraph(paragraph) = &changes.parts[0].shown else {
        panic!("a paragraph")
    };
    assert!(paragraph.rewritten);
}

#[test]
fn a_block_put_into_a_text_leaves_its_paragraphs_unchanged() {
    let mut trip = Trip::new();
    let (_, view) = trip.text(None, "Friday\n\nSaturday\nSunday");
    let before = trip.newest();
    trip.later();
    let apart = Mutation::BreakSection {
        page: trip.page.clone(),
        view,
        at: 7,
        id: None,
    };
    apply(&mut trip.w, apart).unwrap();
    let marks = trip.w.version_marks(&trip.page, &before).unwrap();
    assert_eq!(marks.leaving, 0);
    let views = trip.w.views(&trip.page.clone(), 0, 9).unwrap();
    let show = Mutation::AddDatabaseBlock {
        id: None,
        page: trip.page.clone(),
        after: Some(views[0].id.clone()),
        name: "Budget".into(),
        layout: Layout::Table,
    };
    created(&mut trip.w, show);
    assert_eq!(
        all(&trip.changes()),
        ["Friday", "Added Database Budget", "Saturday", "Sunday",]
    );
    let marks = trip.w.version_marks(&trip.page, &before).unwrap();
    assert_eq!(marks.leaving, 1);
    trip.later();
    let views = trip.w.views(&trip.page.clone(), 0, 9).unwrap();
    trip.text(Some(&views[2].id), "Monday");
    let marks = trip.w.version_marks(&trip.page, &before).unwrap();
    assert_eq!(marks.leaving, 2);
}

#[test]
fn what_moved_stands_once_and_says_where_it_was() {
    let mut trip = Trip::new();
    let (_, first) = trip.text(None, "Arrival");
    let (_, second) = trip.text(Some(&first), "Dietary needs");
    let (_, third) = trip.text(Some(&second), "Budget");
    let (_, last) = trip.text(Some(&third), "Notes");
    trip.later();
    let up = Mutation::MoveViews {
        page: trip.page.clone(),
        first: last.clone(),
        last,
        after: Some(first),
    };
    apply(&mut trip.w, up).unwrap();
    assert_eq!(
        all(&trip.changes()),
        [
            "Arrival",
            "Moved up from below Some(\"Budget\"): Notes",
            "Dietary needs",
            "Budget",
        ]
    );
}

#[test]
fn an_empty_line_before_a_paragraph_changes_nothing_else() {
    let mut trip = Trip::new();
    let (block, _) = trip.text(None, "Friday\nSaturday");
    trip.later();
    let split = SectionEdit::Split {
        at: 1,
        style: TextStyle::Paragraph,
    };
    trip.edit(&block, vec![split]);
    let changes = trip.changes();
    assert_eq!(all(&changes), ["", "Friday", "Saturday"]);
    assert_eq!(
        changes.unchanged.as_deref(),
        Some("Nothing visible changed")
    );
}

#[test]
fn paragraphs_added_or_removed_one_after_the_other_are_one_step() {
    let mut trip = Trip::new();
    let (_, first) = trip.text(None, "Friday");
    let (_, gone) = trip.text(Some(&first), "Rain\n\nSnow");
    trip.text(Some(&gone), "Sunday");
    trip.later();
    let remove = Mutation::RemoveView {
        page: trip.page.clone(),
        view: gone,
    };
    apply(&mut trip.w, remove).unwrap();
    trip.text(Some(&first), "Sun\nWind");
    assert_eq!(
        all(&trip.changes()),
        [
            "Friday",
            "Removed [-Rain-]",
            "… Removed [-Snow-]",
            "Added [+Sun+]",
            "… Added [+Wind+]",
            "Sunday",
        ]
    );
}

#[test]
fn a_table_lists_only_the_rows_that_differ() {
    let mut trip = Trip::new();
    let (table, title) = trip.table("Budget");
    let status = trip.field(&table, "Status", FieldKind::Select);
    let mut options: Vec<OptionId> = Vec::new();
    for name in ["Asked", "Booked"] {
        let add = Mutation::AddOption {
            block: table.clone(),
            field: status.clone(),
            name: name.into(),
            color: 0,
        };
        apply(&mut trip.w, add).unwrap();
        let fields = trip.w.database(&table).unwrap().unwrap().fields;
        let field = fields.into_iter().find(|field| field.id == status).unwrap();
        options.push(field.options.last().unwrap().id.clone());
    }
    let mut rows = Vec::new();
    for at in 0..9 {
        let cells = vec![
            (title.clone(), Cell::Text(format!("Item {at}"))),
            (status.clone(), Cell::Select(options[0].clone())),
        ];
        rows.push(trip.row(&table, cells));
    }
    trip.later();
    let deposit = trip.field(&table, "Deposit", FieldKind::Number);
    trip.set(&table, &rows[2], &status, Cell::Select(options[1].clone()));
    trip.set(&table, &rows[2], &deposit, Cell::Number(2000.0));
    let remove = Mutation::RemoveRow {
        block: table.clone(),
        row: rows[5].clone(),
    };
    apply(&mut trip.w, remove).unwrap();
    trip.row(&table, vec![(title.clone(), Cell::Text("Ferry".into()))]);
    let changes = trip.changes();
    assert_eq!(
        all(&changes),
        ["Changed Database Budget (1 row changed, 1 added, 1 removed · field “Deposit” added)"]
    );
    let shown = |changes: &VersionChanges| match &changes.parts[0].shown {
        PartShown::Block(block) => block.table.clone().unwrap(),
        PartShown::Paragraph(_) => panic!("a Table"),
    };
    let budget = shown(&changes);
    let of = |at: usize| (budget.rows[at].name.as_str(), budget.rows[at].change);
    assert_eq!(of(0), ("Item 2", RowChanged::Changed));
    assert_eq!(of(1), ("Ferry", RowChanged::Added));
    assert_eq!(of(2), ("Item 5", RowChanged::Removed));
    let cells = &budget.rows[0].cells;
    assert_eq!(cells[0].before.names, ["Asked"]);
    assert_eq!(cells[0].after.names, ["Booked"]);
    assert_eq!(cells[1].before.cell, Cell::Empty);
    assert_eq!(cells[1].after.cell, Cell::Number(2000.0));
    assert_eq!(budget.rows[2].cells[0].before.names, ["Asked"]);
    for row in rows.iter().filter(|row| **row != rows[5]) {
        trip.set(&table, row, &deposit, Cell::Number(5.0));
    }
    let to = trip.newest();
    let budget = shown(&trip.changes());
    assert_eq!((budget.rows.len(), budget.more), (3, 7));
    let every = trip.w.version_rows(&trip.page, &to, &table).unwrap();
    assert_eq!(every.len(), 10);
    assert_eq!(every[..3], budget.rows[..]);
    let other = BlockId::stored("other");
    let unknown = trip.w.version_rows(&trip.page, &to, &other);
    assert_eq!(unknown, Err(Error::NotFound));
}

#[test]
fn a_chart_says_which_settings_differ() {
    let mut trip = Trip::new();
    let (table, title) = trip.table("Budget");
    let month = trip.field(&table, "Month", FieldKind::Text);
    let add = Mutation::AddChartBlock {
        page: trip.page.clone(),
        after: None,
        id: None,
    };
    let Created::Block { block, .. } = created(&mut trip.w, add) else {
        panic!("a Chart")
    };
    let draw = |trip: &mut Trip, kind, group: &FieldId| {
        let set = Mutation::SetChart {
            page: trip.page.clone(),
            block: block.clone(),
            setup: ChartSetup {
                kind,
                source: Some(ChartSource::Table(table.clone())),
                group: Some(group.clone()),
                value: ChartValue::Count,
                ..ChartSetup::default()
            },
        };
        apply(&mut trip.w, set).unwrap();
    };
    draw(&mut trip, ChartKind::Bar, &title);
    trip.later();
    draw(&mut trip, ChartKind::Line, &month);
    let name = trip.w.database(&table).unwrap().unwrap().fields[0]
        .name
        .clone();
    let expected = format!("Changed Chart  (Type: Bar → Line · Groups by: {name} → Month)");
    assert!(all(&trip.changes()).contains(&expected));
    let before = trip.changes();
    let delete = Mutation::DeleteTable {
        block: table.clone(),
    };
    apply(&mut trip.w, delete).unwrap();
    let to = match before.before {
        VersionBefore::Version(_) => trip.w.versions(&trip.page).unwrap(),
        _ => panic!("a version before"),
    };
    let newest = trip.w.version_changes(&trip.page, &to[0].after).unwrap();
    let said = format!("{newest:?}");
    assert!(
        !said.contains("Month") && !said.contains("Budget"),
        "{said}"
    );
}

#[test]
fn a_line_put_at_the_end_of_code_leaves_the_line_above_unchanged() {
    let mut trip = Trip::new();
    let (_, view) = trip.text(None, "fn main() {");
    let turn = Mutation::TurnIntoCode {
        page: trip.page.clone(),
        view,
        at: 0,
        id: None,
    };
    let Created::Block { block: code, .. } = created(&mut trip.w, turn) else {
        panic!("Code")
    };
    trip.later();
    let write = Mutation::EditText {
        page: trip.page.clone(),
        block: code,
        at: 11,
        delete: 0,
        insert: "\n}".into(),
    };
    apply(&mut trip.w, write).unwrap();
    let changes = trip.changes();
    let files = changes.parts.iter().filter_map(|part| match &part.shown {
        PartShown::Block(block) => Some(&block.files),
        PartShown::Paragraph(_) => None,
    });
    let lines = files.flatten().flat_map(|file| &file.lines);
    let numbered = lines.filter(|line| line.before.is_some() || line.after.is_some());
    let told: Vec<_> = numbered
        .map(|line| (line.before, line.after, line.text.as_str()))
        .collect();
    assert_eq!(
        told,
        [(Some(1), Some(1), "fn main() {"), (None, Some(2), "}")]
    );
}

#[test]
fn what_the_reader_may_not_see_leaves_no_trace() {
    let mut trip = Trip::new();
    let (guests, guest) = trip.table("Secret guests");
    let anna = trip.row(
        &guests,
        vec![(guest.clone(), Cell::Text("Anna Hidden".into()))],
    );
    let (rooms, name) = trip.table("Rooms");
    let sleeps = trip.field(&rooms, "Sleeps", FieldKind::Link);
    let link = Mutation::SetFieldLink {
        block: rooms.clone(),
        field: sleeps.clone(),
        table: Some(guests.clone()),
    };
    apply(&mut trip.w, link).unwrap();
    let room = trip.row(&rooms, vec![(name.clone(), Cell::Text("Lake".into()))]);
    let quiet = trip.row(&rooms, vec![(name.clone(), Cell::Text("Attic".into()))]);
    trip.later();
    trip.set(&rooms, &room, &sleeps, Cell::Links(vec![anna.clone()]));
    trip.set(&rooms, &quiet, &name, Cell::Text("Loft".into()));
    trip.set(&guests, &anna, &guest, Cell::Text("Anna Renamed".into()));
    let to = trip.newest();
    let seen = format!("{:?}", trip.w.version_changes(&trip.page, &to).unwrap());
    assert!(seen.contains("Anna Renamed") && seen.contains("Secret guests"));
    assert!(seen.contains("2 rows changed"));
    let delete = Mutation::DeleteTable { block: guests };
    apply(&mut trip.w, delete).unwrap();
    let changes = trip.w.version_changes(&trip.page, &to).unwrap();
    let said = format!("{changes:?}");
    for hidden in ["Anna", "Secret", "2 rows"] {
        assert!(!said.contains(hidden), "{hidden} in {said}");
    }
    assert_eq!(all(&changes), ["Changed Database Rooms (1 row changed)"]);
    let rows = trip.w.version_rows(&trip.page, &to, &rooms).unwrap();
    assert_eq!(rows.len(), 1);
}

#[test]
fn a_first_version_and_the_oldest_one_left_have_nothing_before_them() {
    let mut trip = Trip::new();
    let (block, _) = trip.text(None, "Friday");
    let first = trip.newest();
    let changes = trip.changes();
    assert_eq!(changes.before, VersionBefore::First);
    assert!(changes.parts.is_empty() && changes.notes.is_empty());
    trip.later();
    trip.replace(&block, "Friday", "Saturday");
    let changes = trip.changes();
    let VersionBefore::Version(before) = changes.before else {
        panic!("a version before")
    };
    assert_eq!(before.after, first);
    trip.later();
    let page = Purge::Page(trip.page.clone());
    trip.w.purge(&owner(), &page).unwrap();
    trip.later();
    let page = trip.page.clone();
    let versions = trip.w.versions(&page).unwrap();
    let oldest = &versions.last().unwrap().after;
    let changes = trip.w.version_changes(&page, oldest).unwrap();
    assert_eq!(changes.before, VersionBefore::Deleted);
}

#[test]
fn a_calculated_value_differs_only_by_its_formula() {
    let mut trip = Trip::new();
    let (table, title) = trip.table("Budget");
    let amount = trip.field(&table, "Amount", FieldKind::Number);
    let cells = vec![
        (title.clone(), Cell::Text("Boat".into())),
        (amount.clone(), Cell::Number(100.0)),
    ];
    let row = trip.row(&table, cells);
    let (block, _) = trip.text(None, "We planned  for us.");
    let sum = format!("SUM({{{table}.{amount}}})");
    let value = SectionEdit::Value {
        at: 12,
        formula: sum.clone(),
    };
    trip.edit(&block, vec![value]);
    trip.later();
    trip.set(&table, &row, &amount, Cell::Number(250.0));
    let changes = trip.changes();
    assert_eq!(changes.named, [(sum.clone(), "SUM(Budget.Amount)".into())]);
    let text = |changes: &VersionChanges| {
        let mut texts = changes.parts.iter().filter_map(|part| match &part.shown {
            PartShown::Paragraph(paragraph) => Some((part.change, paragraph.clone())),
            PartShown::Block(_) => None,
        });
        texts.next_back().unwrap()
    };
    let shown = |pieces: &[Piece], of: PieceChange| -> Vec<String> {
        let pieces = pieces.iter().filter(|piece| piece.change == of);
        let marks = pieces.flat_map(|piece| &piece.marks);
        let shown = marks.filter_map(|mark| match mark {
            TextMark::Value { shown, .. } => Some(shown.clone()),
            _ => None,
        });
        shown.collect()
    };
    let (change, paragraph) = text(&changes);
    assert_eq!(change, PartChange::Same);
    assert_eq!(shown(&paragraph.pieces, PieceChange::Same), ["250"]);
    let first = trip.w.versions(&trip.page).unwrap().pop().unwrap().after;
    trip.later();
    let gone = SectionEdit::Splice {
        at: 12,
        delete: 1,
        insert: String::new(),
    };
    let count = format!("COUNT({{{table}.{amount}}})");
    let value = SectionEdit::Value {
        at: 12,
        formula: count.clone(),
    };
    trip.edit(&block, vec![gone, value]);
    let changes = trip.changes();
    let (change, paragraph) = text(&changes);
    assert_eq!(change, PartChange::Changed);
    assert_eq!(paragraph.formulas, [(sum.clone(), count.clone())]);
    let named = |changes: &VersionChanges, formula: &str| {
        let mut known = changes.named.iter();
        known.find(|(known, _)| known == formula).unwrap().1.clone()
    };
    assert_eq!(named(&changes, &sum), "SUM(Budget.Amount)");
    assert_eq!(named(&changes, &count), "COUNT(Budget.Amount)");
    assert_eq!(shown(&paragraph.pieces, PieceChange::Removed), ["250"]);
    assert_eq!(shown(&paragraph.pieces, PieceChange::Added), ["1"]);
    let mut then = trip.w.preview(&trip.page, &first).unwrap();
    let text = text_of(&mut then, &trip.page, &block);
    assert_eq!(text.unwrap(), "We planned 250 for us.");
    let to = trip.newest();
    apply(&mut trip.w, Mutation::DeleteTable { block: table }).unwrap();
    let changes = trip.w.version_changes(&trip.page, &to).unwrap();
    assert_eq!(named(&changes, &sum), "SUM(#REF!)");
}

#[test]
fn an_earlier_result_is_calculated_from_what_stood_then() {
    let mut trip = Trip::new();
    let (table, title) = trip.table("Budget");
    let amount = trip.field(&table, "Amount", FieldKind::Number);
    let cells = vec![
        (title, Cell::Text("Boat".into())),
        (amount.clone(), Cell::Number(100.0)),
    ];
    let row = trip.row(&table, cells);
    let due = trip.field(&table, "Due", FieldKind::Date);
    let today = crate::chart_axis::date_of(START / 86_400);
    trip.set(&table, &row, &due, Cell::Date(today));
    let add = Mutation::AddChartBlock {
        page: trip.page.clone(),
        after: None,
        id: None,
    };
    let Created::Block { block: chart, .. } = created(&mut trip.w, add) else {
        panic!("a Chart")
    };
    let filter = Filter {
        field: due,
        matches: Match::Moving(MovingDate::Today),
    };
    let set = Mutation::SetChart {
        page: trip.page.clone(),
        block: chart.clone(),
        setup: ChartSetup {
            source: Some(ChartSource::Table(table.clone())),
            filters: vec![filter],
            ..ChartSetup::default()
        },
    };
    apply(&mut trip.w, set).unwrap();
    let due_today = format!("SUM({{{}.{chart}}})", trip.page);
    let area = trip.w.areas().unwrap().remove(0).id;
    let costs = trip.page.clone();
    trip.page = commands::page_in(&mut trip.w, &area, "Porto");
    trip.text(None, "We planned a lot.");
    let page = trip.page.clone();
    let first = trip.newest();
    trip.later();
    trip.set(&table, &row, &amount, Cell::Number(250.0));
    let sum = format!("SUM({{{table}.{amount}}})");
    let result = |trip: &mut Trip, formula: &str| {
        let result = trip.w.earlier_result(&page, &first, formula);
        result.unwrap()
    };
    let shown = |text: &str| EarlierResult::Shown(text.to_owned());
    assert_eq!(result(&mut trip, &sum), shown("100"));
    trip.now += 40 * 86_400;
    fixed::set(trip.now);
    assert_eq!(result(&mut trip, &due_today), shown("1"));
    assert_eq!(trip.w.first_shown(&due_today), "0");
    trip.w.purge(&owner(), &Purge::Page(costs)).unwrap();
    assert_eq!(result(&mut trip, &sum), shown("100"));
    let delete = Mutation::DeleteTable {
        block: table.clone(),
    };
    apply(&mut trip.w, delete).unwrap();
    assert_eq!(result(&mut trip, &sum), EarlierResult::Deleted);
}

#[test]
fn a_title_another_author_changed_says_who_did() {
    let mut trip = Trip::new();
    let scribe = commands::agent(&mut trip.w, Template::CanManage.id());
    let (block, _) = trip.text(None, "Friday");
    trip.later();
    let rename = Mutation::RenamePage {
        page: trip.page.clone(),
        title: "Hallstatt".into(),
    };
    let request = Request {
        actor: scribe.clone(),
        origin: Origin::Ui,
        mutation: rename,
    };
    trip.w.apply(request).unwrap();
    trip.replace(&block, "Friday", "Saturday");
    let changes = trip.changes();
    assert_eq!(signed(&changes.title), "[-Lisbon-][+Hallstatt+]");
    assert_eq!(changes.titled_by, Some(scribe));
    trip.later();
    let rename = Mutation::RenamePage {
        page: trip.page.clone(),
        title: "Hallstatt lake".into(),
    };
    apply(&mut trip.w, rename).unwrap();
    trip.replace(&block, "Saturday", "Sunday");
    let changes = trip.changes();
    assert_eq!(signed(&changes.title), "Hallstatt[+ lake+]");
    assert_eq!(changes.titled_by, None);
}

#[test]
fn the_page_of_a_row_starts_with_its_fields() {
    let mut trip = Trip::new();
    let (table, title) = trip.table("Budget");
    let status = trip.field(&table, "Status", FieldKind::Text);
    let planned = trip.field(&table, "Planned", FieldKind::Number);
    let row = trip.row(
        &table,
        vec![
            (title.clone(), Cell::Text("Guesthouse".into())),
            (status.clone(), Cell::Text("Asked".into())),
            (planned.clone(), Cell::Number(9200.0)),
        ],
    );
    trip.page = trip.w.row_page(&table, &row).unwrap();
    trip.text(None, "The contract is signed.");
    trip.later();
    trip.set(&table, &row, &status, Cell::Text("Booked".into()));
    let changes = trip.changes();
    let fields: Vec<(&str, bool)> = changes
        .fields
        .iter()
        .map(|cell| (cell.field.name.as_str(), cell.before != cell.after))
        .collect();
    assert_eq!(fields, [("Status", true), ("Planned", false)]);
    assert_eq!(signed(&changes.title), "Guesthouse");
    assert_eq!(all(&changes), ["The contract is signed."]);
    assert!(changes.notes.is_empty());
}

struct Read {
    paragraphs: Vec<String>,
    blocks: Vec<String>,
}

fn read_page(workspace: &mut Workspace<MemoryStore>, page: &PageId) -> Read {
    let mut read = Read {
        paragraphs: Vec::new(),
        blocks: Vec::new(),
    };
    for view in workspace.views(page, 0, usize::MAX).unwrap() {
        if view.kind != BlockKind::Section {
            read.blocks.push(view.id.to_string());
            continue;
        }
        let paragraphs = workspace.section(page, &view.block).unwrap().unwrap();
        let texts = paragraphs.iter().map(|paragraph| {
            let runs = paragraph.runs.iter();
            runs.map(|run| &*run.text).collect::<String>()
        });
        read.paragraphs
            .extend(texts.filter(|text| !text.trim().is_empty()));
    }
    read
}

fn side(changes: &VersionChanges, change: (PartChange, PieceChange)) -> Read {
    let mut read = Read {
        paragraphs: Vec::new(),
        blocks: Vec::new(),
    };
    let parts = changes.parts.iter();
    for part in parts.filter(|part| part.change != change.0) {
        match &part.shown {
            PartShown::Block(_) => read.blocks.push(part.view.to_string()),
            PartShown::Paragraph(paragraph) => {
                let kept = paragraph.pieces.iter();
                let kept = kept.filter(|piece| piece.change != change.1);
                let text: String = kept.map(|piece| &*piece.text).collect();
                if !text.trim().is_empty() {
                    read.paragraphs.push(text);
                }
            }
        }
    }
    read
}

fn sorted(mut of: Vec<String>) -> Vec<String> {
    of.sort();
    of
}

fn wander_on(trip: &mut Trip, dice: &mut Dice, tables: &mut Vec<BlockId>) {
    const WORDS: [&str; 8] = [
        "lake ",
        "boat",
        " we",
        "\u{1f6a2} ",
        "June 10 ",
        "",
        "a, b. ",
        "Budget",
    ];
    let page = trip.page.clone();
    let views = trip.w.views(&page, 0, 99).unwrap();
    let texts: Vec<_> = views
        .iter()
        .filter(|view| view.kind == BlockKind::Section)
        .collect();
    let any = |dice: &mut Dice| dice.one_of(&views).map(|view| view.id.clone());
    let mutation = match dice.below(12) {
        0 => Mutation::AddSection {
            id: None,
            page,
            after: any(dice),
            text: "Rain jacket\nGood shoes\n\nSwimwear and a towel".into(),
        },
        1 => Mutation::RemoveView {
            page,
            view: match any(dice) {
                Some(view) if views.len() > 2 => view,
                _ => return,
            },
        },
        2 | 3 => match (any(dice), any(dice)) {
            (Some(first), after) if after.as_ref() != Some(&first) => Mutation::MoveViews {
                page,
                last: first.clone(),
                first,
                after,
            },
            _ => return,
        },
        4 if tables.len() < 3 => Mutation::AddDatabaseBlock {
            id: None,
            page,
            after: any(dice),
            name: "Costs".into(),
            layout: Layout::Table,
        },
        what => {
            let Some(view) = dice.one_of(&texts) else {
                return;
            };
            let paragraphs = trip.w.section(&page, &view.block).unwrap().unwrap();
            let lengths = paragraphs.iter().map(|of| {
                of.runs
                    .iter()
                    .map(|run| run.text.encode_utf16().count())
                    .sum()
            });
            let lengths: Vec<usize> = lengths.collect();
            let which = dice.below(lengths.len());
            let start = lengths[..which].iter().sum::<usize>() + which + 1;
            let within = dice.below(lengths[which] + 1);
            let at = start + within;
            if what == 5 {
                let apart = Mutation::BreakSection {
                    page,
                    view: view.id.clone(),
                    at: start - 1,
                    id: None,
                };
                apply(&mut trip.w, apart).ok();
                return;
            }
            let edit = match what {
                6 => SectionEdit::Split {
                    at,
                    style: TextStyle::Bullet,
                },
                7 => SectionEdit::Style {
                    at: start - 1,
                    style: TextStyle::Heading(1),
                },
                8 => SectionEdit::Mark {
                    start,
                    end: start + lengths[which],
                    mark: TextMark::Bold,
                },
                _ => SectionEdit::Splice {
                    at,
                    delete: dice.below(lengths[which] - within + 1).min(9),
                    insert: (*dice.one_of(&WORDS).unwrap()).into(),
                },
            };
            Mutation::EditSection {
                page,
                block: view.block.clone(),
                edits: vec![edit],
            }
        }
    };
    if let Ok(applied) = apply(&mut trip.w, mutation)
        && let Some(Created::Block { block, view }) = applied.created
    {
        let page = trip.page.clone();
        let made = trip.w.view(&page, &view).unwrap().unwrap();
        if made.kind == BlockKind::Database {
            tables.push(block);
        }
    }
}

#[test]
fn the_version_before_and_its_changes_give_this_version() {
    let seeds = std::env::var("WANDER_SEEDS").map_or(6, |seeds| seeds.parse().unwrap());
    let from = std::env::var("WANDER_FROM").map_or(0, |from| from.parse().unwrap());
    let (mut moved, mut changed) = (0, 0);
    for seed in from..from + seeds {
        let mut trip = Trip::new();
        let mut dice = Dice(seed);
        let mut tables = Vec::new();
        trip.text(
            None,
            "We meet in Hallstatt from June 10 to 12.\nBudget\nNotes",
        );
        for _ in 0..12 {
            trip.later();
            for _ in 0..=dice.below(6) {
                wander_on(&mut trip, &mut dice, &mut tables);
            }
        }
        let page = trip.page.clone();
        let versions = trip.w.versions(&page).unwrap();
        for pair in versions.windows(2) {
            let changes = trip.w.version_changes(&page, &pair[0].after).unwrap();
            assert_eq!(changes.before, VersionBefore::Version(pair[1].clone()));
            let mut now = trip.w.preview(&page, &pair[0].after).unwrap();
            let mut was = trip.w.preview(&page, &pair[1].after).unwrap();
            let (now, was) = (read_page(&mut now, &page), read_page(&mut was, &page));
            let new = side(&changes, (PartChange::Removed, PieceChange::Removed));
            assert_eq!(new.paragraphs, now.paragraphs, "seed {seed}");
            assert_eq!(new.blocks, now.blocks, "seed {seed}");
            let old = side(&changes, (PartChange::Added, PieceChange::Added));
            if changes.parts.iter().all(|part| part.moved.is_none()) {
                assert_eq!(old.paragraphs, was.paragraphs, "seed {seed}");
                assert_eq!(old.blocks, was.blocks, "seed {seed}");
            } else {
                moved += 1;
                assert_eq!(
                    sorted(old.paragraphs),
                    sorted(was.paragraphs),
                    "seed {seed}"
                );
                assert_eq!(sorted(old.blocks), sorted(was.blocks), "seed {seed}");
            }
            changed += 1;
        }
    }
    assert!(moved > 0 && changed > moved);
}

#[test]
fn the_version_before_is_the_next_one_of_the_list() {
    let mut told = BTreeMap::new();
    for seed in 0..6 {
        fixed::set(START);
        fixed::pass_at_each_look(40);
        let mut wander = Wander::new(seed);
        for _ in 0..70 {
            wander.step();
        }
        fixed::pass_at_each_look(0);
        for page in wander.known.pages.clone() {
            let Ok(versions) = wander.here.versions(&page) else {
                continue;
            };
            for (at, version) in versions.iter().enumerate() {
                let action = wander.here.target(&version.after);
                let Ok(action) = action else {
                    continue;
                };
                let before = wander.here.version_before(&page, &action).unwrap();
                let kind = match (&before, versions.get(at + 1)) {
                    (VersionBefore::Version(found), next) => {
                        assert_eq!(Some(found), next, "seed {seed}");
                        "next"
                    }
                    (VersionBefore::First, None) => "first",
                    (VersionBefore::Deleted, None) => "deleted",
                    (_, Some(next)) => panic!("seed {seed}: {next:?} is before"),
                };
                *told.entry(kind).or_insert(0) += 1;
            }
        }
    }
    for kind in ["next", "first", "deleted"] {
        assert!(told.contains_key(kind), "{told:?}");
    }
}

#[test]
fn a_version_of_the_earlier_format_opens_as_sections() {
    use automerge::marks::{ExpandMark, Mark};
    use automerge::transaction::Transactable;

    let owner = PersonId::new("benni");
    let mut w = Workspace::create(owner, MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let mut store = w.into_store();
    let shown = Document::Page(page.clone());
    let mut doc = legacy_page(&mut store, &page);
    add_heading_and_paragraph(&mut doc);
    let block = crate::model::live(&doc, crate::model::BLOCKS, "old-paragraph").unwrap();
    let text = crate::model::child(&doc, &block, crate::model::TEXT).unwrap();
    let value = Mark::new("value".to_owned(), "40 + 2", 0, 5);
    doc.mark(&text, value, ExpandMark::None).unwrap();
    let mut action = store.history(None, 1).unwrap().remove(0);
    action.id = ActionId::stored("earlier");
    action.heads = vec![(shown.clone(), doc.get_heads())];
    action.changes = vec![(shown.clone(), doc.get_heads()[0])];
    let commit = crate::Commit {
        action: &action,
        writes: vec![crate::Write::Replace {
            document: shown,
            snapshot: doc.save(),
        }],
        index: Vec::new(),
        redact: Vec::new(),
    };
    store.commit(&commit).unwrap();
    store.index(&[], Some(0)).unwrap();
    let mut w = Workspace::open(store).unwrap();
    let mut then = w.preview(&page, &action.id).unwrap();
    let views = then.views(&page, 0, 10).unwrap();
    assert_eq!(views.len(), 1);
    let paragraphs = then.section(&page, &views[0].block).unwrap().unwrap();
    let texts: Vec<String> = paragraphs.iter().map(crate::Paragraph::text).collect();
    assert_eq!(texts, ["Hello", "World"]);
    assert_eq!(paragraphs[1].runs[0].marks[0].formula(), Some("40 + 2"));
}
