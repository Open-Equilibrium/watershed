use std::sync::Arc;

use liquid_channel::Failure;
use serde_json::json;

use crate::cli::{Answer, Call, answer, pick, sorting, usage};
use crate::cli_table::{readable_field, sorted_by};
use crate::cli_view::{column_named, wanted};
use crate::database::{Database, Field};
use crate::database_query::{Filter, Match, check_filter};
use crate::joined_query::Plan;
use crate::store::Store;
use crate::{Created, FieldId, FieldKind, Layout, Mutation, TabSetup, Workspace};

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

    fn shape(&mut self, call: &Call, shown: &Shown, setup: &mut TabSetup) -> Result<(), Failure> {
        for cleared in call.strings("clear")? {
            match cleared {
                "group" => setup.group = None,
                "date" => setup.date = None,
                "where" => setup.filters.clear(),
                "sort" => setup.sorts.clear(),
                _ => return Err(usage(format!("--clear takes {}.", KEYS.join(", ")))),
            }
        }
        if let Some(layout) = call.text("layout") {
            setup.layout = layout_named(layout)?;
        }
        if let Some(name) = call.text("group") {
            let group = Some(shown.field(name)?.id);
            if setup.group != group {
                setup.folded.clear();
            }
            setup.group = group;
        }
        if let Some(name) = call.text("date") {
            let field = shown.field(name)?;
            if field.kind != FieldKind::Date {
                let told = format!("{} is no date field.", field.name);
                return Err(Failure::new("bad_value", told));
            }
            setup.date = Some(field.id);
        }
        let given = call.strings("where")?;
        if !given.is_empty() {
            setup.filters.clear();
        }
        for pair in given {
            let filter = self.filter_for(call, shown, pair)?;
            setup.filters.push(filter);
        }
        let given = call.strings("sort")?;
        if !given.is_empty() {
            setup.sorts.clear();
        }
        for spec in given {
            let (name, descending) = sorting(spec)?;
            let field = shown.field(name)?;
            setup
                .sorts
                .push(sorted_by(shown.database(), &field, descending)?);
        }
        match setup.layout {
            Layout::Board if setup.group.is_none() => Err(usage("A board needs --group.")),
            Layout::Calendar if setup.date.is_none() => Err(usage("A calendar needs --date.")),
            _ => Ok(()),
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
        let plan = self.joined_plan(call.permission, &page, &view)?;
        let mut setup = self.started(call, &Shown::View(plan))?;
        setup.name = call.required("name")?.to_owned();
        let tabs = self.view(&page, &view)?.map(|shown| shown.tabs);
        let add = Mutation::AddTab {
            page,
            view,
            after: tabs
                .and_then(|tabs| tabs.into_iter().next_back())
                .map(|tab| tab.id),
            setup: Box::new(setup),
        };
        Ok(answer(&self.write_as(call, add)?))
    }

    pub(crate) fn view_set(&mut self, call: &mut Call) -> Answer {
        let (page, view) = self.view_named(call)?;
        let plan = self.joined_plan(call.permission, &page, &view)?;
        let tabs = self.view(&page, &view)?.map(|shown| shown.tabs);
        let tabs = tabs.unwrap_or_default();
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
        self.shape(call, &Shown::View(plan), &mut setup)?;
        if let Some(name) = call.text("name") {
            setup.name = name.to_owned();
        }
        let set = Mutation::SetTab {
            page,
            view,
            tab,
            setup: Box::new(setup),
        };
        Ok(answer(&self.write_as(call, set)?))
    }
}
