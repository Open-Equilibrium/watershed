use std::collections::{BTreeMap, HashMap, HashSet};

use sha2::{Digest, Sha256};

use crate::paste_fit::{Column, Fit, Linked, Names};
use crate::store::Store;
use crate::{
    BlockId, Error, FieldId, Outside, PasteMisfit, PasteQuestion, PasteReport, Permission,
    RangeRow, Region, RowId, Workspace, database,
};

const EXAMPLES: usize = 3;

pub(crate) struct Plan {
    pub(crate) columns: Vec<Column>,
    pub(crate) targets: Vec<Option<RangeRow>>,
    pub(crate) placed: Vec<Placed>,
    pub(crate) misses: Vec<Misses>,
    pub(crate) links: HashMap<BlockId, Names>,
    pub(crate) counts: PasteReport,
    pub(crate) asked: String,
}

pub(crate) struct Placed {
    pub(crate) column: usize,
    pub(crate) row: usize,
    pub(crate) fit: Fit,
    pub(crate) text: String,
    pub(crate) outside: Option<Outside>,
}

pub(crate) struct Misses {
    pub(crate) column: usize,
    pub(crate) problem: PasteMisfit,
    pub(crate) name: Option<String>,
    pub(crate) texts: Vec<String>,
    pub(crate) count: usize,
}

impl Plan {
    pub(crate) fn missed_rows(&self) -> HashSet<usize> {
        let missed = self.placed.iter().filter(|placed| match &placed.fit {
            Fit::Cell(_) => false,
            Fit::Not(_) => true,
            Fit::Rows(linked) => linked.iter().any(|it| !matches!(it, Linked::Row(_))),
        });
        missed.map(|placed| placed.row).collect()
    }

    pub(crate) fn questions<S: Store>(
        &mut self,
        workspace: &mut Workspace<S>,
    ) -> Result<Vec<PasteQuestion>, Error> {
        let mut found: BTreeMap<(usize, u8, String), Misses> = BTreeMap::new();
        let mut miss = |column,
                        (order, name): (u8, Option<&str>),
                        text: &str,
                        problem: &dyn Fn() -> PasteMisfit| {
            let key = (column, order, name.unwrap_or_default().to_owned());
            let misses = found.entry(key).or_insert_with(|| Misses {
                column,
                problem: problem(),
                name: name.map(str::to_owned),
                texts: Vec::new(),
                count: 0,
            });
            misses.count += 1;
            misses.texts.push(text.to_owned());
        };
        for placed in &self.placed {
            match &placed.fit {
                Fit::Cell(_) => {}
                Fit::Not(problem) => {
                    let order = match problem {
                        PasteMisfit::NoNumber => 0,
                        PasteMisfit::OtherCurrency => 1,
                        PasteMisfit::NoDate => 2,
                        PasteMisfit::NoCheck => 3,
                        PasteMisfit::TooManyOptions => 4,
                        PasteMisfit::TooManyValues => 5,
                        PasteMisfit::FromOutside => 6,
                        _ => 7,
                    };
                    let text = placed.text.trim();
                    miss(placed.column, (order, None), text, &|| problem.clone());
                }
                Fit::Rows(linked) => {
                    let link = self.columns[placed.column].field.link.as_ref();
                    let Some(names) = link.and_then(|table| self.links.get(table)) else {
                        continue;
                    };
                    for linked in linked {
                        let table = || names.table.clone();
                        match linked {
                            Linked::Row(_) => {}
                            Linked::Missing(name) => {
                                miss(placed.column, (8, None), name, &|| PasteMisfit::Missing {
                                    table: table(),
                                    may_add: names.title.is_some(),
                                });
                            }
                            Linked::Several(name) => {
                                let rows = || {
                                    let rows = names.find(name).iter();
                                    rows.map(|row| (row.clone(), String::new())).collect()
                                };
                                miss(placed.column, (9, Some(name)), name, &|| {
                                    PasteMisfit::Several {
                                        table: table(),
                                        rows: rows(),
                                    }
                                });
                            }
                        }
                    }
                }
            }
        }
        self.misses = found.into_values().collect();
        let mut questions = Vec::with_capacity(self.misses.len());
        for misses in &mut self.misses {
            let mut seen = HashSet::new();
            misses.texts.retain(|text| seen.insert(text.clone()));
            let column = &self.columns[misses.column];
            let mut as_text = column.as_text.clone();
            if let PasteMisfit::Missing { .. } | PasteMisfit::Several { .. } = misses.problem {
                as_text = None;
            }
            if let (PasteMisfit::Several { rows, .. }, Some(table)) =
                (&mut misses.problem, &column.field.link)
            {
                for (row, label) in rows {
                    *label = workspace.row_label(table, row)?;
                }
            }
            questions.push(PasteQuestion {
                field: column.field.name.clone(),
                problem: misses.problem.clone(),
                count: match misses.problem {
                    PasteMisfit::Missing { .. } => misses.texts.len(),
                    _ => misses.count,
                },
                examples: misses.texts.iter().take(EXAMPLES).cloned().collect(),
                as_text,
            });
        }
        Ok(questions)
    }

    pub(crate) fn digest(&self, region: &Region, questions: &[PasteQuestion]) -> String {
        let mut digest = Sha256::new();
        let mut add = |part: &str| {
            digest.update(part.len().to_le_bytes());
            digest.update(part.as_bytes());
        };
        for Column {
            field,
            added,
            options,
            ..
        } in &self.columns
        {
            if !added {
                add(field.id.as_str());
            }
            add(&format!(
                "{} {:?} {} {:?} {:?}",
                field.name, field.kind, field.several, field.link, field.format
            ));
            options.iter().for_each(|option| add(&option.name));
        }
        for target in &self.targets {
            add(target.as_ref().map_or("new", |target| target.row.as_str()));
        }
        for placed in &self.placed {
            add(&placed.text);
        }
        add(&format!("{questions:?} {:?}", region));
        let bytes = digest.finalize();
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn row_label(&mut self, table: &BlockId, row: &RowId) -> Result<String, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        let (_, index) = self.table_index(table)?;
        let only = std::slice::from_ref(row);
        let mut rows = crate::database_query::search_rows(index, &live, Some(only));
        self.finish_rows(&Permission::Owner, table, &mut rows)?;
        let Some(row) = rows.first() else {
            return Err(Error::NotFound);
        };
        let shown = database.fields.iter().filter_map(|field| {
            let linked = row.links.iter().find(|(id, _)| *id == field.id);
            let text = match linked {
                Some((_, linked)) => database::joined(linked),
                None => row.cell(&field.id)?.text(field),
            };
            (!text.trim().is_empty()).then_some(text)
        });
        Ok(shown.take(EXAMPLES).collect::<Vec<_>>().join(", "))
    }
}
