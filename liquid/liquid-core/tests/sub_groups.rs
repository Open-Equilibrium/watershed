#![allow(clippy::unwrap_used)]

mod common;

use automerge::AutoCommit;
use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, BlockId, Cell, Created, Document, Error, FieldId, FieldKind,
    Filter, Grant, Group, GroupLimit, HiddenGroup, Layout, Match, MemoryStore, Mutation, OptionId,
    PageId, Permission, Place, Regroup, RowId, RowQuery, Store, SubGrouping, SubGroups, TabId,
    TabSetup, Target, ViewId, Write,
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
    themes: [RowId; 3],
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
    let themes = themes.map(|title| titled(&mut w, &epics, title));
    let epic = field(&mut w, &table, "Epic", FieldKind::Link);
    let link = Mutation::SetFieldLink {
        block: table.clone(),
        field: epic.clone(),
        table: Some(epics.clone()),
    };
    apply(&mut w, link).unwrap();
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
    b.set(|page, view, tab| Mutation::SetTabLayout {
        page,
        view,
        tab,
        layout: Layout::Board,
    })
    .unwrap();
    b
}

impl Board {
    fn set(&mut self, change: impl Fn(PageId, ViewId, TabId) -> Mutation) -> Result<(), Error> {
        let change = change(self.page.clone(), self.view.clone(), self.tab.clone());
        apply(&mut self.w, change).map(|_| ())
    }

    fn setup(&mut self) -> TabSetup {
        let views = self.w.views(&self.page, 0, 9).unwrap();
        views[0].tabs[0].setup.clone()
    }

    fn group(&mut self, field: &FieldId) -> Result<(), Error> {
        self.set(|page, view, tab| Mutation::SetTabGroup {
            page,
            view,
            tab,
            group: Some(field.clone()),
        })
    }

    fn sub_group(&mut self, field: &FieldId) -> Result<(), Error> {
        self.set(|page, view, tab| Mutation::SetTabSubGroup {
            page,
            view,
            tab,
            group: Some(field.clone()),
        })
    }

    fn limit(&mut self, value: &Cell, rows: Option<u32>) -> Result<(), Error> {
        let field = self.status.clone();
        self.set(|page, view, tab| Mutation::SetTabLimit {
            page,
            view,
            tab,
            field: field.clone(),
            value: value.clone(),
            rows,
        })
    }

    fn empty_groups(&mut self, shown: bool) {
        self.set(|page, view, tab| Mutation::SetTabEmptyGroups {
            page,
            view,
            tab,
            shown,
        })
        .unwrap();
    }

    fn hide(&mut self, field: &FieldId, value: &Cell, hidden: bool) -> Result<(), Error> {
        self.set(|page, view, tab| Mutation::SetTabHidden {
            page,
            view,
            tab,
            field: field.clone(),
            value: value.clone(),
            hidden,
        })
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
    b.group(&labels).unwrap();
    let setup = b.setup();
    assert_eq!((setup.group, setup.sub_group), (Some(labels), None));
    b.group(&epic).unwrap();
    assert_eq!(b.setup().group, Some(epic));
}

#[test]
fn every_kind_of_group_folds_and_a_sub_group_folds_by_itself() {
    let mut b = board();
    let (epic, folded) = (b.epic.clone(), vec![b.state(0)]);
    let apart = vec![b.theme(1), Empty];
    b.sub_group(&epic).unwrap();
    b.set(|page, view, tab| Mutation::SetTabFolded {
        page,
        view,
        tab,
        folded: folded.clone(),
    })
    .unwrap();
    b.set(|page, view, tab| Mutation::SetTabSubFolded {
        page,
        view,
        tab,
        folded: apart.clone(),
    })
    .unwrap();
    let setup = b.setup();
    assert_eq!((setup.folded, setup.sub_folded), (folded, apart));
    for value in [
        Cell::Text("Lisbon".into()),
        Cell::Number(4.0),
        Cell::Date("2026-12-01".into()),
    ] {
        b.set(|page, view, tab| Mutation::SetTabFolded {
            page,
            view,
            tab,
            folded: vec![value.clone()],
        })
        .unwrap();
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
fn a_tab_shows_empty_groups_until_it_groups_by_another_field() {
    let mut b = board();
    b.add(Some(0), &[0], &[]);
    let (epic, status) = (b.epic.clone(), b.status.clone());
    b.group(&epic).unwrap();
    assert_eq!(b.setup().empty_groups, None);
    b.empty_groups(true);
    assert_eq!(b.group(&epic), Err(Error::NoChange));
    assert_eq!(b.setup().empty_groups, Some(true));
    let asked = json!({"table": b.table.to_string()});
    let read = b.w.cli(owner(), "table read", asked).unwrap().0;
    let rows = read["boards"][0]["groups"].as_array().unwrap().iter();
    let rows: Vec<_> = rows.map(|group| group["rows"].as_u64().unwrap()).collect();
    assert_eq!(rows, [1, 0, 0]);
    b.group(&status).unwrap();
    assert_eq!(b.setup().empty_groups, None);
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
fn a_group_shown_again_is_no_longer_folded() {
    let mut b = board();
    let (status, doing) = (b.status.clone(), b.state(1));
    let folded = [b.state(0), doing.clone()];
    b.set(|page, view, tab| Mutation::SetTabFolded {
        page,
        view,
        tab,
        folded: folded.to_vec(),
    })
    .unwrap();
    b.hide(&status, &doing, false).unwrap();
    assert_eq!(b.setup().folded, folded[..1]);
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
    let link = Mutation::SetFieldLink {
        block: requests.clone(),
        field: epic.clone(),
        table: Some(b.epics.clone()),
    };
    apply(&mut b.w, link).unwrap();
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
    b.empty_groups(true);
    assert_eq!(read(&mut b, scribe), json!([]));
}
