use crate::common;

use automerge::AutoCommit;
use common::*;
use liquid_core::{
    ActionId, Actor, AgentProfileId, Allows, BlockId, Cell, Created, Document, EmptyGroups, Error,
    FieldId, FieldKind, FieldTotal, Filter, Grant, Group, GroupLimit, GroupUnit, HiddenGroup,
    Layout, Match, MemoryStore, Mutation, OptionId, PageId, Permission, Place, Regroup, RowId,
    RowQuery, Sort, Store, SubGrouping, SubGroups, TabChange, TabId, TabSetup, Target, Total, Used,
    ViewId, Write,
};
use serde_json::{Value, json};

use Cell::{Empty, Links, Options, Select};

type Lane = Vec<(String, usize, Vec<usize>)>;

struct Board {
    w: Workspace,
    page: PageId,
    view: ViewId,
    tab: TabId,
    table: BlockId,
    status: FieldId,
    states: [OptionId; 3],
    labels: FieldId,
    names: [OptionId; 2],
    epic: FieldId,
    epics: BlockId,
    themes: Vec<RowId>,
    rows: Vec<RowId>,
}

fn titled(w: &mut Workspace, table: &BlockId, title: &str) -> RowId {
    let row = row(w, table);
    let first = w.database(table).unwrap().unwrap().fields[0].id.clone();
    set_cell(w, table, &row, &first, Cell::Text(title.into()));
    row
}

fn open(field: &FieldId) -> SubGrouping {
    SubGrouping {
        field: field.clone(),
        folded: Vec::new(),
        hidden: Vec::new(),
        most: usize::MAX,
    }
}

fn lane(name: &str, count: usize, cells: &[(&str, usize, &[usize])]) -> (String, usize, Lane) {
    let cells = cells.iter();
    let cells = cells.map(|(column, count, rows)| (column.to_string(), *count, rows.to_vec()));
    (name.into(), count, cells.collect())
}

fn board() -> Board {
    let (mut w, area, page) = private_page("Release board");
    let (table, view) = table(&mut w, &page, "Tickets");
    let status = field(&mut w, &table, "Status", FieldKind::Select);
    let states = ["Backlog", "In progress", "Done"];
    let states = states.map(|name| option(&mut w, &table, &status, name));
    let labels = field(&mut w, &table, "Labels", FieldKind::Select);
    let names = ["Export", "Safari"].map(|name| option(&mut w, &table, &labels, name));
    let several = Mutation::SetFieldSeveral {
        block: table.clone(),
        field: labels.clone(),
        several: true,
        rest: None,
    };
    apply(&mut w, several).unwrap();
    let epics = table_in_area(&mut w, &area, "Epics");
    let themes = ["Import and export", "Sign-in", "Unused"];
    let themes = themes.map(|title| titled(&mut w, &epics, title)).to_vec();
    let epic = field(&mut w, &table, "Epic", FieldKind::Link);
    set_field_link(&mut w, &table, &epic, &epics);
    let tab = w.views(&page, 0, 9).unwrap()[0].tabs[0].id.clone();
    let mut b = Board {
        w,
        page,
        view,
        tab,
        table,
        status,
        states,
        labels,
        names,
        epic,
        epics,
        themes,
        rows: Vec::new(),
    };
    b.set(|tab| tab.layout = Layout::Board).unwrap();
    b
}

impl Board {
    fn set(&mut self, change: impl FnOnce(&mut TabSetup)) -> Result<(), Error> {
        let was = self.setup();
        let mut now = was.clone();
        change(&mut now);
        let set = Mutation::SetTab {
            page: self.page.clone(),
            view: self.view.clone(),
            tab: self.tab.clone(),
            change: Box::new(TabChange::between(&was, &now)),
        };
        apply(&mut self.w, set).map(|_| ())
    }

    fn setup(&mut self) -> TabSetup {
        let views = self.w.views(&self.page, 0, 9).unwrap();
        views[0].tabs[0].setup.clone()
    }

    fn group(&mut self, field: &FieldId) -> Result<(), Error> {
        self.set(|tab| {
            tab.sub_group = tab.sub_group.take().filter(|sub| sub != field);
            tab.group = Some(field.clone());
        })
    }

    fn sub_group(&mut self, field: &FieldId) -> Result<(), Error> {
        self.set(|tab| tab.sub_group = Some(field.clone()))
    }

    fn limit(&mut self, value: &Cell, rows: Option<u32>) -> Result<(), Error> {
        let status = self.status.clone();
        self.limit_of(&status, value, rows)
    }

    fn limit_of(&mut self, field: &FieldId, value: &Cell, rows: Option<u32>) -> Result<(), Error> {
        let (field, value) = (field.clone(), value.clone());
        self.set(|tab| {
            tab.limits
                .retain(|known| (&known.field, &known.value) != (&field, &value));
            tab.limits
                .extend(rows.map(|rows| GroupLimit { field, value, rows }));
        })
    }

    fn shows_empty(&mut self, field: &FieldId) -> Option<bool> {
        self.setup().shows_empty_groups(field)
    }

    fn empty_groups(&mut self, field: &FieldId, shown: bool) {
        self.set(|tab| {
            tab.empty_groups.retain(|known| known.field != *field);
            let field = field.clone();
            tab.empty_groups.push(EmptyGroups { field, shown });
        })
        .unwrap();
    }

    fn hide(&mut self, field: &FieldId, value: &Cell, hidden: bool) -> Result<(), Error> {
        let (field, value) = (field.clone(), value.clone());
        self.set(|tab| {
            let group = HiddenGroup { field, value };
            tab.hidden.retain(|known| *known != group);
            tab.hidden.extend(hidden.then_some(group));
        })
    }

    fn fold(&mut self, value: &Cell, folded: bool) {
        let _ = self.set(|tab| {
            tab.folded.retain(|known| known != value);
            tab.folded.extend(folded.then(|| value.clone()));
        });
    }

    fn counted(&mut self, field: &FieldId, empty_groups: Option<bool>) -> Vec<(String, usize)> {
        let query = RowQuery {
            empty_groups,
            limit: 0,
            ..all()
        };
        let groups = self.w.groups(&self.table, &query, field).unwrap().groups;
        groups.iter().map(|group| self.head(group)).collect()
    }

    fn state(&self, at: usize) -> Cell {
        Select(self.states[at].clone())
    }

    fn theme(&self, at: usize) -> Cell {
        Links(vec![self.themes[at].clone()])
    }

