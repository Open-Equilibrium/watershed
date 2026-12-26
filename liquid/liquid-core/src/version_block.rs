use std::collections::HashSet;

use automerge::{ROOT, ReadDoc};

use crate::app::read_connections;
use crate::app_draft;
use crate::app_files::read_files;
use crate::chart::{self, ChartSetup};
use crate::database::Named;
use crate::model::{self, BLOCKS};
use crate::store::Store;
use crate::text_diff::differing_lines;
use crate::version_changes::{PageThen, PartChange, VersionBlock, label};
use crate::version_table::{FIRST_ROWS, RowChanged, SHOWN_ROWS, counts};
use crate::{
    BlockId, BlockKind, ChangeKind, ChartKind, ChartSource, ChartValue, Document, DraftChange,
    Error, VersionTable, View, Workspace, calculation, conversation,
};

type Side<'a> = (&'a PageThen, &'a View);

type Compared = (PartChange, Vec<String>, VersionBlock);

fn stored_name((then, view): Side) -> String {
    match view.kind {
        BlockKind::Media => {
            model::media(&then.doc, view.block.as_str()).map_or_else(String::new, |file| file.name)
        }
        BlockKind::Conversation => conversation::title(&then.doc, &view.block),
        _ => String::new(),
    }
}

fn turned(what: &str, was: &str, now: &str) -> Option<String> {
    (was != now).then(|| match (was.is_empty(), now.is_empty()) {
        (false, false) => format!("{what}: {was} → {now}"),
        _ => format!("{what} changed"),
    })
}

fn chart_kind(kind: ChartKind) -> &'static str {
    match kind {
        ChartKind::Bar => "Bar",
        ChartKind::Line => "Line",
        ChartKind::Pie => "Pie",
    }
}

fn calculation_note((old, was): Side, (new, now): Side) -> Option<String> {
    let old = calculation::lines(&old.doc, &was.block);
    let new = calculation::lines(&new.doc, &now.block);
    let found = |id: &str, among: &[(String, crate::LineSetup)]| {
        let known = among.iter().find(|(known, _)| known == id);
        known.map(|(_, setup)| setup.clone())
    };
    let mut changes = Vec::new();
    for (id, setup) in &new {
        match found(id, &old) {
            None => changes.push(RowChanged::Added),
            Some(was) if was != *setup => changes.push(RowChanged::Changed),
            Some(_) => {}
        }
    }
    let gone = old.iter().filter(|(id, _)| found(id, &new).is_none());
    changes.extend(gone.map(|_| RowChanged::Removed));
    counts(&changes, "line")
}

