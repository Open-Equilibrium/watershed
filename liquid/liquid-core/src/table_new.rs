use serde::{Deserialize, Serialize};

use crate::store::Store;
use crate::workspace::Written;
use crate::{
    BlockId, Created, Error, FieldId, FieldKind, Layout, MAX_FIELDS, MAX_OPTIONS, Mutation, PageId,
    Place, Workspace,
};

const COLORS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldSetup {
    pub name: String,
    pub kind: FieldKind,
    pub several: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<BlockId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

impl FieldSetup {
    fn check(&self) -> Result<(), Error> {
        let holds = |kinds: &[FieldKind], given: bool| !given || kinds.contains(&self.kind);
        let fits = holds(&[FieldKind::Select, FieldKind::Link], self.several)
            && holds(&[FieldKind::Select], !self.options.is_empty())
            && holds(&[FieldKind::Link], self.table.is_some())
            && holds(&[FieldKind::Formula], self.formula.is_some())
            && holds(&[FieldKind::Id], self.prefix.is_some());
        if !fits {
            return Err(Error::WrongKind);
        }
        if self.options.len() > MAX_OPTIONS {
            return Err(Error::TooMany);
        }
        Ok(())
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn write_add_table_block(
        &mut self,
        page: &PageId,
        name: &str,
        fields: &[FieldSetup],
    ) -> Result<Written, Error> {
        if fields.iter().any(|field| field.formula.is_some()) {
            return Err(Error::WrongKind);
        }
        let mut written = Written::views(page);
        let last = self.views(page, 0, usize::MAX)?.pop();
        let add = Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: last.map(|view| view.id),
            name: name.to_owned(),
            layout: Layout::Table,
            id: None,
        };
        let created = self.step(&add, &mut written)?;
        let Some(Created::Block { block, .. }) = &created else {
            return Err(Error::NotFound);
        };
        let title = fields
            .iter()
            .position(|field| field.kind != FieldKind::Id && !field.kind.from_history());
        for (index, field) in fields.iter().enumerate() {
            if Some(index) == title {
                self.name_title(block, field, &mut written)?;
            } else {
                let place = if Some(index) < title {
                    Place::First
                } else {
                    Place::Last
                };
                self.new_field(block, field, place, &mut written)?;
            }
        }
        written.created = created;
        Ok(written)
    }

    fn name_title(
        &mut self,
        block: &BlockId,
        field: &FieldSetup,
        written: &mut Written,
    ) -> Result<(), Error> {
        if field.kind != FieldKind::Text {
            let told = "The first field is the row's title, so its kind is text.";
            return Err(Error::Refused(told.into()));
        }
        field.check()?;
        let database = self.database(block)?.ok_or(Error::NotFound)?;
        let title = database.title().ok_or(Error::NotFound)?;
        if title.name == field.name {
            return Ok(());
        }
        let rename = Mutation::RenameField {
            block: block.clone(),
            field: title.id.clone(),
            name: field.name.clone(),
        };
        self.step(&rename, written).map(drop)
    }

    pub(crate) fn write_add_fields(
        &mut self,
        block: &BlockId,
        fields: &[FieldSetup],
    ) -> Result<Written, Error> {
        if fields.is_empty() {
            return Err(Error::NoChange);
        }
        if fields.len() > MAX_FIELDS {
            return Err(Error::TooMany);
        }
        let mut written = crate::workspace_table::table_changed(block, None);
        let mut first = None;
        for field in fields {
            let made = self.new_field(block, field, Place::Last, &mut written)?;
            first.get_or_insert(made);
        }
        written.created = first.map(Created::Field);
        Ok(written)
    }

    fn new_field(
        &mut self,
        block: &BlockId,
        field: &FieldSetup,
        place: Place<FieldId>,
        written: &mut Written,
    ) -> Result<FieldId, Error> {
        field.check()?;
        let block = block.clone();
        let name = field.name.clone();
        let add = match &field.prefix {
            Some(prefix) => Mutation::AddIdField {
                block: block.clone(),
                place,
                name,
                prefix: prefix.clone(),
                numbers: None,
            },
            None => Mutation::AddField {
                block: block.clone(),
                place,
                name,
                kind: field.kind,
            },
        };
        let Some(Created::Field(made)) = self.step(&add, written)? else {
            return Err(Error::NotFound);
        };
        let mut then = Vec::new();
        if let Some(table) = &field.table {
            then.push(Mutation::SetFieldLink {
                block: block.clone(),
                field: made.clone(),
                table: Some(table.clone()),
            });
        }
        if let Some(formula) = &field.formula {
            then.push(Mutation::SetFieldFormula {
                block: block.clone(),
                field: made.clone(),
                formula: formula.clone(),
            });
        }
        if field.several {
            then.push(Mutation::SetFieldSeveral {
                block: block.clone(),
                field: made.clone(),
                several: true,
                rest: None,
            });
        }
        let options = field.options.iter().enumerate();
        then.extend(options.map(|(index, name)| Mutation::AddOption {
            block: block.clone(),
            field: made.clone(),
            name: name.clone(),
            color: (index % COLORS) as u8,
        }));
        for mutation in &then {
            self.step(mutation, written)?;
        }
        Ok(made)
    }
}