    fn add(&mut self, status: Option<usize>, epics: &[usize], labels: &[usize]) -> RowId {
        let row = row(&mut self.w, &self.table);
        let status = status.map_or(Empty, |at| self.state(at));
        let linked: Vec<RowId> = epics.iter().map(|&at| self.themes[at].clone()).collect();
        let held: Vec<OptionId> = labels.iter().map(|&at| self.names[at].clone()).collect();
        for (field, value) in [
            (self.status.clone(), status),
            (self.epic.clone(), Links(linked)),
            (self.labels.clone(), Options(held)),
        ] {
            let nothing = [Empty, Links(Vec::new()), Options(Vec::new())];
            if !nothing.contains(&value) {
                set_cell(&mut self.w, &self.table, &row, &field, value);
            }
        }
        self.rows.push(row.clone());
        row
    }

    fn apart(self) -> (Self, Self) {
        let base = self.w.into_store();
        let part = |store: MemoryStore| Self {
            w: Workspace::open(store).unwrap(),
            page: self.page.clone(),
            view: self.view.clone(),
            tab: self.tab.clone(),
            table: self.table.clone(),
            status: self.status.clone(),
            states: self.states.clone(),
            labels: self.labels.clone(),
            names: self.names.clone(),
            epic: self.epic.clone(),
            epics: self.epics.clone(),
            themes: self.themes.clone(),
            rows: self.rows.clone(),
        };
        (part(base.clone()), part(base))
    }

    fn joined(self, other: Self) -> Self {
        let document = Document::Page(self.page.clone());
        let mut stores = [self.w.into_store(), other.w.into_store()];
        let mut docs = stores
            .each_mut()
            .map(|store| AutoCommit::load(&store.chunks(&document).unwrap().concat()).unwrap());
        let [one, other] = &mut docs;
        one.merge(other).unwrap();
        let snapshot = one.save();
        let [mut store, _] = stores;
        store
            .migrate(&[Write::Replace { document, snapshot }])
            .unwrap();
        Self {
            w: Workspace::open(store).unwrap(),
            ..self
        }
    }

    fn named(&mut self, value: &Cell, linked: Option<&str>) -> String {
        let database = self.w.database(&self.table).unwrap().unwrap();
        match value {
            Select(id) => {
                let mut options = database.fields.iter().flat_map(|field| &field.options);
                options
                    .find(|option| option.id == *id)
                    .unwrap()
                    .name
                    .clone()
            }
            Links(_) => linked.unwrap().into(),
            Empty => "None".into(),
            Cell::Text(text) => text.clone(),
            other => format!("{other:?}"),
        }
    }

    fn head(&mut self, group: &Group) -> (String, usize) {
        assert!(group.rows.is_empty());
        let linked = group.linked.as_ref().map(|linked| linked.name.as_str());
        (self.named(&group.value, linked), group.count)
    }

    fn within(&mut self, sub: SubGrouping, limit: usize) -> SubGroups {
        let mut query = all();
        query.limit = limit;
        self.w
            .sub_groups(&self.table, &query, &self.status, &sub)
            .unwrap()
    }

    fn lanes(&mut self, found: &SubGroups) -> Vec<(String, usize, Lane)> {
        let columns: Vec<String> = found.groups.iter().map(|g| self.head(g).0).collect();
        let subs = found.subs.iter().map(|sub| {
            let (name, count) = self.head(&sub.group);
            let cells = sub.cells.iter().map(|cell| {
                let at = |id: &RowId| self.rows.iter().position(|row| row == id).unwrap();
                let rows = cell.rows.iter().map(|row| at(&row.id)).collect();
                (columns[cell.at].clone(), cell.count, rows)
            });
            (name, count, cells.collect())
        });
        subs.collect()
    }

    fn drop(&mut self, row: &RowId, status: Cell, epic: Regroup) -> Result<(), Error> {
        let moved = Mutation::MoveRow {
            block: self.table.clone(),
            row: row.clone(),
            place: Place::Last,
            group: Some((self.status.clone(), status)),
            from: None,
            sub: Some(Box::new(epic)),
        };
        apply(&mut self.w, moved).map(|_| ())
    }

    fn cell(&mut self, row: &RowId, field: &FieldId) -> Cell {
        let shown = self.w.one_row(&self.table, row).unwrap().rows;
        shown[0].cell(field).cloned().unwrap_or(Empty)
    }
}

#[test]
fn a_tab_keeps_its_sub_group_which_is_never_its_group() {
    let mut b = board();
    let (status, epic, labels) = (b.status.clone(), b.epic.clone(), b.labels.clone());
    let title = b.w.database(&b.table).unwrap().unwrap().fields[0]
        .id
        .clone();
    b.group(&status).unwrap();
    b.sub_group(&epic).unwrap();
    assert_eq!(b.setup().sub_group, Some(epic.clone()));
    assert_eq!(b.sub_group(&status), Err(Error::WrongKind));
    let file = field(&mut b.w, &b.table.clone(), "Files", FieldKind::File);
    assert_eq!(b.sub_group(&file), Err(Error::WrongKind));
    b.sub_group(&title).unwrap();
    b.sub_group(&labels).unwrap();
    b.group(&epic).unwrap();
    assert_eq!(b.setup().group, Some(epic));
}

#[test]
fn every_kind_of_group_folds_and_a_sub_group_folds_by_itself() {
    let mut b = board();
    let (epic, folded) = (b.epic.clone(), vec![b.state(0)]);
    let apart = vec![b.theme(1), Empty];
    b.sub_group(&epic).unwrap();
    b.set(|tab| tab.folded.clone_from(&folded)).unwrap();
    b.set(|tab| tab.sub_folded.clone_from(&apart)).unwrap();
    let setup = b.setup();
    assert_eq!((setup.folded, setup.sub_folded.len()), (folded, 2));
    assert!(apart.iter().all(|value| setup.sub_folded.contains(value)));
    for value in [
        Cell::Text("Lisbon".into()),
        Cell::Number(4.0),
        Cell::Date("2026-12-01".into()),
    ] {
        b.set(|tab| tab.folded = vec![value.clone()]).unwrap();
        assert_eq!(b.setup().folded, [value]);
    }
}

#[test]
fn a_limit_stays_with_its_value_and_two_people_set_two_at_once() {
    let mut b = board();
    let (todo, doing, status) = (b.state(0), b.state(1), b.status.clone());
    b.group(&status).unwrap();
    let limit = |value: &Cell, rows| GroupLimit {
        field: status.clone(),
        value: value.clone(),
        rows,
    };
    assert_eq!(b.limit(&doing, Some(0)), Err(Error::OutOfRange));
    assert_eq!(
        b.limit(&Options(Vec::new()), Some(2)),
        Err(Error::WrongKind)
    );
    let (mut b, mut other) = b.apart();
    b.limit(&doing, Some(3)).unwrap();
    assert_eq!(b.setup().limits, [limit(&doing, 3)]);
    other.limit(&todo, Some(5)).unwrap();
    let mut b = b.joined(other);
    b.limit(&doing, Some(2)).unwrap();
    let mut held = b.setup().limits;
    held.sort_by_key(|limit| limit.rows);
    assert_eq!(held, [limit(&doing, 2), limit(&todo, 5)]);
    b.limit(&doing, None).unwrap();
    assert_eq!(b.setup().limits, [limit(&todo, 5)]);
}

