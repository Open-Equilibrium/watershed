use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ROOT};

use crate::mutation::At;
use crate::{
    BlockId, Cell, Document, Error, FieldId, Mutation, OptionId, RowId, Store, TabTarget,
    Workspace, database, model, proposal::Staged,
};

#[derive(Eq, Hash, PartialEq)]
pub(crate) enum Input<'a> {
    Row,
    Cell(&'a FieldId),
    Values(&'a FieldId),
}

type Check<'a> = Box<dyn Fn(&AutoCommit, &AutoCommit) -> bool + 'a>;

#[derive(Default)]
pub(crate) struct Inputs<'a> {
    pub rows: HashMap<&'a RowId, HashSet<Input<'a>>>,
    checks: Vec<Check<'a>>,
    additions: Vec<(Option<&'a FieldId>, &'a str)>,
    settings: Vec<&'a Mutation>,
    choices: HashSet<(&'a FieldId, &'a OptionId)>,
    removed_fields: HashSet<&'a str>,
    removed_options: HashMap<&'a str, HashSet<&'a str>>,
}

impl<'a> Inputs<'a> {
    fn watch<T: PartialEq>(&mut self, read: impl Fn(&AutoCommit) -> T + 'a) {
        self.checks
            .push(Box::new(move |then, now| read(then) != read(now)));
    }

    fn name(&mut self, map: &'static str, id: &'a str, key: &'static str) {
        self.watch(move |doc| {
            model::live(doc, map, id).and_then(|obj| model::string(doc, &obj, key))
        });
    }

    fn note(&mut self, row: &'a RowId, input: Input<'a>) {
        self.rows.entry(row).or_default().insert(input);
    }

    fn table_change(&mut self, change: &'a Mutation) {
        use Mutation::*;
        match change {
            RemoveRow { row, .. } => self.note(row, Input::Row),
            RemoveRows { rows, .. } => {
                for row in rows {
                    self.note(row, Input::Row);
                }
            }
            MoveRows { rows, fields, .. } => {
                for (field, how) in fields {
                    if *how == crate::FieldMove::LeaveOut {
                        for row in rows {
                            self.note(row, Input::Cell(field));
                        }
                    }
                }
            }
            SetCell { field, value, .. } | SetFirstCell { field, value, .. } => {
                self.choice(field, value)
            }
            AddViewRow { cells, .. } | SetCells { cells, .. } | AddRow { cells, .. } => {
                self.cells(cells)
            }
            ChangeValues { cells, values, .. } => {
                self.cells(cells);
                for value in values {
                    self.choice(&value.field, &value.add);
                    self.choice(&value.field, &value.remove);
                }
            }
            SetRows { sets, .. } => {
                for (_, cells) in sets {
                    self.cells(cells);
                }
            }
            AddRows { rows, .. } => {
                for cells in rows {
                    self.cells(cells);
                }
            }
            MoveRow { .. } | MoveViewRow { .. } => {
                for (field, from, to) in change.regrouped() {
                    if let Some(from) = from {
                        self.choice(field, from);
                    }
                    self.choice(field, to);
                }
            }
            AddFields { fields, .. } => {
                self.additions
                    .extend(fields.iter().map(|f| (None, f.name.as_str())));
            }
            AddField { name, .. } | AddIdField { name, .. } => self.additions.push((None, name)),
            AddOption { field, name, .. } => self.additions.push((Some(field), name)),
            RemoveField { field, .. } => {
                self.removed_fields.insert(field.as_str());
                self.settings.push(change);
            }
            RemoveOption { field, option, .. } => {
                self.settings.push(change);
                self.removed_options
                    .entry(field.as_str())
                    .or_default()
                    .insert(option.as_str());
                self.choices.insert((field, option));
            }
            _ if matches!(change.at(), At::Field(..)) => self.settings.push(change),
            _ => {}
        }
    }

    fn batch(&mut self, change: &'a crate::TableChange) {
        let mut fields = HashSet::new();
        for field in change.fields.iter().filter(|f| f.added) {
            self.additions.push((None, &field.name));
            fields.insert(&field.field);
        }
        for row in &change.rows {
            for (field, value) in &row.cells {
                if fields.contains(field) {
                    continue;
                }
                self.choice(field, value);
                if !row.added {
                    self.note(&row.row, Input::Cell(field));
                }
            }
        }
        for option in &change.options {
            self.choices.remove(&(&option.field, &option.option));
            if !fields.contains(&option.field) {
                self.additions.push((Some(&option.field), &option.name));
            }
        }
        for row in &change.removed {
            self.note(row, Input::Row);
        }
    }

