use std::sync::Arc;

use liquid_channel::Failure;
use serde_json::json;

use crate::cli::{Answer, Call, answer, missing, pick, sorting, usage};
use crate::cli_table::{readable_field, sorted_by};
use crate::cli_view::{column_named, wanted};
use crate::database::{Database, Field};
use crate::database_query::{Filter, Match, check_filter};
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
    let known = [Layout::Table, Layout::Board, Layout::Calendar];
    let found = known.into_iter().find(|layout| layout.key() == name);
    found.ok_or_else(|| usage("--layout takes table, board or calendar."))
}

fn except(filter: Filter) -> Filter {
    let matches = match filter.matches {
        Match::Empty => Match::NotEmpty,
        Match::Is(cell @ crate::Cell::Links(_)) | Match::AnyOf(cell) => Match::NoneOf(cell),
        Match::Is(cell) => Match::IsNot(cell),
        other => other,
    };
    Filter {
        field: filter.field,
        matches,
    }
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
        let (name, value) = pair
            .split_once('=')
            .ok_or_else(|| usage(format!("{pair} is not =-separated")))?;
        let (name, not) = match name.strip_suffix('!') {
            Some(name) => (name, true),
            None => (name, false),
        };
        let filter = match shown {
            Shown::Table(database, hidden) => {
                self.table_filter(call, (database, hidden), name, value)?
            }
            Shown::View(plan) => wanted(plan, &format!("{name}={value}"))?,
        };
        if !not {
            return Ok(filter);
        }
        let filter = except(filter);
        check_filter(shown.database(), &filter)?;
        Ok(filter)
    }

    fn shape(
        &mut self,
        call: &Call,
        shown: &Shown,
        setup: &mut TabSetup,
    ) -> Result<TabChange, Failure> {
        let mut change = TabChange::default();
        for cleared in call.strings("clear")? {
            match cleared {
                "group" => change.group = Some(None),
                "date" => change.date = Some(None),
                "where" => change.filters = Some(Vec::new()),
                "sort" => change.sorts = Some(Vec::new()),
                _ => return Err(usage(format!("--clear takes {}.", KEYS.join(", ")))),
            }
        }
        change.layout = call.text("layout").map(layout_named).transpose()?;
        if let Some(name) = call.text("group") {
            change.group = Some(Some(shown.field(name)?.id));
        }
        if let Some(name) = call.text("date") {
            let field = shown.field(name)?;
            if field.kind != FieldKind::Date {
                let told = format!("{} is no date field.", field.name);
                return Err(Failure::new("bad_value", told));
            }
            change.date = Some(Some(field.id));
        }
        let given = call.strings("where")?;
        if !given.is_empty() {
            let filters = given.into_iter();
            let filters = filters.map(|pair| self.filter_for(call, shown, pair));
            change.filters = Some(filters.collect::<Result<_, _>>()?);
        }
        let given = call.strings("sort")?;
        if !given.is_empty() {
            let sorts = given.into_iter().map(|spec| {
                let (name, descending) = sorting(spec)?;
                sorted_by(shown.database(), &shown.field(name)?, descending)
            });
            change.sorts = Some(sorts.collect::<Result<_, _>>()?);
        }
        change.onto(setup);
        match setup.layout {
            Layout::Board if setup.group.is_none() => Err(usage("A board needs --group.")),
            Layout::Calendar if setup.date.is_none() => Err(usage("A calendar needs --date.")),
            _ => Ok(change),
        }
    }

    fn started(&mut self, call: &Call, shown: &Shown) -> Result<TabSetup, Failure> {
        let layout = call
            .text("layout")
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
        let name = match call.text("name") {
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
            page,
            view,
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
        let tab = match (call.text("tab"), tabs.as_slice()) {
            (Some(given), _) => pick(given, "tab", named.collect())?,
            (None, [only]) => only.id.clone(),
            (None, _) => return Err(usage("This View has several tabs. Name one with --tab.")),
        };
        let known = tabs.into_iter().find(|known| known.id == tab);
        let mut setup = known
            .map(|known| known.setup)
            .unwrap_or_else(|| TabSetup::of(Layout::Table));
        let mut change = self.shape(call, &shown, &mut setup)?;
        change.name = call.text("name").map(str::to_owned);
        let set = Mutation::SetTab {
            page,
            view,
            tab,
            change: Box::new(change),
        };
        Ok(answer(&self.write_as(call, set)?))
    }
}