#[test]
fn two_devices_that_change_two_things_of_a_tab_at_once_keep_both() {
    type Edit = Box<dyn Fn(&mut TabSetup)>;
    let mut b = board();
    let table = b.table.clone();
    let due = field(&mut b.w, &table, "Due", FieldKind::Date);
    let (status, epic, value) = (b.status.clone(), b.epic.clone(), b.theme(0));
    let kept = Filter {
        field: epic.clone(),
        matches: Match::NotEmpty,
    };
    b.set(|tab| (tab.group, tab.filters) = (Some(status.clone()), vec![kept.clone()]))
        .unwrap();
    let by_day = Sort {
        field: due.clone(),
        descending: true,
    };
    let edits: [(&str, Edit); 16] = [
        ("name", Box::new(|tab| tab.name = "Plan".into())),
        ("layout", Box::new(|tab| tab.layout = Layout::Calendar)),
        ("group", Box::new(|tab| tab.group = None)),
        (
            "group_unit",
            Box::new(|tab| tab.group_unit = GroupUnit::Week),
        ),
        ("date", {
            let due = due.clone();
            Box::new(move |tab| tab.date = Some(due.clone()))
        }),
        ("week", Box::new(|tab| tab.week = true)),
        ("cards", Box::new(|tab| tab.cards = Some(Vec::new()))),
        (
            "sorts",
            Box::new(move |tab| tab.sorts = vec![by_day.clone()]),
        ),
        ("filters", Box::new(|tab| tab.filters = Vec::new())),
        ("sub_group", {
            let epic = epic.clone();
            Box::new(move |tab| tab.sub_group = Some(epic.clone()))
        }),
        ("folded", Box::new(|tab| tab.folded = vec![Empty])),
        ("totals", {
            let field = due;
            Box::new(move |tab| {
                tab.totals = vec![FieldTotal {
                    field: field.clone(),
                    total: Total::Filled,
                }]
            })
        }),
        ("sub_folded", {
            let value = value.clone();
            Box::new(move |tab| tab.sub_folded = vec![value.clone()])
        }),
        ("limits", {
            let (field, value) = (status.clone(), b.state(0));
            Box::new(move |tab| {
                tab.limits = vec![GroupLimit {
                    field: field.clone(),
                    value: value.clone(),
                    rows: 2,
                }]
            })
        }),
        ("empty_groups", {
            let field = epic.clone();
            Box::new(move |tab| {
                tab.empty_groups = vec![EmptyGroups {
                    field: field.clone(),
                    shown: true,
                }]
            })
        }),
        ("hidden", {
            let field = epic;
            Box::new(move |tab| {
                tab.hidden = vec![HiddenGroup {
                    field: field.clone(),
                    value: value.clone(),
                }]
            })
        }),
    ];
    let was = b.setup();
    for (at, (part, edit)) in edits.iter().enumerate() {
        let (_, beside) = &edits[(at + 5) % edits.len()];
        let mut both = was.clone();
        edit(&mut both);
        let change = json!(TabChange::between(&was, &both));
        let named: Vec<&String> = change.as_object().unwrap().keys().collect();
        assert_eq!(named, [part], "a change names nothing else of the tab");
        beside(&mut both);
        let (mut one, mut other) = b.apart();
        one.set(edit).unwrap();
        other.set(beside).unwrap();
        b = one.joined(other);
        assert_eq!(b.setup(), both, "{part}");
        b.set(|tab| tab.clone_from(&was)).unwrap();
        assert_eq!(b.setup(), was, "{part}");
    }
}

#[test]
fn rows_group_by_the_rows_they_link_to_in_the_order_of_that_table() {
    let mut b = board();
    b.add(Some(0), &[1, 0], &[]);
    b.add(Some(0), &[0], &[]);
    b.add(Some(1), &[], &[]);
    let shown = |b: &mut Board| {
        let groups = b.w.groups(&b.table, &all(), &b.epic).unwrap().groups;
        let named = groups.into_iter().map(|group| {
            let linked = group.linked.map(|linked| linked.name);
            (group.value, linked, group.count, group.rows.len())
        });
        named.collect::<Vec<_>>()
    };
    let (import, sign_in) = (b.theme(0), b.theme(1));
    let expected = [
        (Empty, None, 1, 1),
        (import, Some("Import and export".into()), 2, 2),
        (sign_in.clone(), Some("Sign-in".into()), 1, 1),
    ];
    assert_eq!(shown(&mut b), expected);
    let (epics, gone) = (b.epics.clone(), b.themes[0].clone());
    let gone = Mutation::RemoveRow {
        block: epics,
        row: gone,
    };
    apply(&mut b.w, gone).unwrap();
    let expected = [(Empty, None, 2, 2), (sign_in, Some("Sign-in".into()), 1, 1)];
    assert_eq!(shown(&mut b), expected);
}

#[test]
fn a_group_shows_without_rows_when_asked_for() {
    let mut b = board();
    b.add(Some(0), &[0], &[]);
    b.add(Some(0), &[], &[]);
    let (epic, status) = (b.epic.clone(), b.status.clone());
    let names = |rows: [usize; 4]| {
        let names = ["None", "Import and export", "Sign-in", "Unused"].into_iter();
        let shown = names.zip(rows).map(|(name, rows)| (name.to_string(), rows));
        shown.collect::<Vec<_>>()
    };
    let used = names([1, 1, 0, 0])[..2].to_vec();
    assert_eq!(b.counted(&epic, None), used);
    assert_eq!(b.counted(&epic, Some(false)), used);
    assert_eq!(b.counted(&epic, Some(true)), names([1, 1, 0, 0]));
    let states = ["Backlog", "In progress", "Done"].map(String::from);
    let states: Vec<_> = states.into_iter().zip([2, 0, 0]).collect();
    assert_eq!(b.counted(&status, None), states);
    assert_eq!(b.counted(&status, Some(false)), states[..1]);

    let query = RowQuery {
        empty_groups: Some(true),
        ..all()
    };
    let split =
        b.w.sub_groups(&b.table, &query, &epic, &open(&status))
            .unwrap();
    let heads: Vec<_> = split.groups.iter().map(|group| b.head(group)).collect();
    assert_eq!(heads, names([1, 1, 0, 0]));
    assert_eq!(split.subs.len(), 1);

    let gone = Mutation::RemoveRow {
        block: b.epics.clone(),
        row: b.themes[2].clone(),
    };
    apply(&mut b.w, gone).unwrap();
    assert_eq!(b.counted(&epic, Some(true)), names([1, 1, 0, 0])[..3]);
}

