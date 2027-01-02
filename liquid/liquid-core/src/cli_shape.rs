use std::sync::Arc;

use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::cli::{Answer, Call, answer, missing, pick, sorting, usage};
use crate::cli_table::{readable_field, sorted_by};
use crate::cli_view::{column_named, wanted};
use crate::database::{Database, Field};
use crate::database_query::Filter;
use crate::joined_query::Plan;
use crate::role::Scope;
use crate::store::Store;
use crate::{
    Created, FieldId, FieldKind, Layout, Mutation, PageId, Tab, TabChange, TabSetup, ViewId,
    Workspace,
};

const KEYS: [&str; 4] = ["group", "date", "where", "sort"];

enum Shown {
    Table(Database, Vec<FieldId>),
    View(Arc<Plan>),
}

impl Shown {
    fn database(&self) -> &Database {
        match self {
            Self::Table(database, _) => database,
            Self::View(plan) => &plan.database,
        }
    }

    fn field(&self, name: &str) -> Result<Field, Failure> {
        Ok(match self {
            Self::Table(database, hidden) => readable_field(database, hidden, name)?.clone(),
            Self::View(plan) => column_named(plan, name)?.field.clone(),
        })
    }
}

fn layout_named(name: &str) -> Result<Layout, Failure> {
    Layout::of(name).ok_or_else(|| usage("--layout takes table, board, calendar or list."))
}

impl<S: Store> Workspace<S> {
    fn shown_in(
        &mut self,
        call: &Call,
        page: &PageId,
        view: &ViewId,
    ) -> Result<(Shown, Vec<Tab>), Failure> {
        let known = self.view(page, view)?.ok_or_else(|| missing("View"))?;
        if known.joined.is_some() {
            let plan = self.joined_plan(call.permission, page, view)?;
            return Ok((Shown::View(plan), known.tabs));
        }
        if !self.may_read(call, &Scope::Table(known.block.clone()))? {
            return Err(crate::agent::unreadable().into());
        }
        let database = self.database(&known.block)?;
        let database = database.ok_or_else(|| missing("Table"))?;
        let hidden = self.hidden_fields(call.permission, &known.block, &database, &[])?;
        Ok((Shown::Table(database, hidden), known.tabs))
    }

    fn filter_for(&mut self, call: &Call, shown: &Shown, pair: &str) -> Result<Filter, Failure> {
        match shown {
            Shown::Table(database, hidden) => self.table_filter(call, (database, hidden), pair),
            Shown::View(plan) => wanted(plan, pair),
        }
    }

    fn shape(&mut self, call: &Call, shown: &Shown, setup: &mut TabSetup) -> Result<(), Failure> {
        let group = setup.group.clone();
        for cleared in call.strings("clear")? {
            match cleared {
                "group" => setup.group = None,
                "date" => setup.date = None,
                "where" => setup.filters.clear(),
                "sort" => setup.sorts.clear(),
                _ => return Err(usage(format!("--clear takes {}.", KEYS.join(", ")))),
            }
        }
        if let Some(name) = call.text("layout")? {
            setup.layout = layout_named(name)?;
        }
        if let Some(name) = call.text("group")? {
            setup.group = Some(shown.field(name)?.id);
        }
        if let Some(name) = call.text("date")? {
            let field = shown.field(name)?;
            if field.kind != FieldKind::Date {
                let told = format!("{} is no date field.", field.name);
                return Err(Failure::new("bad_value", told));
            }
            setup.date = Some(field.id);
        }
        let given = call.strings("where")?;
        if !given.is_empty() {
            let filters = given.into_iter();
            let filters = filters.map(|pair| self.filter_for(call, shown, pair));
            setup.filters = filters.collect::<Result<_, _>>()?;
        }
        let given = call.strings("sort")?;
        if !given.is_empty() {
            let sorts = given.into_iter().map(|spec| {
                let (name, descending) = sorting(spec)?;
                sorted_by(shown.database(), &shown.field(name)?, descending)
            });
            setup.sorts = sorts.collect::<Result<_, _>>()?;
        }
        if setup.group != group {
            setup.folded.clear();
        }
        match setup.layout {
            Layout::Board if setup.group.is_none() => Err(usage("A board needs --group.")),
            Layout::Calendar if setup.date.is_none() => Err(usage("A calendar needs --date.")),
            _ => Ok(()),
        }
    }

