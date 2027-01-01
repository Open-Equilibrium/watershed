use crate::assign::{assign_told, fingerprint, known};
use crate::automation::fill;
use crate::revision::Known;
use crate::role::Scope;
use crate::skipped_step::field_names;
use crate::step_condition::{
    WHOLE, cell_text, field_name, looks, of_same_name, only_if_text, value,
};
use crate::store::Store;
use crate::told_name::{ToldName, quoted};
use crate::{
    AutomationId, AutomationStep, BlockId, CellChange, CellInput, Error, Field, FieldId, FillLimit,
    Mutation, Permission, Step, StepKind, Template, Trigger, Workspace,
};

impl Mutation {
    pub(crate) fn sets_automation(&self) -> bool {
        matches!(self, Self::CreateAutomation { .. }) || self.known_automation().is_some()
    }

    fn known_automation(&self) -> Option<&AutomationId> {
        match self {
            Self::SetAutomation { automation, .. }
            | Self::SetAutomationOn { automation, .. }
            | Self::SetAutomationRole { automation, .. }
            | Self::RemoveAutomation { automation } => Some(automation),
            _ => None,
        }
    }
}

fn given(own: &[Field], to: &[Field], field: &FieldId, input: &CellInput) -> String {
    match input {
        CellInput::Trigger(from) => format!("the row's {}", field_name(own, from, WHOLE)),
        CellInput::TriggerRow => "the row".into(),
        CellInput::Value(cell) => crate::step_condition::known(to, field)
            .map_or_else(|| "a value".into(), |field| cell_text(field, cell, WHOLE)),
    }
}

fn set(own: &[Field], to: &[Field], how: &str, field: &FieldId, input: &CellInput) -> String {
    format!(
        "{how}{}: {}",
        field_name(to, field, WHOLE),
        given(own, to, field, input)
    )
}

fn grouped(said: &[String]) -> String {
    match said.is_empty() {
        true => String::new(),
        false => format!(" ({})", said.join(", ")),
    }
}