#[test]
fn a_linked_row_that_moved_to_another_table_is_a_group_without_rows_while_it_is_linked() {
    let mut b = board();
    let ticket = b.add(Some(0), &[0], &[]);
    let area = b.w.areas().unwrap().remove(0).id;
    let later = table_in_area(&mut b.w, &area, "Later");
    let moved = Mutation::MoveRows {
        from: b.epics.clone(),
        rows: vec![b.themes[0].clone()],
        to: later,
        fields: Vec::new(),
        apart: false,
    };
    apply(&mut b.w, moved).unwrap();
    let epic = b.epic.clone();
    let shown = |b: &mut Board, linked: usize| {
        let query = RowQuery {
            empty_groups: Some(true),
            filters: vec![asks_for(&b.status, &b.state(1))],
            limit: 0,
            ..all()
        };
        let groups = b.w.groups(&b.table, &query, &epic).unwrap().groups;
        let names: Vec<_> = groups.iter().map(|group| b.head(group)).collect();
        let expected = [("Sign-in", 0), ("Unused", 0), ("Import and export", 0)];
        let expected = expected.map(|(name, rows)| (name.to_string(), rows));
        assert_eq!(names, expected[..linked]);
    };
    shown(&mut b, 3);
    set_cell(&mut b.w, &b.table, &ticket, &epic, Links(Vec::new()));
    shown(&mut b, 2);
}

#[test]
fn showing_empty_groups_belongs_to_the_field_it_was_chosen_for() {
    let mut b = board();
    b.add(Some(0), &[0], &[]);
    let (epic, status) = (b.epic.clone(), b.status.clone());
    b.group(&epic).unwrap();
    assert_eq!(b.shows_empty(&epic), None);
    b.empty_groups(&epic, true);
    assert_eq!(b.group(&epic), Err(Error::NoChange));
    assert_eq!(b.shows_empty(&epic), Some(true));
    let asked = json!({"table": b.table.to_string()});
    let read = b.w.cli(owner(), "table read", asked).unwrap().0;
    let rows = read["boards"][0]["groups"].as_array().unwrap().iter();
    let rows: Vec<_> = rows.map(|group| group["rows"].as_u64().unwrap()).collect();
    assert_eq!(rows, [1, 0, 0]);
    b.group(&status).unwrap();
    assert_eq!(b.shows_empty(&status), None);
    b.group(&epic).unwrap();
    assert_eq!(b.shows_empty(&epic), Some(true));
}

#[test]
fn a_device_that_groups_anew_does_not_get_what_another_chose_for_the_field_before() {
    let mut b = board();
    let (epic, status) = (b.epic.clone(), b.status.clone());
    b.group(&epic).unwrap();
    let (mut one, mut two) = b.apart();
    one.group(&status).unwrap();
    two.empty_groups(&epic, true);
    let mut b = one.joined(two);
    assert_eq!(b.setup().group, Some(status.clone()));
    assert_eq!(b.shows_empty(&status), None);
    assert_eq!(b.shows_empty(&epic), Some(true));
}

#[test]
fn groups_two_devices_hid_above_the_limit_can_be_shown_again_one_by_one() {
    let mut b = board();
    let table = b.table.clone();
    let person = field(&mut b.w, &table, "Owner", FieldKind::Text);
    b.group(&person).unwrap();
    let names = |from: usize| (from..from + 300).map(|at| Cell::Text(format!("Person {at}")));
    let (mut one, mut two) = b.apart();
    for (b, from) in [(&mut one, 0), (&mut two, 300)] {
        for value in names(from) {
            b.hide(&person, &value, true).unwrap();
        }
        let folded: Vec<Cell> = names(from).collect();
        b.set(|tab| tab.folded = folded).unwrap();
        b.limit_of(&person, &names(from).next().unwrap(), Some(1))
            .unwrap();
    }
    let mut b = one.joined(two);
    let held = |b: &mut Board| (b.setup().hidden.len(), b.setup().folded.len());
    assert_eq!(held(&mut b), (600, 600));
    let more = Cell::Text("Another".into());
    assert_eq!(b.hide(&person, &more, true), Err(Error::TooMany));
    let first = names(0).next().unwrap();
    b.hide(&person, &first, false).unwrap();
    assert_eq!(held(&mut b), (599, 600));
    b.fold(&names(1).next().unwrap(), false);
    assert_eq!(held(&mut b), (599, 599));
}

#[test]
fn a_hidden_group_belongs_to_its_field_and_two_people_hide_two_at_once() {
    let mut b = board();
    let (epic, status) = (b.epic.clone(), b.status.clone());
    let (import, sign_in) = (b.theme(0), b.theme(1));
    let group = |field: &FieldId, value: &Cell| HiddenGroup {
        field: field.clone(),
        value: value.clone(),
    };
    b.group(&epic).unwrap();
    assert_eq!(
        b.hide(&epic, &Options(Vec::new()), true),
        Err(Error::WrongKind)
    );
    let (mut b, mut other) = b.apart();
    b.hide(&epic, &import, true).unwrap();
    assert_eq!(b.hide(&epic, &import, true), Err(Error::NoChange));
    assert_eq!(b.setup().hidden, [group(&epic, &import)]);
    other.hide(&epic, &sign_in, true).unwrap();
    let mut b = b.joined(other);
    b.hide(&epic, &Empty, true).unwrap();
    b.group(&status).unwrap();
    let hidden = b.setup().hidden;
    let three = [&import, &sign_in, &Empty].map(|value| group(&epic, value));
    assert_eq!(hidden.len(), 3);
    assert!(three.iter().all(|group| hidden.contains(group)));
    for value in [&import, &sign_in, &Empty] {
        b.hide(&epic, value, false).unwrap();
    }
    assert_eq!(b.setup().hidden, []);
}

#[test]
fn a_board_without_rows_has_no_sub_groups() {
    let mut b = board();
    let (status, labels) = (b.status.clone(), b.labels.clone());
    for empty_groups in [None, Some(true), Some(false)] {
        let query = RowQuery {
            empty_groups,
            ..all()
        };
        let sub = open(&labels);
        let found = b.w.sub_groups(&b.table, &query, &status, &sub).unwrap();
        assert_eq!((found.subs, found.left), (vec![], 0));
        let columns = if empty_groups == Some(false) { 0 } else { 3 };
        assert_eq!(found.groups.len(), columns);
    }
}