    fn started(&mut self, call: &Call, shown: &Shown) -> Result<TabSetup, Failure> {
        let layout = call
            .text("layout")?
            .map_or(Ok(Layout::Table), layout_named)?;
        let mut setup = TabSetup::of(layout);
        self.shape(call, shown, &mut setup)?;
        Ok(setup)
    }

    pub(crate) fn view_new(&mut self, call: &mut Call) -> Answer {
        let page = self.any_page_id(call, call.required("page")?)?;
        let (table, database) = self.table_named(call)?;
        let hidden = self.hidden_fields(call.permission, &table, &database, &[])?;
        let shown = Shown::Table(database, hidden);
        let setup = self.started(call, &shown)?;
        let name = match call.text("name")? {
            Some(name) => name.to_owned(),
            None => self.table_name(&table)?.unwrap_or_default(),
        };
        let add = Mutation::AddTableView {
            after: self.views(&page, 0, usize::MAX)?.pop().map(|last| last.id),
            page,
            table,
            title: name,
            tabs: vec![setup],
        };
        let applied = self.write_as(call, add)?;
        let mut done = answer(&applied);
        if let Some(Created::Block { view, .. }) = &applied.created {
            done["view"] = json!(view.to_string());
        }
        Ok(done)
    }

    pub(crate) fn view_tab(&mut self, call: &mut Call) -> Answer {
        let (page, view) = self.view_named(call)?;
        let (shown, tabs) = self.shown_in(call, &page, &view)?;
        let mut setup = self.started(call, &shown)?;
        setup.name = call.required("name")?.to_owned();
        let add = Mutation::AddTab {
            target: (page, view).into(),
            after: tabs.into_iter().next_back().map(|tab| tab.id),
            setup: Box::new(setup),
        };
        Ok(answer(&self.write_as(call, add)?))
    }

    pub(crate) fn view_set(&mut self, call: &mut Call) -> Answer {
        let (page, view) = self.view_named(call)?;
        let (shown, tabs) = self.shown_in(call, &page, &view)?;
        let named = tabs
            .iter()
            .map(|tab| (tab.id.clone(), tab.setup.name.clone()));
        let tab = match (call.text("tab")?, tabs.as_slice()) {
            (Some(given), _) => pick(given, "tab", named.collect())?,
            (None, [only]) => only.id.clone(),
            (None, _) => return Err(usage("This View has several tabs. Name one with --tab.")),
        };
        let known = tabs.into_iter().find(|known| known.id == tab);
        let was = known.map_or_else(|| TabSetup::of(Layout::Table), |known| known.setup);
        let cleared = call.strings("clear")?;
        let asked = |key: &str| {
            let given = match call.args.get(key) {
                None | Some(Value::Null) => false,
                Some(Value::Array(items)) => !items.is_empty(),
                Some(_) => true,
            };
            given || cleared.contains(&key)
        };
        let hidden = |field: &FieldId| match &shown {
            Shown::Table(_, hidden) => hidden.contains(field),
            Shown::View(plan) => plan.withholding(field).0 > 0,
        };
        if asked("group") && was.group.as_ref().is_some_and(hidden)
            || asked("where") && was.filters.iter().any(|filter| hidden(&filter.field))
            || asked("sort") && was.sorts.iter().any(|sort| hidden(&sort.field))
        {
            return Err(crate::agent::unreadable().into());
        }
        let mut now = was.clone();
        self.shape(call, &shown, &mut now)?;
        if let Some(name) = call.text("name")? {
            now.name = name.to_owned();
        }
        let change = TabChange {
            folded: TabChange::between(&was, &now).folded,
            name: asked("name").then_some(now.name),
            layout: asked("layout").then_some(now.layout),
            group: asked("group").then_some(now.group),
            date: asked("date").then_some(now.date),
            filters: asked("where").then_some(now.filters),
            sorts: asked("sort").then_some(now.sorts),
            ..TabChange::default()
        };
        let set = Mutation::SetTab {
            target: (page, view).into(),
            tab,
            change: Box::new(change),
        };
        Ok(answer(&self.write_as(call, set)?))
    }
}
