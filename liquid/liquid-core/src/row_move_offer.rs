use std::collections::HashSet;

use crate::database::Database;
use crate::joined::{self, Joined, Member, plain};
use crate::row_move::{self, carried, fits, leaves_nothing};
use crate::store::Store;
use crate::told_name::{ToldName, quoted};
use crate::workspace::Workspace;
use crate::{
    AddressKind, BlockId, Cell, Document, Error, Field, FieldId, FieldKind, FieldMove, OptionId,
    Permission, RowId, Worker,
};

type Matching = Vec<(FieldId, FieldMove)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landing {
    pub field: FieldId,
    pub name: String,
    pub shown: String,
    pub left: String,
    pub lost: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedField {
    pub field: FieldId,
    pub name: String,
    pub kind: FieldKind,
    pub address: Option<AddressKind>,
    pub shown: String,
    pub filled: usize,
    pub how: FieldMove,
    pub into: Vec<Landing>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedTitle {
    pub name: String,
    pub shown: String,
    pub into: String,
    pub left: String,
    pub lost: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveOffer {
    pub name: String,
    pub title: OfferedTitle,
    pub fields: Vec<OfferedField>,
    pub linking: usize,
    pub comments: usize,
    pub leaves_area: Option<String>,
    pub enters_area: Option<String>,
    pub workers: Vec<(RowId, Worker)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaysBehind {
    pub table: Option<String>,
    pub rows: usize,
}

fn reversed(matching: Matching) -> Matching {
    let back = |(from, how): (FieldId, FieldMove)| match how {
        FieldMove::Into { field, options } => {
            let options = options.into_iter().map(|(one, other)| (other, one));
            let how = FieldMove::Into {
                field: from,
                options: options.collect(),
            };
            Some((field, how))
        }
        _ => None,
    };
    matching.into_iter().filter_map(back).collect()
}

fn suggested(from: &Member, to: &Member) -> Matching {
    let both = [from, to].map(|member| Member {
        id: member.id.clone(),
        name: String::new(),
        database: member.database.clone(),
        hidden: Vec::new(),
    });
    let resolved = joined::resolve(&Joined::default(), &both, false);
    let mut matching = Vec::new();
    for column in &resolved.columns {
        let of = |table: &BlockId| column.members.iter().find(|member| member.table == *table);
        let (Some(one), Some(other)) = (of(&from.id), of(&to.id)) else {
            continue;
        };
        let options = column.values.iter().filter(|value| value.table == from.id);
        let options = options.filter_map(|value| {
            let same = column
                .values
                .iter()
                .find(|known| known.table == to.id && known.value == value.value)?;
            Some((value.option.clone(), same.option.clone()))
        });
        let how = FieldMove::Into {
            field: other.field.clone(),
            options: options.collect::<Vec<(OptionId, OptionId)>>(),
        };
        matching.push((one.field.clone(), how));
    }
    matching
}

fn chosen(source: &Database, target: &Database, offers: [Matching; 2]) -> Matching {
    let mut taken: HashSet<FieldId> = target
        .title()
        .map(|title| title.id.clone())
        .into_iter()
        .collect();
    let mut matching = Matching::new();
    let title = source.title().map(|title| &title.id);
    for (from, how) in offers.into_iter().flatten() {
        let FieldMove::Into { field, .. } = &how else {
            continue;
        };
        let (Ok(one), Ok(other)) = (source.field(&from), target.field(field)) else {
            continue;
        };
        let known = matching.iter().any(|(known, _)| *known == from) || title == Some(&from);
        if !known && fits(one, other) && !taken.contains(field) {
            taken.insert(field.clone());
            matching.push((from, how));
        }
    }
    let rest = source
        .fields
        .iter()
        .filter(|field| !leaves_nothing(field.kind) && Some(&field.id) != title);
    for field in rest {
        if !matching.iter().any(|(known, _)| *known == field.id) {
            matching.push((field.id.clone(), FieldMove::Page));
        }
    }
    matching
}

type Held = Vec<(Cell, String)>;

fn landing(
    (from, held): (&Field, &Held),
    (into, options): (&Field, &[(OptionId, OptionId)]),
) -> Landing {
    let named = |cell: Option<Cell>, of: &Field, text: &str| match cell {
        Some(Cell::Links(_)) => text.to_owned(),
        cell => cell.map_or_else(String::new, |cell| cell.text(of)),
    };
    let lands = |(cell, text): &(Cell, String)| carried((from, cell, text), (into, options));
    let first = held.first().map(|first| {
        let carried = lands(first);
        let left = named(carried.left, from, &first.1);
        (named(carried.taken, into, &first.1), left)
    });
    let (shown, left) = first.unwrap_or_default();
    Landing {
        field: into.id.clone(),
        name: into.name.clone(),
        shown,
        left,
        lost: held
            .iter()
            .filter(|held| lands(held).left.is_some())
            .count(),
    }
}

impl<S: Store> Workspace<S> {
    fn held_values(&mut self, field: &Field, rows: &[crate::Row]) -> Result<Held, Error> {
        let mut held = Vec::new();
        for row in rows {
            if let Some(cell) = row.cell(&field.id).cloned() {
                let parts = self.shown_parts(field, row, &cell)?;
                let text: Vec<String> = parts.into_iter().map(|(text, _)| text).collect();
                held.push((cell, text.join(", ")));
            }
        }
        Ok(held)
    }

    fn title_left(
        &mut self,
        source: &Database,
        target: &Database,
        rows: &[crate::Row],
    ) -> Result<(String, usize), Error> {
        Ok(match source.title() {
            Some(first) if !leaves_nothing(first.kind) => {
                let held = self.held_values(first, rows)?;
                match target.title().filter(|into| fits(first, into)) {
                    Some(into) => {
                        let landing = landing((first, &held), (into, &[]));
                        (landing.left, landing.lost)
                    }
                    None => {
                        let first = held.first().map(|(_, text)| text.clone());
                        (first.unwrap_or_default(), held.len())
                    }
                }
            }
            _ => (String::new(), 0),
        })
    }

    pub(crate) fn left_by_move(
        &mut self,
        (from, rows): (&BlockId, &[RowId]),
        (source, target): (&Database, &Database),
        fields: &[(FieldId, FieldMove)],
    ) -> Result<(usize, Vec<usize>), Error> {
        let shown = self.stored_rows(from, rows)?;
        let mut left = Vec::new();
        for (id, how) in fields {
            let field = source.field(id)?;
            let into = match how {
                FieldMove::Into { field, options } => (target.field(field)?, &options[..]),
                FieldMove::Add => (field, &[][..]),
                FieldMove::Page | FieldMove::LeaveOut => {
                    left.push(0);
                    continue;
                }
            };
            let held = self.held_values(field, &shown)?;
            left.push(landing((field, &held), into).lost);
        }
        Ok((self.title_left(source, target, &shown)?.1, left))
    }

    fn came_back(
        &mut self,
        from: &BlockId,
        rows: &[RowId],
        to: &BlockId,
    ) -> Result<Matching, Error> {
        let mut agreed: Option<Matching> = None;
        for row in rows {
            let doc = self.table_doc(from)?;
            let trail = row_move::kept(doc, from, row).map_or_else(Vec::new, |kept| kept.from);
            let Some((table, there)) = trail.into_iter().rev().find(|(table, _)| table == to)
            else {
                return Ok(Matching::new());
            };
            let doc = self.doc(&Document::Table(table.clone()))?;
            let moved = row_move::moved(doc, &table, &there);
            let back = moved.map_or_else(Matching::new, |moved| reversed(moved.fields));
            agreed = Some(match agreed {
                Some(mut known) => {
                    known.retain(|one| back.contains(one));
                    known
                }
                None => back,
            });
        }
        Ok(agreed.unwrap_or_default())
    }

    pub fn row_workers(
        &mut self,
        table: &BlockId,
        rows: &[RowId],
    ) -> Result<Vec<(RowId, Worker)>, Error> {
        let mut workers = Vec::new();
        for row in rows {
            let worker = self.worker_at(table, row)?;
            workers.extend(worker.map(|worker| (row.clone(), worker)));
        }
        Ok(workers)
    }

    pub(crate) fn move_matching(
        &mut self,
        from: &BlockId,
        rows: &[RowId],
        to: &BlockId,
    ) -> Result<Matching, Error> {
        let source = self.move_member(from)?;
        let target = self.move_member(to)?;
        let earlier = self.came_back(from, rows, to)?;
        let offers = [earlier, suggested(&source, &target)];
        Ok(chosen(&source.database, &target.database, offers))
    }

    fn move_member(&mut self, table: &BlockId) -> Result<Member, Error> {
        Ok(Member {
            id: table.clone(),
            name: self.table_name(table)?.ok_or(Error::NotFound)?,
            database: self.table_setup(table)?.ok_or(Error::NotFound)?,
            hidden: Vec::new(),
        })
    }

    pub fn move_offer(
        &mut self,
        from: &BlockId,
        rows: &[RowId],
        to: &BlockId,
    ) -> Result<MoveOffer, Error> {
        self.check_move((from, rows), to)?;
        let matching = self.move_matching(from, rows, to)?;
        let source = self.database(from)?.ok_or(Error::NotFound)?;
        let target = self.database(to)?.ok_or(Error::NotFound)?;
        let shown = self.stored_rows(from, rows)?;
        let named = |database: &Database| database.title().map(|title| title.name.clone());
        let (left, lost) = self.title_left(&source, &target, &shown)?;
        let title = OfferedTitle {
            name: named(&source).unwrap_or_default(),
            shown: self.shown_title(&Permission::Owner, from, &rows[0])?,
            into: named(&target).unwrap_or_default(),
            left,
            lost,
        };
        let mut fields = Vec::new();
        for (id, how) in matching {
            let field = source.field(&id)?;
            let held = self.held_values(field, &shown)?;
            let options = match &how {
                FieldMove::Into { field, options } => Some((field, &options[..])),
                _ => None,
            };
            let first = target.title().map(|title| &title.id);
            let open = target.fields.iter().filter(|into| Some(&into.id) != first);
            let into = open.filter(|into| fits(field, into)).map(|into| {
                let options = options.filter(|(known, _)| **known == into.id);
                let options = options.map_or(&[][..], |(_, options)| options);
                landing((field, &held), (into, options))
            });
            fields.push(OfferedField {
                field: id,
                name: field.name.clone(),
                kind: field.kind,
                address: field.format.address(),
                shown: held
                    .first()
                    .map_or_else(String::new, |(_, text)| text.clone()),
                filled: held.len(),
                into: into.collect(),
                how,
            });
        }
        let mut comments = 0;
        for row in rows {
            let page = self.row_page(from, row)?;
            comments += self.commented()?.on(&page).count();
        }
        let mut linking = 0;
        let leaving = rows.iter().cloned().collect();
        for linker in self.link_dependents(from)? {
            linking += self.linking_rows(&linker, from, Some(&leaving))?.len();
        }
        let areas = [self.live_table_area(from)?, self.live_table_area(to)?];
        let named = self.areas()?;
        let [leaves_area, enters_area] = areas.clone().map(|area| {
            let known = named.iter().find(|known| known.id == area);
            known
                .filter(|_| areas[0] != areas[1])
                .map(|area| area.name.clone())
        });
        Ok(MoveOffer {
            name: self.moved_name(from, rows)?,
            title,
            fields,
            linking,
            comments,
            leaves_area,
            enters_area,
            workers: self.row_workers(from, rows)?,
        })
    }

    pub fn stays_behind(&mut self, table: &BlockId) -> Result<Vec<StaysBehind>, Error> {
        let lives = self.table_name(table)?.is_some();
        let Some(doc) = self.held(&Document::Table(table.clone()))? else {
            return Ok(Vec::new());
        };
        let mut left: Vec<(BlockId, usize)> = Vec::new();
        for row in row_move::came_in(doc, table) {
            if lives && self.table_index(table)?.1.at(&row).is_some() {
                continue;
            }
            let doc = self.doc(&Document::Table(table.clone()))?;
            let trail = row_move::kept(doc, table, &row).map_or_else(Vec::new, |kept| kept.from);
            if row_move::moved(doc, table, &row).is_some() {
                continue;
            }
            for (from, _) in trail {
                if self.held(&Document::Table(from.clone()))?.is_none() {
                    continue;
                }
                match left.iter_mut().find(|(known, _)| *known == from) {
                    Some((_, rows)) => *rows += 1,
                    None => left.push((from, 1)),
                }
            }
        }
        let mut named = Vec::new();
        for (table, rows) in left {
            named.push(StaysBehind {
                table: self.table_name(&table)?,
                rows,
            });
        }
        Ok(named)
    }

    fn stored_rows(&mut self, table: &BlockId, rows: &[RowId]) -> Result<Vec<crate::Row>, Error> {
        let (_, index) = self.table_index(table)?;
        let mut shown = Vec::new();
        for row in rows {
            shown.push(index.at(row).ok_or(Error::NotFound)?.stored_row());
        }
        self.finish_rows(&Permission::Owner, table, &mut shown)?;
        Ok(shown)
    }

    fn moved_name(&mut self, table: &BlockId, rows: &[RowId]) -> Result<String, Error> {
        let [row] = rows else {
            return Ok(format!("{} rows", rows.len()));
        };
        let name = self.told_row(&Permission::Owner, table, row)?;
        Ok(name.unwrap_or_else(|| "a row".to_owned()))
    }

    pub(crate) fn told_row(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        row: &RowId,
    ) -> Result<Option<String>, Error> {
        let (table, row) = self.living(table, row)?;
        if !self.shows_table(reader, &table)? {
            return Ok(None);
        }
        let database = self.database(&table)?.ok_or(Error::NotFound)?;
        let (_, index) = self.table_index(&table)?;
        let shown = index.at(&row).ok_or(Error::NotFound)?.shown_id(&database);
        Ok(match shown {
            Some(id) => Some(id.to_string()),
            None => {
                let title = self.told_title(reader, &table, &row)?;
                title.map(|title| quoted(&title))
            }
        })
    }

    pub(crate) fn matching_summary(
        &mut self,
        from: &BlockId,
        to: &BlockId,
        fields: &[(FieldId, FieldMove)],
    ) -> Result<String, Error> {
        let source = self.database(from)?.ok_or(Error::NotFound)?;
        let target = self.database(to)?.ok_or(Error::NotFound)?;
        let mut parts = Vec::new();
        for (field, how) in fields {
            source.field(field)?;
            let name = ToldName::Field(from.clone(), field.clone()).later();
            match how {
                FieldMove::Into { field, .. } => {
                    target.field(field)?;
                    let into = ToldName::Field(to.clone(), field.clone()).later();
                    parts.push(format!("{name} → {into}"));
                }
                FieldMove::Add => parts.push(format!("{name} → a new field")),
                FieldMove::Page => parts.push(format!("{name} → the Page")),
                FieldMove::LeaveOut => {}
            }
        }
        Ok(match parts.is_empty() {
            true => String::new(),
            false => format!(" ({})", parts.join(", ")),
        })
    }
}

pub(crate) fn moved_fields(from: &BlockId, fields: &[(FieldId, FieldMove)], apart: bool) -> String {
    let count = |found: fn(&FieldMove) -> bool| fields.iter().filter(|(_, how)| found(how)).count();
    let matched = count(|how| matches!(how, FieldMove::Into { .. } | FieldMove::Add));
    let written = count(|how| *how == FieldMove::Page);
    let left: Vec<String> = fields
        .iter()
        .filter(|(_, how)| *how == FieldMove::LeaveOut)
        .map(|(field, _)| ToldName::Field(from.clone(), field.clone()).later())
        .collect();
    let mut parts = Vec::new();
    match matched {
        0 => {}
        1 => parts.push("1 field matched".to_owned()),
        many => parts.push(format!("{many} fields matched")),
    }
    if written > 0 {
        parts.push(format!("{written} written into the Page"));
    }
    if !left.is_empty() {
        parts.push(format!("left out: {}", left.join(", ")));
    }
    if apart {
        parts.push("without comments and earlier versions".to_owned());
    }
    match parts.is_empty() {
        true => String::new(),
        false => format!(" — {}", parts.join(", ")),
    }
}

impl Field {
    pub(crate) fn option_like(&self, name: &str) -> Option<OptionId> {
        let mut options = self.options.iter();
        options
            .find(|known| plain(&known.name) == plain(name))
            .map(|known| known.id.clone())
    }
}