#[test]
fn a_group_field_that_is_deleted_takes_its_empty_groups_along() {
    let mut b = board();
    b.add(Some(1), &[], &[]);
    let table = b.table.clone();
    let phase = field(&mut b.w, &table, "Phase", FieldKind::Select);
    b.group(&phase).unwrap();
    b.empty_groups(&phase, false);
    let gone = Mutation::RemoveField {
        block: table.clone(),
        field: phase,
    };
    apply(&mut b.w, gone).unwrap();
    let asked = json!({"table": table.to_string()});
    let read = b.w.cli(owner(), "table read", asked).unwrap().0;
    assert_eq!(read["boards"][0]["group"], json!("Status"));
    assert_eq!(read["boards"][0]["groups"].as_array().unwrap().len(), 3);
}

#[test]
fn liq_lists_the_columns_with_rows_or_a_limit_before_empty_ones() {
    let mut b = board();
    let epics = b.epics.clone();
    let titles: Vec<String> = (0..120).map(|at| format!("Epic {at}")).collect();
    let added = titles.iter().map(|title| titled(&mut b.w, &epics, title));
    let added: Vec<RowId> = added.collect();
    b.themes.extend(added);
    b.add(None, &[110], &[]);
    b.add(None, &[], &[]);
    let (epic, limited) = (b.epic.clone(), b.theme(120));
    b.group(&epic).unwrap();
    b.empty_groups(&epic, true);
    b.limit_of(&epic, &limited, Some(2)).unwrap();
    let asked = json!({"table": b.table.to_string()});
    let read = b.w.cli(owner(), "table read", asked).unwrap().0;
    let board = &read["boards"][0];
    assert_eq!(board["groupsLeft"], json!(24));
    let listed = board["groups"].as_array().unwrap();
    assert_eq!(listed.len(), 100);
    let id = |at: usize| json!(b.themes[at].to_string());
    let held = [
        json!({"value": null, "rows": 1}),
        json!({"value": id(0), "rows": 0}),
        json!({"value": id(110), "rows": 1}),
        json!({"value": id(120), "rows": 0, "limit": 2}),
    ];
    assert_eq!([&listed[0], &listed[1]], [&held[0], &held[1]]);
    assert_eq!([&listed[98], &listed[99]], [&held[2], &held[3]]);
}

#[derive(Clone, Default)]
struct Model {
    rows: Vec<(Option<usize>, Vec<usize>)>,
    themes: Vec<(String, bool)>,
    deleted: Option<ActionId>,
    hidden: Vec<HiddenGroup>,
    folded: Vec<Cell>,
    empty: Vec<(FieldId, bool)>,
    group: Option<FieldId>,
}

const MOST: usize = 501;

fn sorted<T: serde::Serialize>(values: &[T]) -> Vec<String> {
    let json = |value| serde_json::to_string(value).unwrap();
    let mut sorted: Vec<String> = values.iter().map(json).collect();
    sorted.sort();
    sorted
}

impl Model {
    fn named(&self, status: bool) -> Vec<String> {
        if status {
            return ["Backlog", "In progress", "Done"].map(String::from).into();
        }
        let live = self
            .themes
            .iter()
            .filter(|(_, live)| *live && self.deleted.is_none());
        live.map(|(name, _)| name.clone()).collect()
    }

    fn holds(&self, status: bool, row: usize) -> Vec<String> {
        let (state, epics) = &self.rows[row];
        let names = self.named(true);
        let mut held: Vec<String> = match status {
            true => state.iter().map(|at| names[*at].clone()).collect(),
            false => {
                let live = epics.iter().map(|at| &self.themes[*at]);
                let live = live.filter(|(_, live)| *live && self.deleted.is_none());
                live.map(|(name, _)| name.clone()).collect()
            }
        };
        if held.is_empty() {
            held.push("None".into());
        }
        held
    }

    fn groups(&self, status: bool, empty: Option<bool>, rows: &[usize]) -> Vec<(String, usize)> {
        let names = std::iter::once("None".into()).chain(self.named(status));
        let groups = names.map(|name| {
            let held = rows
                .iter()
                .filter(|row| self.holds(status, **row).contains(&name));
            let count = held.count();
            (name, count)
        });
        let empty = empty.unwrap_or(status);
        let groups = groups.filter(|(name, count)| *count > 0 || empty && name != "None");
        groups.collect()
    }

    fn lanes(
        &self,
        status: bool,
        empty: Option<bool>,
        rows: &[usize],
    ) -> Vec<(String, usize, Lane)> {
        let mut subs = self.groups(!status, Some(false), rows);
        subs.sort_by_key(|(name, _)| name == "None");
        let subs = subs.into_iter().map(|(name, count)| {
            let held = rows.iter().copied();
            let held = held.filter(|row| self.holds(!status, *row).contains(&name));
            let held: Vec<usize> = held.collect();
            let cells = self.groups(status, empty, &held).into_iter();
            let cells = cells.filter(|(_, count)| *count > 0);
            (
                name,
                count,
                cells
                    .map(|(name, count)| (name, count, Vec::new()))
                    .collect(),
            )
        });
        subs.collect()
    }

    fn fill(&mut self, b: &mut Board) {
        let names = (2..MOST).map(|at| Cell::Text(format!("Person {at}")));
        self.folded = names.collect();
        let hidden = self.folded.iter().map(|value| HiddenGroup {
            field: b.status.clone(),
            value: value.clone(),
        });
        self.hidden = hidden.collect();
        let mut setup = TabSetup::of(Layout::Board);
        self.group = Some(b.status.clone());
        setup.group.clone_from(&self.group);
        setup.folded.clone_from(&self.folded);
        setup.hidden.clone_from(&self.hidden);
        let add = Mutation::AddTab {
            page: b.page.clone(),
            view: b.view.clone(),
            after: None,
            setup: Box::new(setup),
        };
        apply(&mut b.w, add).unwrap();
        let old = Mutation::RemoveTab {
            page: b.page.clone(),
            view: b.view.clone(),
            tab: b.tab.clone(),
        };
        apply(&mut b.w, old).unwrap();
        let views = b.w.views(&b.page, 0, 9).unwrap();
        b.tab = views[0].tabs[0].id.clone();
    }