fn message(own: &[Field], text: &str) -> String {
    let marks = ['“', '”'];
    let named = |id: &str| field_name(own, &FieldId::stored(id), WHOLE).replace(marks, "");
    value(&fill(text, |id| format!("{{{}}}", named(id))), WHOLE)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn automation_later(
        &mut self,
        mutation: &Mutation,
        merging: bool,
    ) -> Result<String, Error> {
        let stored = mutation.known_automation().map(|it| self.automation(it));
        let stored = stored.transpose()?;
        let on = !merging && stored.as_ref().is_none_or(|it| it.on);
        let starts = match mutation {
            Mutation::CreateAutomation { setup } | Mutation::SetAutomation { setup, .. } => {
                on && setup.starts_on_its_own()
                    && !stored
                        .as_ref()
                        .is_some_and(|it| setup.drops_conditions(&it.setup))
            }
            Mutation::SetAutomationOn { on, .. } => *on,
            _ => on && stored.as_ref().is_some_and(|it| !it.setup.asks_first()),
        };
        let before = match stored {
            Some(stored) => Some((fingerprint(&stored)?, stored.setup.name)),
            None => None,
        };
        Ok(ToldName::Automated(Box::new(mutation.clone()), before, starts).later())
    }

    pub(crate) fn automation_told(
        &mut self,
        reader: &Permission,
        mutation: &Mutation,
        before: Option<&str>,
        starts: bool,
    ) -> Result<Option<String>, Error> {
        let stored = mutation.known_automation().map(|it| self.automation(it));
        let stored = stored.map_or(Ok(None), known)?;
        let role = stored.as_ref().map(|it| it.role.clone());
        let role = role.unwrap_or_else(|| Template::CanEdit.id());
        let was = stored.map(|it| it.setup);
        let (setup, role) = match (mutation, &was) {
            (Mutation::CreateAutomation { setup } | Mutation::SetAutomation { setup, .. }, _) => {
                (setup.as_ref(), role)
            }
            (Mutation::SetAutomationRole { role, .. }, Some(was)) => (was, role.clone()),
            (_, Some(was)) => (was, role),
            _ => return Ok(None),
        };
        for table in setup.tables() {
            if !self.shows_table(reader, table)? {
                return Ok(None);
            }
        }
        let name = match (mutation, before) {
            (Mutation::SetAutomation { .. }, Some(before)) if before != setup.name => {
                format!(", until now {}", quoted(before))
            }
            (Mutation::CreateAutomation { .. } | Mutation::SetAutomation { .. }, _) => {
                String::new()
            }
            _ => format!(": {}", quoted(before.unwrap_or(&setup.name))),
        };
        let Some(trigger) = &setup.trigger else {
            return Ok(Some(name));
        };
        let own = self.fields_of(trigger.table())?;
        let table =
            self.table_told(trigger.table(), WHOLE)? + &self.place(reader, trigger.table())?;
        let mut when = match trigger {
            Trigger::DateComes(_, it, minute) => format!(
                "{} in {table} comes, at {:02}:{:02} if no time is set",
                field_name(&own, it, WHOLE),
                minute / 60,
                minute % 60
            ),
            Trigger::TimeComes(_, minute, repeat) => {
                format!("{repeat:?} at {:02}:{:02}", minute / 60, minute % 60)
            }
            Trigger::RowAdded(_) => format!("a row is added to {table}"),
            Trigger::FieldChanged(_, it) => {
                format!("{} in {table} changes", field_name(&own, it, WHOLE))
            }
            Trigger::Clicked(_, it) => {
                format!("{} in {table} is clicked", field_name(&own, it, WHOLE))
            }
        };
        if !setup.conditions.is_empty() {
            when = format!("{when}, {}", only_if_text(&own, &setup.conditions, WHOLE));
        }
        let mut steps = Vec::new();
        for step in &setup.steps {
            steps.push(self.step_told(reader, &own, step)?);
        }
        let steps = steps.join(", then ");
        let role = ToldName::Role(role).later();
        let outside = match setup.passes_outside() {
            true => ", also for rows from outside without asking",
            false => "",
        };
        let then = match (mutation, starts) {
            (Mutation::RemoveAutomation { .. }, _) => "",
            (_, true) => ". It runs from now on.",
            (_, false) => ". It stays off until a person switches it on.",
        };
        let told = format!("{name}. When {when}: {steps}. It runs as {role}{outside}{then}");
        self.names_shown(reader, &told).map(Some)
    }

    fn names_shown(&mut self, reader: &Permission, text: &str) -> Result<String, Error> {
        let titles = self.page_titles()?;
        Ok(self.names_told(reader, text, &titles, &mut Known::default()))
    }

    fn place(&mut self, reader: &Permission, table: &BlockId) -> Result<String, Error> {
        let mut all = self.every_table()?;
        let Some(own) = all.iter().find(|other| other.id == *table) else {
            return Ok(String::new());
        };
        let (shown, unnamed) = (looks(&own.name), own.name.trim().is_empty());
        all.retain(|other| looks(&other.name) == shown);
        let mut places = Vec::new();
        for other in all {
            if !self.shows_table(reader, &other.id)? {
                continue;
            }
            let mut place = format!(" in {}", ToldName::Area(other.area).later());
            for (page, _) in self.table_views(&other.id)? {
                if self.reads_scope(reader, &Scope::Page(page.clone()))? {
                    place = format!(" on {}", ToldName::Page(page).later());
                    break;
                }
            }
            places.push((other.id == *table, self.names_shown(reader, &place)?));
        }
        let place = places.iter().find(|(own, _)| *own);
        let Some((_, place)) = place.filter(|_| unnamed || places.len() > 1) else {
            return Ok(String::new());
        };
        let same = places.iter().filter(|(_, other)| other == place);
        Ok(format!(
            "{place}{}",
            of_same_name(same.map(|(own, _)| *own))
        ))
    }

    fn step_told(
        &mut self,
        reader: &Permission,
        own: &[Field],
        step: &AutomationStep,
    ) -> Result<String, Error> {
        let mut told = self.step_text(own, &StepKind::of(&step.act), WHOLE)?;
        told += &match &step.act {
            Step::Set { field, value } => {
                let input = CellInput::Value(value.clone());
                format!(" to {}", given(own, own, field, &input))
            }
            Step::Change { field, add, remove } => {
                let [add, remove] = [add, remove]
                    .map(|cell| given(own, own, field, &CellInput::Value(cell.clone())));
                format!(" (add {add}, remove {remove})")
            }
            Step::AddRow { table, cells } => {
                let to = self.fields_of(table)?;
                let cells = cells.iter();
                let cells = cells.map(|(field, input)| set(own, &to, "", field, input));
                let place = self.place(reader, table)?;
                place + &grouped(&cells.collect::<Vec<_>>())
            }
            Step::ChangeRows(change) => {
                let to = self.fields_of(&change.table)?;
                let mut said = vec![match change.filters.is_empty() {
                    true => "every row".into(),
                    false => only_if_text(&to, &change.filters, WHOLE),
                }];
                said.extend(change.cells.iter().map(|(field, change)| match change {
                    CellChange::Set(input) => set(own, &to, "", field, input),
                    CellChange::Add(input) => set(own, &to, "add to ", field, input),
                    CellChange::Remove(input) => set(own, &to, "remove from ", field, input),
                }));
                self.place(reader, &change.table)? + &grouped(&said)
            }
            Step::CreatePage {
                template,
                area,
                parent,
                title,
                row,
            } => {
                let from = ToldName::Page(template.clone()).later();
                let place = match parent {
                    Some(parent) => ToldName::Page(parent.clone()).later(),
                    None => ToldName::Area(area.clone()).later(),
                };
                let titled = title.as_ref().map_or_else(String::new, |title| {
                    format!(", titled by {}", field_name(own, title, WHOLE))
                });
                match row {
                    true => format!(" from {from} for the row"),
                    false => format!(" from {from} in {place}{titled}"),
                }
            }
            Step::Notify { message: text } => format!(" {}", message(own, text)),
            Step::Assign(assign) => {
                let task = format!("task {}", message(own, &assign.task));
                grouped(&[assign_told(assign), task])
            }
            Step::Fill(fill) => {
                let like = match fill.like {
                    0 => String::new(),
                    like => format!(" and up to {like} rows a person filled in"),
                };
                let open = match fill.unsure {
                    FillLimit::FillAll => "",
                    FillLimit::Below60 => ", leaves open below 60 %",
                    FillLimit::Below90 => ", leaves open below 90 %",
                };
                let reads = field_names(own, &fill.read, WHOLE);
                let told = value(&fill.instruction, WHOLE);
                format!(" (reads {reads}{like}, told {told}{open})")
            }
        };
        if !step.only_if.is_empty() {
            told = format!("{told}, {}", only_if_text(own, &step.only_if, WHOLE));
        }
        Ok(told)
    }
}
