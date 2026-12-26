use serde_json::json;

use super::*;
use crate::database::{self, Index};
use crate::{
    AddressKind, Cell, Conversion, Field, FieldId, FieldMove, GroupUnit, Match, NumberFormat,
    NumberStyle, RowId, RowQuery, Sort,
};

const HELD: [&str; 5] = [
    "https://adler.example/hours",
    "ask Ben",
    "01010",
    " +43 664 555 0181 ",
    "",
];

struct Contacts {
    shown: Shown,
    field: FieldId,
}

fn add_field(shown: &mut Shown, name: &str, kind: FieldKind) -> FieldId {
    let add = Mutation::AddField {
        block: shown.tables[0].clone(),
        place: Place::Last,
        name: name.into(),
        kind,
    };
    match created(&mut shown.workspace, add) {
        Created::Field(field) => field,
        other => panic!("a field, not {other:?}"),
    }
}

fn add_row(shown: &mut Shown, field: &FieldId, cell: Cell) -> RowId {
    let add = Mutation::AddRow {
        block: shown.tables[0].clone(),
        place: Place::Last,
        cells: vec![(field.clone(), cell)],
    };
    match created(&mut shown.workspace, add) {
        Created::Row(row) => row,
        other => panic!("a row, not {other:?}"),
    }
}

fn sorted(field: &FieldId) -> RowQuery {
    RowQuery {
        sorts: vec![Sort {
            field: field.clone(),
            descending: false,
        }],
        filters: vec![crate::Filter {
            field: field.clone(),
            matches: Match::NotEmpty,
        }],
        unit: GroupUnit::default(),
        within: Vec::new(),
        start: 0,
        limit: usize::MAX,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    }
}

impl Contacts {
    fn new(kind: FieldKind, cells: impl IntoIterator<Item = Cell>) -> Self {
        let mut shown = view_over(2);
        let field = add_field(&mut shown, "Reach", kind);
        for cell in cells {
            add_row(&mut shown, &field, cell);
        }
        Self { shown, field }
    }

    fn table(&self) -> BlockId {
        self.shown.tables[0].clone()
    }

    fn read(&mut self) -> Field {
        let table = self.table();
        let database = self.shown.workspace.database(&table).unwrap().unwrap();
        database.field(&self.field).unwrap().clone()
    }

    fn told(&mut self) -> Vec<Option<Cell>> {
        let (table, asked) = (self.table(), sorted(&self.field));
        let rows = self.shown.workspace.rows(&table, &asked).unwrap().rows;
        let cell = |row: &crate::Row| row.cell(&self.field).cloned();
        rows.iter().map(cell).collect()
    }

    fn address(&mut self, address: AddressKind) -> Result<Applied, Error> {
        let set = Mutation::SetFieldAddress {
            block: self.table(),
            field: self.field.clone(),
            address,
        };
        apply(&mut self.shown.workspace, set)
    }

    fn kind(&mut self, kind: FieldKind) -> Result<Applied, Error> {
        let set = Mutation::SetFieldKind {
            block: self.table(),
            field: self.field.clone(),
            kind,
            several: false,
        };
        apply(&mut self.shown.workspace, set)
    }

    fn liq_kind(&mut self) -> String {
        let owner = Actor::Person(PersonId::new("benni"));
        let table = json!({"table": self.table().to_string()});
        let read = self.shown.workspace.cli(owner, "table read", table);
        let fields = read.unwrap().0["fields"].clone();
        let mut named = fields.as_array().unwrap().iter();
        let own = named.rfind(|field| field["name"] == "Reach");
        own.unwrap()["kind"].as_str().unwrap().to_owned()
    }
}