    fn arrange(&mut self, b: &mut Board, dice: &mut Random, odd: Option<usize>) {
        let status = dice.below(2) == 0;
        let known = if status { 3 } else { self.themes.len() };
        let at = dice.below(known);
        if odd.is_some_and(|odd| at % 2 != odd) {
            return;
        }
        let (field, value) = match status {
            true => (b.status.clone(), b.state(at)),
            false => (b.epic.clone(), b.theme(at)),
        };
        let on = dice.below(3) > 0;
        let apart = odd.is_none_or(|odd| usize::from(status) == odd);
        if dice.below(5) == 0 && apart {
            let on = b.shows_empty(&field) != Some(true);
            b.empty_groups(&field, on);
            self.empty.retain(|(known, _)| *known != field);
            self.empty.push((field, on));
            return;
        }
        if dice.below(5) == 0 && odd != Some(1) {
            let _ = b.group(&field);
            self.group = Some(field);
            return;
        }
        if dice.below(2) == 0 {
            let held = b.setup().folded;
            b.fold(&value, on);
            if on && held.len() >= MOST && !held.contains(&value) {
                return;
            }
            self.folded.retain(|known| *known != value);
            self.folded.extend(on.then_some(value));
            return;
        }
        let held = b.setup().hidden;
        let hid = b.hide(&field, &value, on);
        let group = HiddenGroup { field, value };
        if on && held.len() >= MOST && !held.contains(&group) {
            assert_eq!(hid, Err(Error::TooMany));
            return;
        }
        self.hidden.retain(|known| *known != group);
        self.hidden.extend(on.then_some(group));
    }

    fn change(&mut self, b: &mut Board, dice: &mut Random) {
        match dice.below(12) {
            0..=2 => {
                let status = Some(dice.below(4)).filter(|at| *at < 3);
                let live = |at: &usize| self.themes[*at].1 && self.deleted.is_none();
                let epics = (0..self.themes.len()).filter(live);
                let epics: Vec<usize> = epics.filter(|_| dice.below(3) == 0).collect();
                b.add(status, &epics, &[]);
                self.rows.push((status, epics));
            }
            3 | 4 if self.deleted.is_none() => {
                let name = format!("Epic {}", self.themes.len());
                let epics = b.epics.clone();
                let row = titled(&mut b.w, &epics, &name);
                b.themes.push(row);
                self.themes.push((name, true));
            }
            5 if self.deleted.is_none() => {
                let at = dice.below(self.themes.len());
                let gone = Mutation::RemoveRow {
                    block: b.epics.clone(),
                    row: b.themes[at].clone(),
                };
                assert_eq!(apply(&mut b.w, gone).is_ok(), self.themes[at].1);
                self.themes[at].1 = false;
            }
            6 if self.deleted.is_some() => {
                let deleted = self.deleted.take().unwrap();
                b.w.revert(&owner(), &[deleted]).unwrap();
            }
            6 if dice.below(3) == 0 => {
                let block = b.epics.clone();
                let deleted = apply(&mut b.w, Mutation::DeleteTable { block }).unwrap();
                self.deleted = Some(deleted.action);
            }
            _ if self.deleted.is_none() => self.arrange(b, dice, None),
            _ => {}
        }
    }

    fn check(&self, b: &mut Board) {
        let setup = b.setup();
        assert_eq!(sorted(&setup.hidden), sorted(&self.hidden));
        assert_eq!(sorted(&setup.folded), sorted(&self.folded));
        assert_eq!(setup.group, self.group);
        for field in [&b.status, &b.epic] {
            let mut chosen = self.empty.iter();
            let chosen = chosen.find(|(known, _)| known == field);
            assert_eq!(
                setup.shows_empty_groups(field),
                chosen.map(|chosen| chosen.1)
            );
        }
        let every: Vec<usize> = (0..self.rows.len()).collect();
        let nothing = Filter {
            field: b.status.clone(),
            matches: Match::Is(b.state(0)),
        };
        let first = every.iter().copied();
        let first = first.filter(|at| self.rows[*at].0 == Some(0)).collect();
        for (filters, rows) in [(vec![], every), (vec![nothing], first)] {
            for (status, empty_groups) in [
                (true, None),
                (true, Some(false)),
                (false, None),
                (false, Some(true)),
            ] {
                let (field, sub) = match status {
                    true => (b.status.clone(), b.epic.clone()),
                    false => (b.epic.clone(), b.status.clone()),
                };
                let query = RowQuery {
                    empty_groups,
                    filters: filters.clone(),
                    limit: 0,
                    ..all()
                };
                let follows = Used::Table(b.epics.clone());
                let found = b.w.groups(&b.table, &query, &field).unwrap();
                assert_eq!(found.uses.contains(&follows), !status);
                let groups: Vec<_> = found.groups.iter().map(|group| b.head(group)).collect();
                let expected = self.groups(status, empty_groups, &rows);
                assert_eq!(groups, expected);
                let found = b.w.sub_groups(&b.table, &query, &field, &open(&sub));
                let found = found.unwrap();
                assert!(found.uses.contains(&follows));
                let groups: Vec<_> = found.groups.iter().map(|group| b.head(group)).collect();
                assert_eq!(groups, expected);
                assert_eq!(b.lanes(&found), self.lanes(status, empty_groups, &rows));
            }
        }
    }
}

#[test]
fn groups_follow_their_tables_and_what_two_devices_hide_and_fold() {
    for seed in 1..=12 {
        let mut dice = Random::of(seed);
        let mut b = board();
        let themes = ["Import and export", "Sign-in", "Unused"];
        let mut model = Model {
            themes: themes.map(|name| (name.to_string(), true)).into(),
            ..Model::default()
        };
        if seed % 6 == 0 {
            model.fill(&mut b);
        }
        for _ in 0..30 {
            if model.deleted.is_none() && dice.below(6) == 0 {
                let (mut one, mut two) = b.apart();
                for _ in 0..3 {
                    model.arrange(&mut one, &mut dice, Some(0));
                    model.arrange(&mut two, &mut dice, Some(1));
                }
                b = one.joined(two);
            } else {
                model.change(&mut b, &mut dice);
            }
            model.check(&mut b);
        }
    }
}

