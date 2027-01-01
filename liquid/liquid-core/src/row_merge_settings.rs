use std::collections::HashSet;

use crate::agent::{Gate, scope_of};
use crate::proposal::Staged;
use crate::row_merge::{merge_in, unreachable};
use crate::store::Store;
use crate::tab::Keyed;
use crate::template_automation::asked;
use crate::workspace::Written;
use crate::{
    BlockId, BlockKind, Cell, ChartSource, Database, Document, Error, FieldKind, Filter, Mutation,
    Permission, RowId, RowMerge, Tab, TabChange, TabTarget, Workspace, automation, chart, values,
};

impl Mutation {
    pub(crate) fn merging(&self) -> Option<(&BlockId, &RowMerge)> {
        match self {
            Self::ChangeTables { tables } => merge_in(tables),
            _ => None,
        }
    }
}

impl RowMerge {
    pub(crate) fn redirect(&self, cell: &mut Cell) -> bool {
        let Cell::Links(rows) = cell else {
            return false;
        };
        if !rows.contains(&self.other) {
            return false;
        }
        let names = rows
            .iter()
            .map(|row| if row == &self.other { &self.keep } else { row });
        let named = values::distinct(names.map(RowId::as_str));
        *cell = values::holding(FieldKind::Link, true, &named);
        true
    }
}

struct Settings<'a> {
    merge: &'a RowMerge,
    former: HashSet<RowId>,
    blocked: bool,
    steps: Vec<Staged>,
}

