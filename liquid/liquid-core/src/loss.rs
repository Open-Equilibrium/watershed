use std::cell::LazyCell;
use std::collections::HashMap;
use std::io;

use sha2::{Digest, Sha256};

use crate::automation::fill;
use crate::dry_run::Made;
use crate::store::Store;
use crate::values;
use crate::{
    BlockId, Cell, Error, Field, FieldId, FieldKind, Mutation, OptionId, Proposal, Row, RowId,
    Workspace, database,
};

const SHOWN: usize = 5;
const UNNAMED: &str = "Untitled";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub title: String,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldLoss {
    pub table: BlockId,
    pub name: String,
    pub kind: Option<FieldKind>,
    pub links: bool,
    pub formula: bool,
    pub rows: usize,
    pub shown: Vec<Lost>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    pub fields: Vec<FieldLoss>,
    pub mark: String,
}

#[derive(serde::Serialize)]
pub(crate) struct Altered {
    pub(crate) row: RowId,
    pub(crate) held: Vec<String>,
    pub(crate) from: String,
    pub(crate) to: String,
}

#[derive(Default)]
struct Told {
    fields: Vec<FieldLoss>,
    hasher: Sha256,
}

struct Hashed<'a>(&'a mut Sha256);

impl io::Write for Hashed<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Told {
    fn loss(self) -> Option<Loss> {
        let mark = self.hasher.finalize();
        (!self.fields.is_empty()).then(|| Loss {
            fields: self.fields,
            mark: mark.iter().map(|byte| format!("{byte:02x}")).collect(),
        })
    }
}

pub(crate) fn shown(name: &str) -> &str {
    if name.is_empty() { UNNAMED } else { name }
}

pub(crate) fn named<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    names.into_iter().map(shown).collect()
}

pub(crate) fn may_lose(mutation: &Mutation) -> bool {
    matches!(
        mutation,
        Mutation::SetFieldKind { .. }
            | Mutation::SetFieldSeveral { several: false, .. }
            | Mutation::SetFieldLink { .. }
            | Mutation::SetFieldFormula { .. }
    )
}

fn altered(field: &Field, row: Row, keeps_first: bool) -> Altered {
    let links = row.links.iter().filter(|(id, _)| *id == field.id);
    let links: Vec<_> = links.flat_map(|(_, rows)| rows).collect();
    let options = match row.cell(&field.id) {
        Some(Cell::Options(options)) => options.as_slice(),
        _ => &[],
    };
    let ids = links.iter().map(|link| link.id.as_str());
    let ids = ids.chain(options.iter().map(OptionId::as_str));
    let names = links.iter().map(|link| link.name.as_str());
    let names = named(names.chain(field.names_of(options)));
    let first = names.first().filter(|_| keeps_first).copied();
    Altered {
        held: ids.map(str::to_owned).collect(),
        from: values::join_names(names.iter().copied()),
        to: first.unwrap_or_default().to_owned(),
        row: row.id.clone(),
    }
}