#[test]
fn rows_without_a_live_link_are_known_after_many_rows_changed_at_once() {
    let mut b = board();
    for themes in [&[0][..], &[0], &[1], &[]] {
        b.add(None, themes, &[]);
    }
    let (table, epic, rows) = (b.table.clone(), b.epic.clone(), b.rows.clone());
    let live = b.theme(1);
    let unlinked = |b: &mut Board| {
        let mut asked = all();
        asked.filters = vec![Filter {
            field: b.epic.clone(),
            matches: Match::Empty,
        }];
        let found = b.w.rows(&b.table, &asked).unwrap().rows;
        let groups = b.w.groups(&b.table, &all(), &b.epic).unwrap().groups;
        let none = groups.iter().find(|group| group.value == Empty);
        assert_eq!(none.map_or(0, |group| group.count), found.len());
        found.into_iter().map(|row| row.id).collect::<Vec<_>>()
    };
    assert_eq!(unlinked(&mut b), rows[3..]);
    let gone = Mutation::RemoveRows {
        block: b.epics.clone(),
        rows: vec![b.themes[0].clone(), b.themes[2].clone()],
    };
    let gone = apply(&mut b.w, gone).unwrap().action;
    assert_eq!(unlinked(&mut b), [&rows[..2], &rows[3..]].concat());
    let set = Mutation::SetRows {
        block: table.clone(),
        sets: vec![
            (
                vec![rows[0].clone(), rows[3].clone()],
                vec![(epic.clone(), live.clone())],
            ),
            (vec![rows[2].clone()], vec![(epic.clone(), Empty)]),
        ],
        placed: None,
    };
    let set = apply(&mut b.w, set).unwrap().action;
    assert_eq!(unlinked(&mut b), rows[1..3]);
    let add = Mutation::AddRows {
        block: table,
        rows: vec![vec![(epic, live)], Vec::new()],
    };
    let Some(Created::Rows(added)) = apply(&mut b.w, add).unwrap().created else {
        panic!("two rows");
    };
    assert_eq!(unlinked(&mut b), [&rows[1..3], &added[1..]].concat());
    b.w.revert(&owner(), &[set]).unwrap();
    let left = [&rows[..2], &rows[3..], &added[1..]].concat();
    assert_eq!(unlinked(&mut b), left);
    b.w.revert(&owner(), &[gone]).unwrap();
    assert_eq!(unlinked(&mut b), [&rows[3..], &added[1..]].concat());
}

#[test]
fn a_board_splits_every_column_by_its_sub_group() {
    let mut b = board();
    b.add(Some(0), &[], &[]);
    b.add(Some(1), &[1], &[0, 1]);
    b.add(Some(1), &[0, 1], &[1]);
    b.add(Some(2), &[0], &[]);
    b.add(Some(1), &[1], &[]);
    let (epic, labels) = (b.epic.clone(), b.labels.clone());
    let found = b.within(open(&epic), 9);
    let heads: Vec<_> = found.groups.iter().map(|group| b.head(group)).collect();
    let heads: Vec<_> = heads.iter().map(|(name, n)| (name.as_str(), *n)).collect();
    assert_eq!(heads, [("Backlog", 1), ("In progress", 3), ("Done", 1)]);
    assert_eq!(found.left, 0);
    assert_eq!(
        b.lanes(&found),
        [
            lane(
                "Import and export",
                2,
                &[("In progress", 1, &[2]), ("Done", 1, &[3])]
            ),
            lane("Sign-in", 3, &[("In progress", 3, &[1, 2, 4])]),
            lane("None", 1, &[("Backlog", 1, &[0])]),
        ]
    );
    let found = b.within(open(&labels), 1);
    assert_eq!(
        b.lanes(&found),
        [
            lane("Export", 1, &[("In progress", 1, &[1])]),
            lane("Safari", 2, &[("In progress", 2, &[1])]),
            lane(
                "None",
                3,
                &[
                    ("Backlog", 1, &[0]),
                    ("In progress", 1, &[4]),
                    ("Done", 1, &[3])
                ]
            ),
        ]
    );
}

#[test]
fn a_folded_sub_group_and_a_hidden_column_are_counted_without_their_rows() {
    let mut b = board();
    b.add(Some(0), &[0], &[]);
    b.add(Some(1), &[0], &[]);
    b.add(Some(1), &[1], &[]);
    b.add(Some(1), &[], &[]);
    let asked = SubGrouping {
        folded: vec![b.theme(0)],
        hidden: vec![b.state(0)],
        most: 2,
        ..open(&b.epic)
    };
    b.add(Some(0), &[1], &[]);
    let found = b.within(asked, 9);
    assert_eq!(found.left, 1);
    assert_eq!(
        b.lanes(&found),
        [
            lane(
                "Import and export",
                2,
                &[("Backlog", 1, &[]), ("In progress", 1, &[])]
            ),
            lane(
                "Sign-in",
                2,
                &[("Backlog", 1, &[]), ("In progress", 1, &[2])]
            ),
        ]
    );
}

fn asks_for(field: &FieldId, value: &Cell) -> Filter {
    let matches = match value {
        Empty => Match::Empty,
        value => Match::Is(value.clone()),
    };
    Filter {
        field: field.clone(),
        matches,
    }
}

#[test]
fn every_cell_holds_what_the_two_filters_find() {
    let mut b = board();
    let done = field(&mut b.w, &b.table.clone(), "Urgent", FieldKind::Checkbox);
    let hours = field(&mut b.w, &b.table.clone(), "Hours", FieldKind::Number);
    let title = b.w.database(&b.table).unwrap().unwrap().fields[0]
        .id
        .clone();
    for at in 0..40_usize {
        let status = Some(at % 5).filter(|at| *at < 3);
        let epics: Vec<usize> = (0..2).filter(|epic| at >> epic & 1 == 1).collect();
        let labels: Vec<usize> = (0..2).filter(|label| at >> (label + 2) & 1 == 1).collect();
        let row = b.add(status, &epics, &labels);
        let table = b.table.clone();
        set_cell(&mut b.w, &table, &row, &done, Cell::Checkbox(at % 3 == 0));
        if at % 4 > 0 {
            set_cell(
                &mut b.w,
                &table,
                &row,
                &hours,
                Cell::Number((at % 4) as f64),
            );
            let name = Cell::Text(format!("Ticket {}", at % 7));
            set_cell(&mut b.w, &table, &row, &title, name);
        }
    }
    let fields = [
        b.status.clone(),
        b.labels.clone(),
        b.epic.clone(),
        done,
        hours,
        title,
    ];
    for group in &fields {
        for sub in fields.iter().filter(|sub| *sub != group) {
            let mut query = all();
            query.limit = 3;
            let found = b.w.sub_groups(&b.table, &query, group, &open(sub)).unwrap();
            let mut groups = b.w.groups(&b.table, &query, group).unwrap().groups;
            groups.iter_mut().for_each(|group| group.rows.clear());
            assert_eq!(found.groups, groups);
            let mut subs = b.w.groups(&b.table, &query, sub).unwrap().groups;
            subs.iter_mut().for_each(|group| group.rows.clear());
            subs.retain(|group| group.count > 0);
            subs.sort_by_key(|group| group.value == Empty);
            let heads: Vec<_> = found.subs.iter().map(|sub| sub.group.clone()).collect();
            assert_eq!(heads, subs);
            for lane in &found.subs {
                for (at, column) in groups.iter().enumerate() {
                    query.filters = vec![
                        asks_for(group, &column.value),
                        asks_for(sub, &lane.group.value),
                    ];
                    let expected = b.w.rows(&b.table, &query).unwrap();
                    let cell = lane.cells.iter().find(|cell| cell.at == at);
                    let held = cell.map_or((0, Vec::new()), |c| (c.count, c.rows.clone()));
                    assert_eq!(held, (expected.count, expected.rows));
                }
            }
        }
    }
}

