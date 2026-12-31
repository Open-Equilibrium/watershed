use std::collections::BTreeMap;

use crate::inverse::Kept;
use crate::model;
use crate::revision::Known;
use crate::revision_hidden::{Spot, spot};
use crate::store::Store;
use crate::told_name::quoted;
use crate::{Action, BlockId, Document, Error, FieldId, Permission, RowId, Workspace};

const ROWS_NAMED: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaysWhy {
    Changed,
    Rewritten,
    AddedTo,
    Moved,
    Filled,
    Purged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stays {
    pub what: String,
    pub why: StaysWhy,
    pub count: usize,
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn left_out(&mut self, action: &Action, why: StaysWhy) -> Result<Stays, Error> {
        let titles = self.page_titles()?;
        let known = &mut Known::default();
        Ok(Stays {
            what: self.title(&Permission::Owner, &action.operation, &titles, known),
            why,
            count: 1,
        })
    }

    pub(crate) fn stays(&mut self, kept: &[Kept]) -> Result<Vec<Stays>, Error> {
        let mut stays = Vec::new();
        for kept in kept {
            let mut others = kept.cells.len();
            let place = match &kept.document {
                on @ (Document::Page(_) | Document::Comments(_)) => {
                    self.any_name(on).map(|name| format!("on {name}"))
                }
                on @ Document::Table(_) => self.any_name(on).map(|name| format!("in {name}")),
                holder => {
                    let mut named: BTreeMap<String, usize> = BTreeMap::new();
                    for (at, _) in &kept.cells {
                        let path: Vec<String> = at.split(' ').map(str::to_owned).collect();
                        if let Some(Spot::Document(on)) = spot(holder, &path)
                            && let Some(name) = self.any_name(&on)
                        {
                            *named.entry(name).or_default() += 1;
                            others -= 1;
                        }
                    }
                    stays.extend(named.into_iter().map(|(what, count)| Stays {
                        what,
                        why: StaysWhy::Changed,
                        count,
                    }));
                    None
                }
            };
            let place = place.map_or_else(String::new, |place| format!(" {place}"));
            let mut fields: BTreeMap<FieldId, Vec<RowId>> = BTreeMap::new();
            if let Document::Table(table) = &kept.document
                && self.database(table)?.is_some()
            {
                let index = self.table_index(table)?.1;
                for (at, field) in &kept.cells {
                    let row = RowId::stored(at);
                    if index.at(&row).is_some() {
                        fields.entry(FieldId::stored(field)).or_default().push(row);
                        others -= 1;
                    }
                }
                self.stays_in(table, fields, &place, &mut stays)?;
            }
            let counted = |count: usize, one: &str, many: &str| match count {
                1 => format!("{one}{place}"),
                count => format!("{count} {many}{place}"),
            };
            let more = [
                (others, StaysWhy::Changed, "A value", "values"),
                (kept.texts, StaysWhy::Rewritten, "Text", "texts"),
                (kept.blocks, StaysWhy::AddedTo, "A Block", "Blocks"),
            ];
            let more = more.into_iter().filter(|(count, ..)| *count > 0);
            stays.extend(more.map(|(count, why, one, many)| Stays {
                what: counted(count, one, many),
                why,
                count,
            }));
        }
        Ok(stays)
    }

    fn any_name(&mut self, document: &Document) -> Option<String> {
        let name = match document {
            Document::Page(page) | Document::Comments(page) => {
                let title = self.any_page(page).map(|(_, title)| title);
                title.or_else(|| self.row_page_title(page).ok().flatten())
            }
            Document::Table(table) => self.any_table_name(table),
            Document::Source(source) => self.any_source_name(source),
            _ => {
                let (holder, entry) = self.holder_of(document).ok()??;
                model::string(self.doc(&holder).ok()?, &entry, model::NAME)
            }
        };
        name.map(|name| quoted(&name))
    }

    fn stays_in(
        &mut self,
        table: &BlockId,
        fields: BTreeMap<FieldId, Vec<RowId>>,
        place: &str,
        stays: &mut Vec<Stays>,
    ) -> Result<(), Error> {
        let known = self.database(table)?;
        for (field, rows) in fields {
            let name = known.as_ref().and_then(|known| known.field(&field).ok());
            let Some(name) = name.map(|field| field.name.clone()) else {
                continue;
            };
            let named = if rows.len() > ROWS_NAMED {
                format!("{} rows", rows.len())
            } else {
                let mut names = Vec::new();
                for row in &rows {
                    names.push(quoted(&self.row_title(table, row)?));
                }
                listed(&names)
            };
            stays.push(Stays {
                what: format!("{} of {named}{place}", quoted(&name)),
                why: StaysWhy::Changed,
                count: rows.len(),
            });
        }
        Ok(())
    }
}