impl<S: Store> Workspace<S> {
    fn narrowed(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        keeps_rest: bool,
    ) -> Result<Vec<Altered>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let known = database.field(field)?;
        let kept = keeps_rest && known.kind != FieldKind::Link;
        if !known.several || !values::holds_values(known.kind) || kept {
            return Ok(Vec::new());
        }
        let crowded = self.holding(table, field, 2, (0, usize::MAX))?.shown;
        let narrowed = crowded.into_iter().map(|row| altered(known, row, true));
        Ok(narrowed.collect())
    }

    fn unlinked(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        target: Option<&BlockId>,
    ) -> Result<Vec<Altered>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let known = database.field(field)?;
        if known.kind != FieldKind::Link || known.link.as_ref() == target {
            return Ok(Vec::new());
        }
        let linking = self.holding(table, field, 1, (0, usize::MAX))?.shown;
        let unlinked = linking.into_iter().map(|row| altered(known, row, false));
        Ok(unlinked.collect())
    }

    fn altered_by(&mut self, mutation: &Mutation) -> Result<Vec<Altered>, Error> {
        match mutation {
            Mutation::SetFieldKind {
                block,
                field,
                kind,
                several,
            } => {
                let (doc, index) = self.table_index(block)?;
                database::altered(doc, index, block, field, (*kind, *several))
            }
            Mutation::SetFieldSeveral {
                block,
                field,
                several: false,
                rest,
            } => self.narrowed(block, field, rest.is_some()),
            Mutation::SetFieldLink {
                block,
                field,
                table,
            } => self.unlinked(block, field, table.as_ref()),
            _ => Ok(Vec::new()),
        }
    }

    fn formula_loss(
        &mut self,
        (table, field): (&BlockId, &FieldId),
        (was, now): (&str, &str),
    ) -> Result<FieldLoss, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let used = |id: &FieldId| [was, now].iter().any(|text| text.contains(id.as_str()));
        let mut names: HashMap<String, String> = HashMap::new();
        for link in database.fields.iter().filter(|field| used(&field.id)) {
            if let Some(target) = &link.link {
                let linked = self.database(target)?.map(|linked| linked.fields);
                let linked = linked.into_iter().flatten();
                names.extend(linked.map(|field| (field.id.to_string(), field.name)));
            }
        }
        let own = database.fields.iter();
        names.extend(own.map(|field| (field.id.to_string(), field.name.clone())));
        let told = |formula: &str| {
            fill(formula, |id| {
                format!("{{{}}}", names.get(id).map_or("#REF!", |name| shown(name)))
            })
        };
        Ok(FieldLoss {
            table: table.clone(),
            name: database.field(field)?.name.clone(),
            kind: None,
            links: false,
            formula: true,
            rows: 1,
            shown: vec![Lost {
                title: String::new(),
                from: told(was),
                to: told(now),
            }],
        })
    }

    fn replaced_formula(&mut self, mutation: &Mutation) -> Result<Option<String>, Error> {
        let Mutation::SetFieldFormula {
            block,
            field,
            formula,
        } = mutation
        else {
            return Ok(None);
        };
        let database = self.database(block)?.ok_or(Error::NotFound)?;
        let known = &database.field(field)?.formula;
        Ok((!known.is_empty() && known != formula).then(|| known.clone()))
    }

    pub(crate) fn loses(&mut self, mutation: &Mutation) -> Result<bool, Error> {
        Ok(self.replaced_formula(mutation)?.is_some() || !self.altered_by(mutation)?.is_empty())
    }

    fn field_loss(
        &mut self,
        mutation: &Mutation,
        made: &Made,
        told: &mut Told,
    ) -> Result<(), Error> {
        let known = LazyCell::new(|| {
            let made = made.iter();
            made.map(|(proposed, row)| (row.as_str(), proposed.as_str()))
                .collect::<HashMap<&str, &str>>()
        });
        let proposed = |id: &str| known.get(id).copied().unwrap_or(id).to_owned();
        let was = match self.replaced_formula(mutation) {
            Err(Error::NotFound) => return Ok(()),
            was => was?,
        };
        if let (
            Some(was),
            Mutation::SetFieldFormula {
                block,
                field,
                formula,
            },
        ) = (was, mutation)
        {
            let held = fill(&was, |id| format!("{{{}}}", proposed(id)));
            let loss = self.formula_loss((block, field), (&was, formula))?;
            let shown: Vec<_> = loss
                .shown
                .iter()
                .map(|lost| (&lost.from, &lost.to))
                .collect();
            let mut hasher = Hashed(&mut told.hasher);
            serde_json::to_writer(&mut hasher, &(mutation, held, shown))
                .map_err(|_| Error::WrongKind)?;
            told.fields.push(loss);
            return Ok(());
        }
        let (Mutation::SetFieldKind { block, field, .. }
        | Mutation::SetFieldSeveral { block, field, .. }
        | Mutation::SetFieldLink { block, field, .. }) = mutation
        else {
            return Ok(());
        };
        let altered = match self.altered_by(mutation) {
            Err(Error::NotFound) => return Ok(()),
            altered => altered?,
        };
        if altered.is_empty() {
            return Ok(());
        }
        let mut hasher = Hashed(&mut told.hasher);
        serde_json::to_writer(&mut hasher, mutation).map_err(|_| Error::WrongKind)?;
        for altered in &altered {
            let held: Vec<_> = altered.held.iter().map(|id| proposed(id)).collect();
            let named = (
                proposed(altered.row.as_str()),
                held,
                &altered.from,
                &altered.to,
            );
            serde_json::to_writer(&mut hasher, &named).map_err(|_| Error::WrongKind)?;
        }
        let rows = altered.len();
        let mut shown = Vec::new();
        for Altered { row, from, to, .. } in altered.into_iter().take(SHOWN) {
            let title = self.row_title(block, &row)?;
            shown.push(Lost { title, from, to });
        }
        let database = self.database(block)?.ok_or(Error::NotFound)?;
        told.fields.push(FieldLoss {
            table: block.clone(),
            name: database.field(field)?.name.clone(),
            kind: match mutation {
                Mutation::SetFieldKind { kind, .. } => Some(*kind),
                _ => None,
            },
            links: matches!(mutation, Mutation::SetFieldLink { .. }),
            formula: false,
            rows,
            shown,
        });
        Ok(())
    }

    pub(crate) fn losses(&mut self, changes: &[Mutation]) -> Result<Vec<FieldLoss>, Error> {
        let mut told = Told::default();
        for change in changes {
            self.field_loss(change, &Made::new(), &mut told)?;
        }
        Ok(told.fields)
    }

    pub fn proposed_loss(&mut self, proposal: &Proposal) -> Result<Option<Loss>, Error> {
        let steps = &proposal.steps;
        let Some(last) = steps.iter().rposition(|step| may_lose(&step.mutation)) else {
            return Ok(None);
        };
        let (before, last) = (&steps[..last], &steps[last].mutation);
        let mut told = Told::default();
        if before.is_empty() {
            self.field_loss(last, &Made::new(), &mut told)?;
            return Ok(told.loss());
        }
        let ran = self.dry_run(
            before,
            &mut told,
            Self::field_loss,
            |workspace, told, staged| workspace.field_loss(last, &staged.made, told),
        );
        match ran {
            Ok(()) => Ok(told.loss()),
            Err(error @ (Error::Storage(_) | Error::Document(_) | Error::Random)) => Err(error),
            Err(_) => Ok(None),
        }
    }
}
