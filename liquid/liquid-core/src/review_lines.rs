use std::collections::{HashMap, HashSet};

use crate::database::{Database, FIELDS, any_cell};
use crate::model::BLOCKS;
use crate::patch::is_mark_key;
use crate::review::{FieldMark, field_marks};
use crate::review_text::SeenText;
use crate::review_work::{Over, Path, cell_of, made, page_of, row_of};
use crate::revision::{Known, quoted};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, BlockId, Document, Error, FieldId, PageId, RowId, Work, WorkedOn,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeLine {
    pub title: String,
    pub actions: Vec<ActionId>,
    pub places: usize,
    pub lost: usize,
    pub by: Vec<Actor>,
    pub work: Vec<Work>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadChanges {
    pub actor: Actor,
    pub at: i64,
    pub lines: Vec<ChangeLine>,
    pub elsewhere: Vec<ActionId>,
}

#[derive(Clone, PartialEq, Eq)]
enum About {
    Made(WorkedOn, Document),
    Options(Path),
    Changed(Path),
    Cells(BlockId, Vec<FieldId>),
    App(BlockId),
    Other,
}

struct Line {
    about: About,
    actions: Vec<ActionId>,
    places: Vec<(Document, Path)>,
    made: Vec<(WorkedOn, Document, Path)>,
    marks: Vec<FieldMark>,
    rows: HashSet<Path>,
    apps: Vec<BlockId>,
    value: Option<(String, String)>,
}

pub(crate) fn thread_of(actor: &Actor) -> &Actor {
    match actor {
        Actor::App { caller, .. } => thread_of(caller),
        actor => actor,
    }
}

fn counted(count: usize, what: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {what}{ending}")
}

impl Line {
    fn covers(&self, (document, path): &(Document, Path), kind: Option<WorkedOn>) -> bool {
        let field = cell_of(path).map(|(_, field)| [BLOCKS, &path[1], FIELDS, field]);
        self.made.iter().any(|(on, held, made)| {
            let whole = page_of(*on, made).map(Document::Page);
            let within = held == document && path.starts_with(made);
            let fills = held == document && field.is_some_and(|field| *made == field);
            kind.is_none_or(|kind| kind == *on)
                && (whole.as_ref() == Some(document) || within || fills)
        })
    }

    fn takes(&self, next: &Self) -> bool {
        matches!(&next.about, About::App(app) if self.apps.contains(app))
            || !next.places.is_empty() && next.places.iter().all(|place| self.covers(place, None))
    }

    fn is_like(&self, next: &Self) -> bool {
        let joins = match &self.about {
            About::Made(on, _) => *on == WorkedOn::Row,
            About::Options(_) | About::Changed(_) | About::Cells(..) => true,
            About::App(_) | About::Other => false,
        };
        joins && self.about == next.about
    }

    fn sort_out(mut self) -> Self {
        let kinds = [
            WorkedOn::Page,
            WorkedOn::Table,
            WorkedOn::Field,
            WorkedOn::Option,
            WorkedOn::Row,
        ];
        let whole = |on: &WorkedOn| {
            self.places
                .iter()
                .all(|place| self.covers(place, Some(*on)))
        };
        let on = kinds
            .into_iter()
            .find(|on| !self.places.is_empty() && whole(on));
        let first = self.places.first().map(|(document, _)| document.clone());
        let about = match (on, first) {
            (Some(WorkedOn::Option), _) => {
                let mut fields: Vec<Path> = Vec::new();
                fields.extend(self.made.iter().map(|(_, _, path)| path[..4].to_vec()));
                fields.dedup();
                match <[Path; 1]>::try_from(fields) {
                    Ok([field]) => About::Options(field),
                    Err(_) => About::Other,
                }
            }
            (Some(on), Some(document)) => About::Made(on, document),
            _ => self.changed(),
        };
        self.about = about;
        self
    }

    fn changed(&self) -> About {
        let cells = self.places.iter().map(|(document, path)| match document {
            Document::Table(table) => cell_of(path).map(|(_, field)| (table, field)),
            _ => None,
        });
        if let Some(cells) = cells.collect::<Option<Vec<_>>>()
            && let Some((table, _)) = cells.first()
            && cells.iter().all(|(known, _)| known == table)
        {
            let mut fields: Vec<FieldId> = cells
                .iter()
                .map(|(_, field)| FieldId::stored(field))
                .collect();
            fields.sort();
            fields.dedup();
            return About::Cells((*table).clone(), fields);
        }
        match self.marks.as_slice() {
            [mark] => {
                let path = mark.path().into_iter();
                About::Changed(path.map(str::to_owned).collect())
            }
            _ => About::Other,
        }
    }

    fn table(&self) -> Option<BlockId> {
        match &self.about {
            About::Made(WorkedOn::Page, _) | About::App(_) | About::Other => None,
            About::Made(_, Document::Table(table)) | About::Cells(table, _) => Some(table.clone()),
            About::Made(..) => None,
            About::Options(path) | About::Changed(path) => Some(BlockId::stored(&path[1])),
        }
    }

    fn title(&self, table: &Database) -> Option<String> {
        let name = quoted(&table.name);
        let field = |id: &str| table.fields.iter().find(|field| field.id.as_str() == id);
        let named = |id: &str| field(id).map(|field| quoted(&field.name));
        let made = |on| self.made.iter().filter(move |(kind, ..)| *kind == on);
        let rows = counted(self.rows.len(), "row");
        let was = self
            .marks
            .first()
            .and_then(|mark| mark.renamed_from.as_deref());
        Some(match &self.about {
            About::Made(WorkedOn::Table, _) => match self.rows.len() {
                0 => format!("Created the Table {name}"),
                _ => format!("Created the Table {name} with {rows}"),
            },
            About::Made(WorkedOn::Row, _) => format!("Added {rows} to {name}"),
            About::Made(WorkedOn::Field, _) => {
                let filled = match self.rows.len() {
                    0 => String::new(),
                    _ => format!(" and filled {rows}"),
                };
                let fields: Vec<&Path> = made(WorkedOn::Field).map(|(_, _, path)| path).collect();
                match fields.as_slice() {
                    [field] => format!("Added the field {} to {name}{filled}", named(&field[3])?),
                    fields => format!("Added {} fields to {name}{filled}", fields.len()),
                }
            }
            About::Options(of) => {
                let known = field(&of[3])?;
                let of = quoted(&known.name);
                let options: Vec<&Path> = made(WorkedOn::Option).map(|(_, _, path)| path).collect();
                match options.as_slice() {
                    [one] => {
                        let mut options = known.options.iter();
                        let one = options.find(|option| option.id.as_str() == one[5])?;
                        format!("Added the option {} to {of} in {name}", quoted(&one.name))
                    }
                    options => format!("Added {} options to {of} in {name}", options.len()),
                }
            }
            About::Changed(path) => {
                let known = field(&path[3])?;
                let (what, one, of) = match path.get(5) {
                    Some(option) => {
                        let mut options = known.options.iter();
                        let option = options.find(|known| known.id.as_str() == option)?;
                        ("option", quoted(&option.name), quoted(&known.name))
                    }
                    None => ("field", quoted(&known.name), name),
                };
                match was {
                    Some(was) => format!("Renamed the {what} {} to {one} in {of}", quoted(was)),
                    None => format!("Changed the {what} {one} in {of}"),
                }
            }
            About::Cells(_, fields) => match fields.as_slice() {
                [field] if let Some((row, value)) = &self.value => format!(
                    "Set {} of {} to {} in {name}",
                    named(field.as_str())?,
                    quoted(row),
                    quoted(value)
                ),
                [field] => format!("Set {} on {rows} in {name}", named(field.as_str())?),
                _ => format!("Changed {rows} in {name}"),
            },
            About::Made(..) | About::App(_) | About::Other => return None,
        })
    }
}

impl<S: Store> Workspace<S> {
    fn line_of(&mut self, action: &Action) -> Result<Line, Error> {
        let mut line = Line {
            about: About::Other,
            actions: vec![action.id.clone()],
            places: Vec::new(),
            made: Vec::new(),
            marks: Vec::new(),
            rows: HashSet::new(),
            apps: Vec::new(),
            value: None,
        };
        let mut documents = action.changes.iter().map(|(document, _)| document);
        let app = documents.find_map(|document| match document {
            Document::App(app) => Some(app.clone()),
            _ => None,
        });
        for (document, hash) in &action.changes {
            if !matches!(
                document,
                Document::Table(_) | Document::Page(_) | Document::Area(_)
            ) {
                continue;
            }
            let change = self.compared(document, hash)?;
            let doc = self.doc(document)?;
            let found = made(document, &change.paths).into_iter();
            line.made
                .extend(found.map(|(on, path)| (on, document.clone(), path)));
            let is_table = matches!(document, Document::Table(_));
            if is_table {
                let marks = field_marks(doc, (&change.before, &action.id), &change.paths);
                line.marks
                    .extend(marks.into_iter().filter(|mark| mark.is_live(doc)));
            }
            let inside = |path: &Path| path.len() > 1 && (!is_table || path[0] == BLOCKS);
            for path in change.paths.iter().filter(|path| inside(path)) {
                if path.last().is_some_and(|key| is_mark_key(key)) {
                    continue;
                }
                line.rows.extend(row_of(path).map(<[String]>::to_vec));
                line.places.push((document.clone(), path.clone()));
            }
        }
        if let Some(app) = app {
            line.about = About::App(app.clone());
            line.apps = vec![app];
            let is_page = |document: &Document| matches!(document, Document::Page(_));
            line.places.retain(|(document, _)| is_page(document));
            return Ok(line);
        }
        let table = line.made.iter().any(|(on, ..)| *on == WorkedOn::Table);
        let tables = line
            .places
            .iter()
            .any(|(document, _)| matches!(document, Document::Table(_)));
        if table || tables && !line.marks.is_empty() {
            let is_table = |document: &Document| matches!(document, Document::Table(_));
            line.places.retain(|(document, _)| is_table(document));
            line.made.retain(|(_, document, _)| is_table(document));
        }
        Ok(line.sort_out())
    }

    fn lines_of(&mut self, actions: &[&Action]) -> Result<Vec<Line>, Error> {
        let mut lines: Vec<Line> = Vec::new();
        for action in actions {
            let next = self.line_of(action)?;
            let within = lines.iter().position(|line| line.takes(&next));
            let line = within.or_else(|| lines.iter().position(|line| line.is_like(&next)));
            match line.map(|at| &mut lines[at]) {
                Some(line) => {
                    line.actions.extend(next.actions);
                    line.made.extend(next.made);
                    line.rows.extend(next.rows);
                    line.apps.extend(next.apps);
                }
                None => lines.push(next),
            }
        }
        Ok(lines)
    }

    fn value_set(
        &mut self,
        line: &Line,
        over: &HashMap<ActionId, Over>,
    ) -> Result<Option<(String, String)>, Error> {
        let About::Cells(table, fields) = &line.about else {
            return Ok(None);
        };
        let lost = |action| over.get(action).is_some_and(|over| over.lost > 0);
        let rows: Vec<&Path> = line.rows.iter().collect();
        let ([field], [row], false) = (
            fields.as_slice(),
            rows.as_slice(),
            line.actions.iter().any(lost),
        ) else {
            return Ok(None);
        };
        let row = RowId::stored(&row[3]);
        let known = self.database(table)?.map(|known| known.fields);
        let field = known.into_iter().flatten().find(|known| known.id == *field);
        let title = self.row_title(table, &row)?;
        let doc = self.doc(&Document::Table(table.clone()))?;
        let cell = field.and_then(|field| Some(any_cell(doc, table, &row, &field)?.text(&field)));
        Ok(cell
            .filter(|text| !text.is_empty())
            .map(|text| (title, text)))
    }

    pub fn changes_to_review(&mut self, page: &PageId) -> Result<Vec<ThreadChanges>, Error> {
        let pending = self.to_review()?.into_iter();
        let shown = pending.filter(|pending| pending.pages.contains(page));
        let shown: Vec<ActionId> = shown.map(|pending| pending.action).collect();
        if shown.is_empty() {
            return Ok(Vec::new());
        }
        let since = self.since(&shown)?;
        let mut work = self.work_since(&since)?;
        let over = self.written_over(&since)?;
        let titles = self.page_titles()?;
        let mut known = Known::default();
        let mut seen = SeenText::default();
        let shown: HashSet<ActionId> = shown.into_iter().collect();
        let mut found: Vec<ThreadChanges> = Vec::new();
        let reviews = self.pending()?;
        let mut threads: Vec<(&Actor, Vec<&Action>)> = Vec::new();
        for action in reviews.iter().rev().map(AsRef::as_ref) {
            let actor = thread_of(&action.actor);
            match threads.iter_mut().find(|(known, _)| *known == actor) {
                Some((_, actions)) => actions.push(action),
                None => threads.push((actor, vec![action])),
            }
        }
        for (actor, actions) in threads {
            let (here, elsewhere): (Vec<&Action>, Vec<&Action>) = actions
                .into_iter()
                .partition(|action| shown.contains(&action.id));
            let Some(last) = here.last() else {
                continue;
            };
            let mut lines = Vec::new();
            for mut line in self.lines_of(&here)? {
                line.value = self.value_set(&line, &over)?;
                let table = match line.table() {
                    Some(table) => self.database(&table)?,
                    None => None,
                };
                let first = here.iter().find(|action| action.id == line.actions[0]);
                let title = table.and_then(|table| line.title(&table));
                let title = match (title, first) {
                    (Some(title), _) => title,
                    (None, Some(first)) => match self.text_title(first, &mut seen)? {
                        Some(title) => title,
                        None => self.title(&first.operation, &titles, &mut known),
                    },
                    (None, None) => continue,
                };
                lines.push(told(line, title, &mut work, &over));
            }
            found.push(ThreadChanges {
                actor: actor.clone(),
                at: last.at,
                lines,
                elsewhere: elsewhere.iter().map(|action| action.id.clone()).collect(),
            });
        }
        found.sort_by_key(|thread| thread.at);
        Ok(found)
    }
}

fn told(
    line: Line,
    title: String,
    work: &mut HashMap<ActionId, Vec<Work>>,
    over: &HashMap<ActionId, Over>,
) -> ChangeLine {
    let over = line.actions.iter().filter_map(|action| over.get(action));
    let mut told = ChangeLine {
        title,
        places: over.clone().map(|over| over.places).sum(),
        lost: over.clone().map(|over| over.lost).sum(),
        by: Vec::new(),
        work: Vec::new(),
        actions: Vec::new(),
    };
    for actor in over.flat_map(|over| &over.by) {
        if !told.by.contains(actor) {
            told.by.push(actor.clone());
        }
    }
    for action in &line.actions {
        told.work.extend(work.remove(action).into_iter().flatten());
    }
    told.actions = line.actions;
    told
}