fn is_stored_alike((old, was): Side, (new, now): Side) -> bool {
    let stored = |then: &PageThen, view: &View| {
        let entry = model::live(&then.doc, BLOCKS, view.block.as_str())?;
        then.doc.hydrate(entry, None).ok()
    };
    stored(old, was) == stored(new, now)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn compare_block(
        &mut self,
        (old, new): (Option<Side>, Option<Side>),
        told: &mut HashSet<BlockId>,
    ) -> Result<Compared, Error> {
        let shown = new.or(old).ok_or(Error::NotFound)?;
        let mut block = VersionBlock {
            view: shown.1.clone(),
            name: self.block_name(shown.0, shown.1)?,
            files: Vec::new(),
            table: None,
        };
        let ((old, was), (new, now)) = match (old, new) {
            (None, _) => return Ok((PartChange::Added, Vec::new(), block)),
            (_, None) => return Ok((PartChange::Removed, Vec::new(), block)),
            (Some(old), Some(new)) => (old, new),
        };
        let mut notes: Vec<String> = turned("Title", &was.title, &now.title)
            .into_iter()
            .collect();
        let mut differs = false;
        match now.kind {
            BlockKind::Database => {
                if self.is_shown_otherwise(was, now)? {
                    notes.push("View changed".to_owned());
                }
                if now.joined.is_none()
                    && told.insert(now.block.clone())
                    && let Some(compared) = self.compared_table(&now.block, (old, new))?
                {
                    notes.splice(0..0, compared.notes.iter().cloned());
                    let rows = compared.len();
                    let first = if rows <= SHOWN_ROWS { rows } else { FIRST_ROWS };
                    block.table = Some(VersionTable {
                        rows: self.table_rows(&compared, 0, first)?,
                        more: rows - first,
                    });
                }
            }
            BlockKind::Chart => {
                let setups = (
                    chart::stored(&old.doc, &was.block),
                    chart::stored(&new.doc, &now.block),
                );
                if let (Some(was), Some(now)) = setups {
                    notes.extend(self.chart_notes(&was, &now)?);
                }
            }
            BlockKind::Code | BlockKind::Math => {
                let text = |then: &PageThen, view: &View| match view.kind {
                    BlockKind::Code => {
                        let code = model::code(&then.doc, view.block.as_str());
                        code.map_or_else(Default::default, |code| (code.text, code.language))
                    }
                    _ => {
                        let math = model::math(&then.doc, view.block.as_str());
                        (math.unwrap_or_default(), String::new())
                    }
                };
                let ((was, language), (now, language_now)) = (text(old, was), text(new, now));
                notes.extend(turned("Language", &language, &language_now));
                let lines = differing_lines(&was, &now);
                if !lines.is_empty() {
                    differs = true;
                    block.files.push(DraftChange {
                        path: String::new(),
                        kind: ChangeKind::Changed,
                        lines,
                    });
                }
            }
            BlockKind::Media | BlockKind::Conversation => {
                let what = match now.kind {
                    BlockKind::Media => "File",
                    _ => "Thread",
                };
                let names = (stored_name((old, was)), stored_name((new, now)));
                notes.extend(turned(what, &names.0, &names.1));
                differs = !is_stored_alike((old, was), (new, now));
            }
            BlockKind::Calculation => {
                notes.extend(calculation_note((old, was), (new, now)));
                differs = !is_stored_alike((old, was), (new, now));
            }
            BlockKind::App => {
                let app = Document::App(now.block.clone());
                if old.heads.get(&app) != new.heads.get(&app)
                    && let (Some(was), Some(now)) = (self.then(&app, old)?, self.then(&app, new)?)
                {
                    let files = (read_files(&was, &ROOT)?, read_files(&now, &ROOT)?);
                    block.files = app_draft::changes(&files.0, &files.1);
                    differs = !block.files.is_empty();
                    if read_connections(&was, &ROOT) != read_connections(&now, &ROOT) {
                        notes.push("Connections changed".to_owned());
                    }
                }
            }
            _ => differs = !is_stored_alike((old, was), (new, now)),
        }
        let change = match differs || !notes.is_empty() {
            true => PartChange::Changed,
            false => PartChange::Same,
        };
        Ok((change, notes, block))
    }

    pub(crate) fn block_name(&mut self, then: &PageThen, view: &View) -> Result<String, Error> {
        if !view.title.is_empty() {
            return Ok(view.title.clone());
        }
        if view.kind == BlockKind::Database && view.joined.is_none() {
            return Ok(self.table_name(&view.block)?.unwrap_or_default());
        }
        Ok(label(&stored_name((then, view))))
    }

    fn is_shown_otherwise(&mut self, was: &View, now: &View) -> Result<bool, Error> {
        if was.joined == now.joined {
            return Ok(was.tabs != now.tabs);
        }
        for view in [was, now] {
            for table in view.tables() {
                if !self.sees_table(table)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn chart_notes(&mut self, was: &ChartSetup, now: &ChartSetup) -> Result<Vec<String>, Error> {
        let mut notes = Vec::new();
        notes.extend(turned("Type", chart_kind(was.kind), chart_kind(now.kind)));
        let mut names = Vec::new();
        for setup in [was, now] {
            if let Some(ChartSource::Table(table)) = &setup.source {
                if !self.sees_table(table)? {
                    return Ok(notes);
                }
                let field = |this: &mut Self, field: &crate::FieldId| {
                    this.change_name(&Named::Field(table, field.as_str()))
                };
                let group = setup.group.as_ref().map(|group| field(self, group));
                let value = match &setup.value {
                    ChartValue::Count => "Count".to_owned(),
                    ChartValue::Sum(of) => format!("Sum of {}", field(self, of)?),
                    ChartValue::Average(of) => format!("Average of {}", field(self, of)?),
                };
                names.push([
                    self.change_name(&Named::Table(table))?,
                    group.transpose()?.unwrap_or_default(),
                    value,
                ]);
            }
        }
        if let [was, now] = &names[..] {
            for (at, what) in ["Data", "Groups by", "Value"].into_iter().enumerate() {
                notes.extend(turned(what, &was[at], &now[at]));
            }
        } else if was.source != now.source || was.group != now.group || was.value != now.value {
            notes.push("Data changed".to_owned());
        }
        if was.filters != now.filters {
            notes.push("Filter changed".to_owned());
        }
        if (was.unit, was.over_time) != (now.unit, now.over_time)
            || (&was.from, &was.to) != (&now.from, &now.to)
        {
            notes.push("Period changed".to_owned());
        }
        if was.even != now.even {
            notes.push("Line changed".to_owned());
        }
        Ok(notes)
    }
}