#[test]
fn text_becomes_an_address_and_text_again_without_changing_a_value() {
    let mut contacts = Contacts::new(FieldKind::Text, HELD.map(|text| Cell::Text(text.into())));
    let before = contacts.told();
    for (address, name) in [
        (AddressKind::Url, "url"),
        (AddressKind::Email, "email"),
        (AddressKind::Phone, "phone"),
    ] {
        contacts.address(address).unwrap();
        contacts.shown = contacts.shown.reopened(|_| {});
        let field = contacts.read();
        assert_eq!(field.kind, FieldKind::Text);
        assert_eq!(field.format.address(), Some(address));
        assert_eq!(
            (contacts.told(), contacts.liq_kind()),
            (before.clone(), name.into())
        );
        assert_eq!(contacts.address(address).unwrap_err(), Error::NoChange);
    }
    contacts.kind(FieldKind::Text).unwrap();
    assert_eq!(contacts.read().format, NumberFormat::default());
    assert_eq!(
        (contacts.told(), contacts.liq_kind()),
        (before, "text".into())
    );
    assert_eq!(contacts.kind(FieldKind::Text).unwrap_err(), Error::NoChange);
    apply_undo(&mut contacts.shown.workspace);
    assert_eq!(contacts.liq_kind(), "phone");
}

#[test]
fn a_number_becomes_a_phone_number_in_one_step_and_leaves_it_as_a_plain_number() {
    let mut contacts = Contacts::new(FieldKind::Number, [15.0, 7.5].map(Cell::Number));
    let format = Mutation::SetFieldFormat {
        block: contacts.table(),
        field: contacts.field.clone(),
        format: NumberFormat {
            style: NumberStyle::Currency("EUR".into()),
            ..NumberFormat::default()
        },
    };
    apply(&mut contacts.shown.workspace, format).unwrap();
    let (before, held) = (contacts.read(), contacts.told());
    contacts.address(AddressKind::Phone).unwrap();
    let texts = ["15", "7.5"].map(|text| Some(Cell::Text(text.into())));
    assert_eq!(contacts.told(), texts);
    assert_eq!(contacts.liq_kind(), "phone");
    apply_undo(&mut contacts.shown.workspace);
    assert_eq!((contacts.read(), contacts.told()), (before, held));

    contacts.address(AddressKind::Phone).unwrap();
    contacts.kind(FieldKind::Number).unwrap();
    assert_eq!(contacts.read().format, NumberFormat::default());
    assert_eq!(
        contacts.told(),
        [7.5, 15.0].map(|number| Some(Cell::Number(number)))
    );
}

#[test]
fn only_what_can_be_text_becomes_an_address() {
    for kind in [FieldKind::File, FieldKind::Formula, FieldKind::Link] {
        let mut contacts = Contacts::new(kind, []);
        let before = contacts.read();
        assert_eq!(
            contacts.address(AddressKind::Url).unwrap_err(),
            Error::WrongKind
        );
        assert_eq!(contacts.read(), before);
    }
    for kind in [FieldKind::Number, FieldKind::Text] {
        let mut contacts = Contacts::new(kind, []);
        let address = kind == FieldKind::Number;
        let format = Mutation::SetFieldFormat {
            block: contacts.table(),
            field: contacts.field.clone(),
            format: match address {
                true => NumberFormat::of_address(AddressKind::Url),
                false => NumberFormat::default(),
            },
        };
        let set = apply(&mut contacts.shown.workspace, format);
        assert_eq!(set.unwrap_err(), Error::WrongKind);
    }
}

#[test]
fn a_field_that_another_device_made_a_number_meanwhile_is_no_address() {
    let mut contacts = Contacts::new(FieldKind::Text, []);
    contacts.read();
    let (table, field) = (contacts.table(), contacts.field.clone());
    let mut held = contacts.shown.workspace.docs.values_mut();
    let holds = |doc: &_| matches!(database::read(doc, &table), Ok(Some(_)));
    let loaded = held.find(|loaded| holds(&loaded.doc)).unwrap();
    let mut there = loaded.doc.fork();
    let here = &mut loaded.doc;
    let mut index = Index::read(here, &table).unwrap();
    database::set_address(here, &mut index, &table, &field, AddressKind::Email).unwrap();
    let mut index = Index::read(&there, &table).unwrap();
    let number = (FieldKind::Number, false);
    database::set_kind(&mut there, &mut index, &table, &field, number).unwrap();
    here.merge(&mut there).unwrap();
    let merged = database::live(here, &table).unwrap();
    let merged = merged.field(&field).unwrap();
    assert_eq!(
        (merged.kind, &merged.format),
        (FieldKind::Number, &NumberFormat::default())
    );
}