impl Settings<'_> {
    fn redirect(&mut self, value: &mut Cell) -> bool {
        if let Cell::Links(rows) = value
            && rows.iter().any(|id| self.former.contains(id))
        {
            self.blocked = true;
        }
        self.merge.redirect(value)
    }

    fn filters(
        &mut self,
        filters: &mut Vec<Filter>,
        database: impl FnOnce() -> Result<Database, Error>,
    ) -> Result<bool, Error> {
        let names = |id: &RowId| id == &self.merge.other || self.former.contains(id);
        if !filters
            .iter()
            .any(|f| matches!(f.matches.named(), Some(Cell::Links(rows)) if rows.iter().any(names)))
        {
            return Ok(false);
        }
        let database = database()?;
        let mut redirected = Vec::new();
        for filter in filters.iter_mut() {
            if database.field(&filter.field).is_ok()
                && let Some(value) = asked(&mut filter.matches)
                && self.redirect(value)
            {
                redirected.push(filter.clone());
            }
        }
        for changed in &redirected {
            let mut seen = false;
            filters.retain(|f| f != changed || !std::mem::replace(&mut seen, true));
        }
        Ok(!redirected.is_empty())
    }

    fn groups<T: Keyed>(&mut self, groups: &mut Vec<T>, value: fn(&mut T) -> &mut Cell) {
        let known: HashSet<_> = groups.iter().map(T::key).collect();
        groups.retain_mut(|group| !self.redirect(value(group)) || !known.contains(&group.key()));
    }

    fn tabs<S: Store>(
        &mut self,
        w: &mut Workspace<S>,
        target: TabTarget,
        tabs: Vec<Tab>,
    ) -> Result<(), Error> {
        for tab in tabs {
            let mut setup = tab.setup.clone();
            self.filters(&mut setup.filters, || w.tabs_database(&target))?;
            self.groups(&mut setup.folded, |v| v);
            self.groups(&mut setup.sub_folded, |v| v);
            self.groups(&mut setup.limits, |v| &mut v.value);
            self.groups(&mut setup.hidden, |v| &mut v.value);
            if setup != tab.setup {
                self.steps.push(Staged::of(Mutation::SetTab {
                    tab: tab.id,
                    target: target.clone(),
                    change: Box::new(TabChange::between(&tab.setup, &setup)),
                }));
            }
        }
        Ok(())
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn merge_settings(
        &mut self,
        reader: &Permission,
        (table, merge): (&BlockId, &RowMerge),
    ) -> Result<(Gate, Vec<Staged>), Error> {
        let former = self
            .places_of(table, &merge.other)?
            .into_iter()
            .skip(1)
            .map(|(_, row)| row)
            .collect();
        let mut settings = Settings {
            merge,
            former,
            blocked: false,
            steps: Vec::new(),
        };
        let mut pages = self.pages_with_rows(|w, block| {
            let tabs = w.own_tabs(block)?;
            let target = TabTarget::Table {
                block: block.clone(),
            };
            settings.tabs(w, target, tabs)?;
            Ok(true)
        })?;
        pages.sort_unstable();
        pages.dedup();
        for page in pages {
            self.visiting(Document::Page(page.clone()), |w| {
                for view in w.views(&page, 0, usize::MAX)? {
                    match view.kind {
                        BlockKind::Database => {
                            let target = (page.clone(), view.id).into();
                            settings.tabs(w, target, view.tabs)?;
                        }
                        BlockKind::Chart => {
                            let block = view.block;
                            let mut setup =
                                chart::stored(w.page_doc(&page)?, &block).ok_or(Error::NotFound)?;
                            if let Some(ChartSource::Table(table)) = &setup.source
                                && settings.filters(&mut setup.filters, || {
                                    w.database(table)?.ok_or(Error::NotFound)
                                })?
                            {
                                settings.steps.push(Staged::of(Mutation::SetChart {
                                    page: page.clone(),
                                    block,
                                    setup,
                                }));
                            }
                        }
                        _ => {}
                    }
                }
                Ok::<_, Error>(())
            })?;
        }
        for mut rule in automation::read(self.doc(&Document::Workspace)?) {
            let mut changed = false;
            let inputs = rule.setup.inputs_mut();
            for (table, filters) in inputs.filters {
                changed |=
                    settings.filters(filters, || self.database(table)?.ok_or(Error::NotFound))?;
            }
            for (_, _, cell) in inputs.cells {
                changed |= settings.redirect(cell);
            }
            if changed {
                settings.steps.push(Staged::of(Mutation::SetAutomation {
                    automation: rule.id,
                    setup: Box::new(rule.setup),
                }));
            }
        }
        if settings.blocked {
            return Err(unreachable());
        }
        let mut gate = Gate::Apply;
        for step in &settings.steps {
            if self
                .merge_gate(reader, &step.mutation)
                .map_err(|_| unreachable())?
                == Gate::Propose
            {
                gate = Gate::Propose;
            }
        }
        Ok((gate, settings.steps))
    }

    fn merge_gate(&mut self, reader: &Permission, change: &Mutation) -> Result<Gate, Error> {
        self.admit(change)?;
        let scope = scope_of(change).ok_or_else(unreachable)?;
        if !self.reads_scope(reader, &scope)? {
            return Err(unreachable());
        }
        if let Mutation::SetTab { target, change, .. } = change {
            let filters = change.filters.as_deref().unwrap_or_default();
            let hidden = match target {
                TabTarget::View { page, view } => {
                    let plan = self.joined_plan(reader, page, view)?;
                    plan.from.incomplete || filters.iter().any(|f| plan.withholding(&f.field).0 > 0)
                }
                TabTarget::Table { block } => {
                    let area = self.live_table_area(block)?;
                    if let Some(page) = self.parent_in(block, &area)?
                        && !self.reads_scope(reader, &crate::role::Scope::Page(page))?
                    {
                        return Err(unreachable());
                    }
                    let db = self.database(block)?.ok_or_else(unreachable)?;
                    let hidden = self.hidden_fields(reader, block, &db, &[])?;
                    filters.iter().any(|f| hidden.contains(&f.field))
                }
            };
            if hidden {
                return Err(unreachable());
            }
        }
        if let Mutation::SetAutomation { setup, .. } = change
            && !self.reads_automation(reader, setup)?
        {
            return Err(unreachable());
        }
        self.gate(reader, change)
    }

    pub(crate) fn write_merge_settings(
        &mut self,
        steps: &[Staged],
        by_person: bool,
    ) -> Result<Written, Error> {
        let mut written = Written::default();
        for step in steps {
            let result = match &step.mutation {
                Mutation::SetAutomation { automation, setup } => {
                    self.redirect_automation(automation, setup, by_person)
                }
                change => self.write(change, false),
            };
            written.absorb(result.inspect_err(|_| self.rollback())?);
        }
        Ok(written)
    }
}