#[test]
fn a_view_over_several_tables_splits_its_columns_too() {
    let mut b = board();
    let ticket = b.add(Some(1), &[1], &[]);
    let area = area(&mut b.w, "Support");
    let requests = table_in_area(&mut b.w, &area, "Requests");
    let status = field(&mut b.w, &requests, "Status", FieldKind::Select);
    let doing = option(&mut b.w, &requests, &status, "In progress");
    let epic = field(&mut b.w, &requests, "Epic", FieldKind::Link);
    set_field_link(&mut b.w, &requests, &epic, &b.epics);
    let request = row(&mut b.w, &requests);
    set_cell(&mut b.w, &requests, &request, &status, Select(doing));
    let themes = Links(vec![b.themes[0].clone(), b.themes[1].clone()]);
    set_cell(&mut b.w, &requests, &request, &epic, themes);
    let choose = Mutation::SetViewTables {
        page: b.page.clone(),
        view: b.view.clone(),
        tables: vec![b.table.clone(), requests],
    };
    apply(&mut b.w, choose).unwrap();
    let owner = Permission::Owner;
    let shown = b.w.joined_tables(&owner, &b.page, &b.view).unwrap();
    let column = |name: &str| {
        let mut columns = shown.columns.iter();
        columns
            .find(|c| c.field.name == name)
            .unwrap()
            .field
            .id
            .clone()
    };
    let (status, epic) = (column("Status"), column("Epic"));
    let sub = open(&epic);
    let asked = (&status, &sub);
    let found =
        b.w.joined_sub_groups(&owner, &b.page, &b.view, &all(), asked)
            .unwrap();
    let lanes: Vec<_> = found
        .subs
        .iter()
        .map(|sub| {
            let rows = sub.cells.iter().flat_map(|cell| &cell.rows);
            let rows: Vec<RowId> = rows.map(|row| row.row.id.clone()).collect();
            (sub.group.linked.as_ref().unwrap().name.as_str(), rows)
        })
        .collect();
    let expected = [
        ("Import and export", vec![request.clone()]),
        ("Sign-in", vec![ticket, request]),
    ];
    assert_eq!(lanes, expected);
}

#[test]
fn a_card_dropped_in_another_sub_group_changes_both_fields_in_one_step() {
    let mut b = board();
    let row = b.add(Some(0), &[0, 2], &[]);
    let before = (b.state(0), b.cell(&row, &b.epic.clone()));
    let to = |b: &Board, value: Cell| Regroup {
        field: b.epic.clone(),
        value,
        from: Some(b.theme(0)),
    };
    let sign_in = to(&b, b.theme(1));
    b.drop(&row, b.state(1), sign_in).unwrap();
    let (status, epic) = (b.status.clone(), b.epic.clone());
    let both = |b: &mut Board| (b.cell(&row, &status), b.cell(&row, &epic));
    let mut themes = b.themes.clone();
    themes.rotate_left(1);
    let Links(held) = both(&mut b).1 else {
        panic!("linked rows")
    };
    assert_eq!(held.len(), 2);
    assert!(held.iter().all(|held| themes[..2].contains(held)));
    assert_eq!(both(&mut b).0, b.state(1));
    b.w.undo(&owner()).unwrap();
    assert_eq!(both(&mut b), before);
    let none = to(&b, Empty);
    let refused = b.drop(&row, b.state(2), none);
    assert!(matches!(refused, Err(Error::Refused(_))));
    assert_eq!(both(&mut b), before);
}

#[test]
fn liq_tells_what_each_column_of_a_board_holds_and_its_limit() {
    let mut b = board();
    b.add(Some(1), &[0], &[]);
    b.add(Some(1), &[0], &[]);
    b.add(Some(2), &[], &[]);
    let (epic, doing) = (b.epic.clone(), b.state(1));
    b.limit(&doing, Some(1)).unwrap();
    b.sub_group(&epic).unwrap();
    let read = |b: &mut Board, actor: Actor| {
        let asked = json!({"table": b.table.to_string()});
        b.w.cli(actor, "table read", asked).unwrap().0["boards"].clone()
    };
    let shown = |b: &Board, name: &str, sub: Value, groups: Value| {
        json!([{
            "name": "Tickets",
            "view": b.view.to_string(),
            "tab": "Table",
            "group": name,
            "subGroup": sub,
            "groups": groups,
            "groupsLeft": 0,
            "incomplete": false,
        }])
    };
    let states = json!([
        {"value": "Backlog", "rows": 0},
        {"value": "In progress", "rows": 2, "limit": 1},
        {"value": "Done", "rows": 1},
    ]);
    let whole = shown(&b, "Status", json!("Epic"), states.clone());
    assert_eq!(read(&mut b, owner()), whole);
    let listed = json!({"view": b.view.to_string(), "tab": "Table", "limit": 1});
    let listed = b.w.cli(owner(), "view rows", listed).unwrap().0;
    let theme_id = b.themes[0].to_string();
    assert_eq!(listed["rows"][0]["group"], json!("In progress"));
    assert_eq!(listed["rows"][0]["subGroup"], json!([theme_id]));
    let grants = [Target::Page(b.page.clone()), Target::Table(b.table.clone())];
    let grants = grants.map(|target| Grant {
        target,
        allows: Allows {
            read: true,
            ..Allows::default()
        },
    });
    let narrow = role(&mut b.w, grants.into(), Vec::new());
    allow_role(&mut b.w, narrow);
    let scribe = AgentProfileId::new("scribe");
    let scribe =
        b.w.agent_actor("desk", "t", Some(&scribe), &mut Vec::new())
            .unwrap();
    let narrowed = shown(&b, "Status", Value::Null, states);
    assert_eq!(read(&mut b, scribe.clone()), narrowed);
    b.group(&epic).unwrap();
    let epics = json!([{"value": null, "rows": 1}, {"value": theme_id, "rows": 2}]);
    let whole = shown(&b, "Epic", Value::Null, epics);
    assert_eq!(read(&mut b, owner()), whole);
    b.empty_groups(&epic, true);
    assert_eq!(read(&mut b, scribe), json!([]));
}
