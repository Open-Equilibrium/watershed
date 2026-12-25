use liquid_core::{
    ActionId, Actor, BlockId, Cell, Created, FieldId, FieldKind, Mutation, OptionId, Origin,
    PageId, Place, Request, RowId, Template, WorkTaken,
};

use super::*;

pub struct Desk {
    pub w: Workspace,
    pub page: PageId,
    pub table: BlockId,
    pub name: FieldId,
    pub rows: Vec<RowId>,
    pub agent: Actor,
}

impl Desk {
    pub fn new() -> Self {
        let (mut w, _, page) = private_page("Launch");
        let (table, _) = table(&mut w, &page, "Tasks");
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let rows = ["Press kit", "Pricing", "Beta"].map(|title| {
            let added = row(&mut w, &table);
            set_cell(&mut w, &table, &added, &name, text(title));
            added
        });
        let agent = scribe(&mut w, Template::CanEdit);
        Self {
            w,
            page,
            table,
            name,
            rows: rows.into(),
            agent,
        }
    }

    pub fn act(&mut self, mutation: Mutation) -> (ActionId, Option<Created>) {
        let applied = self.w.apply(Request {
            actor: self.agent.clone(),
            origin: Origin::Cli,
            mutation,
        });
        let applied = applied.unwrap();
        (applied.action, applied.created)
    }

    pub fn person(&mut self, mutation: Mutation) {
        apply(&mut self.w, mutation).unwrap();
    }

    pub fn add_field(&mut self, name: &str, kind: FieldKind) -> (ActionId, FieldId) {
        let add = Mutation::AddField {
            block: self.table.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        };
        let (action, Some(Created::Field(field))) = self.act(add) else {
            panic!("a field")
        };
        (action, field)
    }

    pub fn add_option(&mut self, field: &FieldId, name: &str) -> (ActionId, OptionId) {
        let add = Mutation::AddOption {
            block: self.table.clone(),
            field: field.clone(),
            name: name.into(),
            color: 1,
        };
        let (action, Some(Created::Option(option))) = self.act(add) else {
            panic!("an option")
        };
        (action, option)
    }

    pub fn set(&self, row: usize, field: &FieldId, value: Cell) -> Mutation {
        Mutation::SetCell {
            block: self.table.clone(),
            row: self.rows[row].clone(),
            field: field.clone(),
            value,
        }
    }

    pub fn cells(&mut self, field: &FieldId) -> Vec<Cell> {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        let cells = rows.iter().map(|row| row.cell(field).cloned());
        cells.map(|cell| cell.unwrap_or(Cell::Empty)).collect()
    }

    pub fn fields(&mut self) -> Vec<String> {
        let read = self.w.database(&self.table).unwrap().unwrap();
        read.fields.into_iter().map(|field| field.name).collect()
    }

    pub fn work(&mut self, id: &ActionId) -> Option<WorkTaken> {
        let ids = std::slice::from_ref(id);
        self.w.work_reverted_with(ids).unwrap()
    }

    pub fn pending(&mut self) -> Vec<ActionId> {
        let pending = self.w.to_review().unwrap().into_iter();
        pending.map(|pending| pending.action).collect()
    }
}

pub fn text(value: &str) -> Cell {
    Cell::Text(value.into())
}