#[test]
fn a_moved_row_takes_its_address_field_along() {
    let mut contacts = Contacts::new(FieldKind::Text, HELD.map(|text| Cell::Text(text.into())));
    contacts.address(AddressKind::Email).unwrap();
    let (from, to) = (contacts.table(), contacts.shown.tables[1].clone());
    let rows = contacts
        .shown
        .workspace
        .row_ids(&from, &sorted(&contacts.field))
        .unwrap();
    let offer = contacts.shown.workspace.move_offer(&from, &rows, &to);
    let offered = offer.unwrap().fields.into_iter();
    let mut offered = offered.filter(|field| field.field == contacts.field);
    assert_eq!(offered.next().unwrap().address, Some(AddressKind::Email));
    let moved = Mutation::MoveRows {
        from,
        rows,
        to: to.clone(),
        fields: vec![(contacts.field.clone(), FieldMove::Add)],
        apart: false,
    };
    apply(&mut contacts.shown.workspace, moved).unwrap();
    let database = contacts.shown.workspace.database(&to).unwrap().unwrap();
    let landed = database.fields.iter().find(|field| field.name == "Reach");
    assert_eq!(landed.unwrap().format.address(), Some(AddressKind::Email));
}

#[test]
fn a_view_joins_an_address_with_text_and_adds_the_like_where_it_lacks() {
    let mut contacts = Contacts::new(FieldKind::Text, []);
    contacts.address(AddressKind::Phone).unwrap();
    let tables = contacts.shown.tables.clone();
    contacts.shown.choose(&tables).unwrap();
    let (page, view) = (contacts.shown.page.clone(), contacts.shown.view.clone());
    let reach = |workspace: &mut Workspace<Flaky>| {
        let joined = workspace.joined_tables(&Permission::Owner, &page, &view);
        let mut columns = joined.unwrap().columns.into_iter();
        columns.find(|column| column.field.name == "Reach").unwrap()
    };
    let workspace = &mut contacts.shown.workspace;
    let column = reach(workspace).field.id;
    let add = Mutation::AddColumn {
        page: page.clone(),
        view: view.clone(),
        tables: tables[1..].to_vec(),
        name: "Reach".into(),
        kind: FieldKind::Text,
        column: Some(column),
    };
    apply(workspace, add).unwrap();
    let fields = workspace.database(&tables[1]).unwrap().unwrap().fields;
    let own = fields.iter().find(|field| field.name == "Reach").unwrap();
    assert_eq!(own.format.address(), Some(AddressKind::Phone));

    contacts.kind(FieldKind::Text).unwrap();
    let joined = reach(&mut contacts.shown.workspace);
    assert_eq!((joined.members.len(), joined.check), (2, false));
}

#[test]
fn an_address_that_becomes_a_number_says_what_does_not_fit() {
    let held = [HELD[0], "1010", HELD[2], HELD[3], HELD[4]];
    let mut contacts = Contacts::new(FieldKind::Text, held.map(|text| Cell::Text(text.into())));
    contacts.address(AddressKind::Phone).unwrap();
    let (table, field) = (contacts.table(), contacts.field.clone());
    let workspace = &mut contacts.shown.workspace;
    let region = crate::Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    };
    let told = workspace.conversion(&table, &field, (FieldKind::Number, false), &region);
    let kept = [HELD[0], HELD[2], HELD[3]].map(str::to_owned).to_vec();
    let wanted = Conversion {
        values: 4,
        fitting: 1,
        kept,
    };
    assert_eq!(told.unwrap(), wanted);
}