    fn choice(&mut self, field: &'a FieldId, cell: &'a Cell) {
        match cell {
            Cell::Select(id) => {
                self.choices.insert((field, id));
            }
            Cell::Options(ids) => self.choices.extend(ids.iter().map(|id| (field, id))),
            _ => {}
        }
    }

    fn cells(&mut self, cells: &'a [(FieldId, Cell)]) {
        for (field, cell) in cells {
            self.choice(field, cell);
        }
    }

    fn removes_new_values(
        &self,
        table: &BlockId,
        then: &AutoCommit,
        now: &AutoCommit,
    ) -> Result<bool, Error> {
        let values = |doc| {
            let mut rows = database::row_values(doc, table)?;
            rows.fields.retain(|field, shape| {
                if self.removed_options.contains_key(field.as_str()) {
                    shape.several = true;
                    true
                } else {
                    self.removed_fields.contains(field.as_str())
                }
            });
            Ok::<_, Error>(rows)
        };
        let (old, current) = (values(then)?, values(now)?);
        for row in current.live_rows() {
            let cells = current.get(&row);
            if cells.is_empty() {
                continue;
            }
            let before = old.live_values(&row);
            for (field, cell) in cells {
                let was = before.get(&field);
                if was == Some(&cell) {
                    continue;
                }
                if self.removed_fields.contains(field.as_str()) {
                    return Ok(true);
                }
                if let Some(removed) = self.removed_options.get(field.as_str()) {
                    let held: HashSet<_> = was.into_iter().flat_map(crate::values::ids).collect();
                    if crate::values::ids(&cell)
                        .into_iter()
                        .any(|id| removed.contains(id) && !held.contains(id))
                    {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    pub(crate) fn changed(
        &self,
        document: &Document,
        then: &AutoCommit,
        now: &AutoCommit,
    ) -> Result<bool, Error> {
        if self.checks.iter().any(|changed| changed(then, now)) {
            return Ok(true);
        }
        let Document::Table(table) = document else {
            return Ok(false);
        };
        if self.settings.is_empty() && self.choices.is_empty() && self.additions.is_empty() {
            return Ok(false);
        }
        if (!self.removed_fields.is_empty() || !self.removed_options.is_empty())
            && self.removes_new_values(table, then, now)?
        {
            return Ok(true);
        }
        let old = database::live(then, table)?;
        let current = database::live(now, table)?;
        let (old, current) = (Schema::of(&old), Schema::of(&current));
        for &(field, name) in &self.additions {
            if taken(&old, &current, field, name) {
                return Ok(true);
            }
        }
        for choice in &self.choices {
            if old.options.get(choice).map(|o| &o.name)
                != current.options.get(choice).map(|o| &o.name)
            {
                return Ok(true);
            }
        }
        Ok(self
            .settings
            .iter()
            .any(|change| replaced(change, &old, &current)))
    }
}

fn removed_views(
    doc: &AutoCommit,
    first: &crate::ViewId,
    last: &crate::ViewId,
) -> Result<impl PartialEq + use<>, Error> {
    let order = crate::order::Order::read(doc);
    let views = order.run(first, last).ok_or(Error::NotFound)?;
    let removed: HashSet<_> = views.iter().map(|view| &view.id).collect();
    let mut blocks: HashSet<_> = views.iter().map(|view| &view.block).collect();
    for kept in order
        .placed_views()
        .filter(|view| !removed.contains(&view.id))
    {
        blocks.remove(&kept.block);
    }
    let mut contents = HashMap::new();
    for block in blocks {
        if let Some(obj) = model::live(doc, model::BLOCKS, block.as_str()) {
            contents.insert(block.clone(), crate::patch::contents(doc, &obj)?);
        }
    }
    Ok((views, contents))
}

#[derive(Default)]
struct Schema<'a> {
    fields: HashMap<&'a FieldId, &'a crate::Field>,
    options: HashMap<(&'a FieldId, &'a OptionId), &'a crate::SelectOption>,
    names: HashSet<(Option<&'a FieldId>, &'a str)>,
}

impl<'a> Schema<'a> {
    fn of(db: &'a database::Database) -> Self {
        let mut schema = Self::default();
        for field in &db.fields {
            schema.fields.insert(&field.id, field);
            schema.names.insert((None, &field.name));
            for option in &field.options {
                schema.options.insert((&field.id, &option.id), option);
                schema.names.insert((Some(&field.id), &option.name));
            }
        }
        schema
    }
}

fn taken(old: &Schema<'_>, current: &Schema<'_>, field: Option<&FieldId>, name: &str) -> bool {
    field.is_some_and(|id| !old.fields.contains_key(id) || !current.fields.contains_key(id))
        || current.names.contains(&(field, name)) && !old.names.contains(&(field, name))
}

fn replaced(change: &Mutation, old: &Schema<'_>, current: &Schema<'_>) -> bool {
    use Mutation::*;
    let At::Field(_, id) = change.at() else {
        return false;
    };
    let (Some(was), Some(now)) = (old.fields.get(id), current.fields.get(id)) else {
        return true;
    };
    match change {
        RemoveField { .. } => was != now,
        RemoveOption { .. } => was.name != now.name,
        RenameField { name, .. } => was.name != now.name || taken(old, current, None, name),
        SetOption { option, name, .. } => {
            taken(old, current, Some(id), name)
                || old.options.get(&(id, option)) != current.options.get(&(id, option))
        }
        SetFieldKind { .. } | SetFieldAddress { .. } => {
            was.kind != now.kind || was.several != now.several || was.format != now.format
        }
        SetFieldFormat { .. } => was.format != now.format || was.kind != now.kind,
        SetFieldSeveral { .. } => was.several != now.several || was.kind != now.kind,
        SetFieldFormula { .. } => was.formula != now.formula,
        SetFieldLink { .. } => was.link != now.link,
        SetPrefix { .. } => was.prefix != now.prefix,
        _ => false,
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn proposal_inputs<'a>(
        &mut self,
        steps: &'a [Staged],
    ) -> Result<HashMap<Document, Inputs<'a>>, Error> {
        use Mutation::*;
        let mut inputs = HashMap::<Document, Inputs>::new();
        let mut table_names = HashSet::new();
        let made: HashSet<_> = steps.iter().filter_map(|step| step.made.as_ref()).collect();
        let table = |block: &BlockId| Document::Table(block.clone());
        for step in steps {
            let change = &step.mutation;
            match change {
                RenamePage { page, .. }
                | DeletePage { page }
                | RemoveView { page, .. }
                | RemoveViews { page, .. }
                | RemoveLine { page, .. } => {
                    if let Some((block, row)) = self.row_of(page)? {
                        inputs
                            .entry(table(&block))
                            .or_default()
                            .watch(move |doc| crate::row_page::title(doc, &block, &row));
                    } else {
                        inputs
                            .entry(Document::Area(self.area_of(page)?))
                            .or_default()
                            .name(model::PAGES, page.as_str(), model::TITLE);
                    }
                }
                RenameView { page, view, .. } => inputs
                    .entry(Document::Page(page.clone()))
                    .or_default()
                    .name(model::VIEWS, view.as_str(), model::TITLE),
                RenameDatabase { block, .. }
                | DeleteTable { block }
                | RemoveField { block, .. }
                | RemoveOption { block, .. }
                | RemoveRow { block, .. }
                | RemoveRows { block, .. } => {
                    table_names.insert(block);
                }
                RemoveAppDraftFile { block, .. } | RemoveAppDraftConnection { block, .. } => inputs
                    .entry(Document::Workspace)
                    .or_default()
                    .name(model::APPS, block.as_str(), model::NAME),
                RemoveSource { source } | RemoveSourceTab { source, .. } => inputs
                    .entry(Document::Source(source.clone()))
                    .or_default()
                    .watch(|doc| {
                        [model::NAME, crate::source::REPO_OWNER]
                            .map(|key| model::string(doc, &ROOT, key))
                    }),
                _ => {}
            }
            match change {
                RemoveAppDraftFile { block, path, .. } => inputs
                    .entry(Document::App(block.clone()))
                    .or_default()
                    .watch(|doc| {
                        let draft = crate::app_draft::draft(doc).unwrap_or(ROOT);
                        crate::app_files::read_files(doc, &draft)
                            .map(|mut files| (files.texts.remove(path), files.assets.remove(path)))
                    }),
                RemoveAppDraftConnection { block, alias, .. } => inputs
                    .entry(Document::App(block.clone()))
                    .or_default()
                    .watch(|doc| crate::app_draft::current_bindings(doc).remove(alias)),
                RemoveRole { role } => inputs
                    .entry(Document::Workspace)
                    .or_default()
                    .watch(|doc| crate::role::read_role(doc, role.clone())),
                RemoveSourceTab { source, tab } => inputs
                    .entry(Document::Source(source.clone()))
                    .or_default()
                    .watch(|doc| {
                        let obj = model::live(doc, crate::source_tab::TABS, tab.as_str())?;
                        Some(
                            [model::NAME, crate::source_tab::SETUP]
                                .map(|key| model::string(doc, &obj, key)),
                        )
                    }),
                RemoveView { page, view: first } | RemoveViews { page, first, .. } => {
                    let last = match change {
                        RemoveViews { last, .. } => last,
                        _ => first,
                    };
                    inputs
                        .entry(Document::Page(page.clone()))
                        .or_default()
                        .watch(move |doc| removed_views(doc, first, last));
                }
                RemoveLine { page, block, line } => inputs
                    .entry(Document::Page(page.clone()))
                    .or_default()
                    .watch(|doc| crate::calculation::line_setup(doc, block, line)),
                EditDrawing {
                    page,
                    block,
                    remove,
                    ..
                } if !remove.is_empty() => inputs
                    .entry(Document::Page(page.clone()))
                    .or_default()
                    .watch(|doc| crate::drawing::removed_elements(doc, block, remove)),
                SetTab { change, .. } if change.filters.is_none() => {}
                RemoveTab { target, tab } | SetTab { target, tab, .. } => {
                    let (document, map, id) = match target {
                        TabTarget::View { page, view } => {
                            let document = Document::Page(page.clone());
                            inputs.entry(document.clone()).or_default().name(
                                model::VIEWS,
                                view.as_str(),
                                model::TITLE,
                            );
                            (document, model::VIEWS, view.as_str())
                        }
                        TabTarget::Table { block } => {
                            table_names.insert(block);
                            (table(block), model::BLOCKS, block.as_str())
                        }
                    };
                    let read = move |doc: &AutoCommit| {
                        let obj = model::live(doc, map, id)?;
                        crate::tab::read(doc, &obj, id)
                            .into_iter()
                            .find(|it| it.id == *tab)
                    };
                    let input = inputs.entry(document).or_default();
                    if matches!(change, RemoveTab { .. }) {
                        input.watch(read);
                    } else {
                        input.watch(move |doc| {
                            read(doc).map(|it| (it.setup.name, it.setup.filters))
                        });
                    }
                }
                ChangeTables { tables } | ImportTables { tables, .. } => {
                    let created = match change {
                        ImportTables { made, .. } => made.as_slice(),
                        _ => &[],
                    };
                    let created: HashSet<_> = created.iter().map(|(id, _)| id).collect();
                    for change in tables {
                        if created.contains(&change.table) {
                            continue;
                        }
                        if !change.removed.is_empty() {
                            table_names.insert(&change.table);
                        }
                        inputs
                            .entry(table(&change.table))
                            .or_default()
                            .batch(change);
                    }
                }
                AddViewRow { block, .. } | MoveViewRow { block, .. } => {
                    inputs.entry(table(block)).or_default().table_change(change)
                }
                _ => {
                    if let At::Table(block) | At::Row(block, _) | At::Field(block, _) = change.at()
                    {
                        inputs.entry(table(block)).or_default().table_change(change);
                    }
                }
            }
            change.edited_cells(|block, row, field, from| {
                let input = if from.is_some() {
                    Input::Values(field)
                } else {
                    Input::Cell(field)
                };
                inputs.entry(table(block)).or_default().note(row, input);
            });
        }
        for block in table_names {
            inputs.entry(Document::Workspace).or_default().name(
                model::TABLES,
                block.as_str(),
                model::NAME,
            );
        }
        inputs.retain(|_, input| {
            input.rows.retain(|row, _| !made.contains(row));
            !input.rows.is_empty()
                || !input.checks.is_empty()
                || !input.additions.is_empty()
                || !input.settings.is_empty()
                || !input.choices.is_empty()
        });
        Ok(inputs)
    }
}
