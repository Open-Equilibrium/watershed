use std::path::Path;

use liquid_core::{AreaId, BlockId, Error, FieldId, Found, GroupUnit, PageId, RowQuery, Workspace};

use crate::api::role::BridgeRoleAllows;
use crate::api::workspace::{BridgeAnswer, BridgeQuery, BridgeQueryKind as Kind, BridgeShown};
use crate::given::{given, window};
use crate::message::message;
use crate::mirror::Mirror;
use crate::mirror::database::{filter, filters, sorts, totals};
use crate::replica_store::Replica;
use crate::threads;

const SEARCHED: [Found; 6] = [
    Found::Page,
    Found::Table,
    Found::Text,
    Found::Source,
    Found::Row,
    Found::Media,
];

pub(crate) struct Asked<'a> {
    query: &'a BridgeQuery,
    start: usize,
    limit: usize,
}

impl<'a> Asked<'a> {
    pub(crate) fn new(query: &'a BridgeQuery) -> Result<Self, String> {
        let (start, limit) = window(query.start, query.limit)?;
        Ok(Self {
            query,
            start,
            limit,
        })
    }

    fn area(&self) -> Result<AreaId, String> {
        given(&self.query.area, "area")
    }

    fn page(&self) -> Result<PageId, String> {
        given(&self.query.page, "page")
    }

    fn block(&self) -> Result<BlockId, String> {
        given(&self.query.block, "block")
    }

    fn within<A>(&self, items: Vec<A>) -> impl Iterator<Item = A> + use<A> {
        items.into_iter().skip(self.start).take(self.limit)
    }

    fn part<A: Mirror<B>, B>(&self, items: Vec<A>) -> (i64, Vec<B>) {
        let count = items.len().mirror();
        (count, self.within(items).map(Mirror::mirror).collect())
    }

    fn rows(&self) -> Result<RowQuery, String> {
        let query = self.query;
        let search = query.search.clone();
        if search
            .as_ref()
            .is_some_and(|search| search.chars().count() > liquid_core::MAX_FILTER_TEXT)
        {
            return Err("the search is too long".into());
        }
        Ok(RowQuery {
            sorts: sorts(&query.sorts)?,
            filters: filters(&query.filters)?,
            within: query.within.as_ref().map(filter).transpose()?,
            start: self.start,
            limit: self.limit,
            unit: query
                .group_unit
                .map_or(GroupUnit::default(), Mirror::mirror),
            search,
            totals: totals(&query.totals)?,
        })
    }

    pub(crate) fn answer(
        &self,
        workspace: &mut Workspace<Replica>,
        registry: Option<&Path>,
    ) -> Result<BridgeAnswer, String> {
        self.read(workspace, registry)
            .map_err(|Unread(refusal)| refusal)
    }

    fn read(
        &self,
        workspace: &mut Workspace<Replica>,
        registry: Option<&Path>,
    ) -> Result<BridgeAnswer, Unread> {
        let mut answer = nothing();
        match self.query.kind {
            Kind::Workspace => {
                let (name, icon) = workspace.name_and_icon()?;
                answer.text = Some(name);
                answer.icon = Some(icon);
            }
            Kind::Areas => (answer.count, answer.areas) = self.part(workspace.areas()?),
            Kind::Pages => {
                let area = self.area()?;
                let pages = match self.query.page {
                    Some(_) => {
                        let entry = workspace.page_entry(&area, &self.page()?)?;
                        entry.into_iter().collect()
                    }
                    None => workspace.pages(&area)?,
                };
                (answer.count, answer.pages) = self.part(pages);
            }
            Kind::Views => {
                let page = self.page()?;
                answer.count = workspace.view_count(&page)?.mirror();
                answer.arranged = workspace.arranged(&page)?;
                answer.views = workspace.views(&page, self.start, self.limit)?.mirror();
            }
            Kind::Section => {
                let section = workspace.section(&self.page()?, &self.block()?)?;
                answer.section = section.unwrap_or_default().mirror();
            }
            Kind::TableDependents => {
                answer.dependents = workspace.table_dependents(&self.block()?)?.mirror();
            }
            Kind::BlockMarkdown => {
                answer.text = Some(workspace.block_markdown(&self.page()?, &self.block()?)?);
            }
            Kind::Code => {
                if let Some(code) = workspace.code(&self.page()?, &self.block()?)? {
                    answer.text = Some(code.text);
                    answer.language = Some(code.language);
                }
            }
            Kind::Math => answer.text = workspace.math(&self.page()?, &self.block()?)?,
            Kind::Media => {
                answer.media = workspace.media(&self.page()?, &self.block()?)?.mirror();
            }
            Kind::Drawing => {
                let at = |index| u32::try_from(index).unwrap_or(u32::MAX);
                let pages = at(self.start)..at(self.start.saturating_add(self.limit));
                let drawing = workspace.drawing(&self.page()?, &self.block()?, pages)?;
                answer.drawing = drawing.mirror();
            }
            Kind::Calculation => {
                if let Some(calculation) = workspace.calculation(&self.page()?, &self.block()?)? {
                    answer.follows = calculation.uses.mirror();
                    answer.lines = calculation.lines.mirror();
                }
            }
            Kind::Chart => {
                if let Some(chart) = workspace.chart(&self.page()?, &self.block()?)? {
                    answer.follows = chart.uses.clone().mirror();
                    answer.chart = Some(chart.mirror());
                }
            }
            Kind::Conversation => {
                answer.conversation = workspace
                    .conversation(&self.page()?, &self.block()?)?
                    .mirror()
            }
            Kind::Database => answer.database = workspace.database(&self.block()?)?.mirror(),
            Kind::Rows => {
                let rows = workspace.rows(&self.block()?, &self.rows()?)?;
                answer.totals = rows.totals.mirror();
                answer.follows = rows.uses.mirror();
                answer.count = rows.count.mirror();
                answer.rows = rows.rows.mirror();
            }
            Kind::Search => {
                let text = self.query.search.as_deref().unwrap_or_default();
                for found in SEARCHED {
                    let hits = workspace.search(text, found, self.limit)?;
                    answer.hits.extend(hits.into_iter().map(Mirror::mirror));
                }
            }
            Kind::Groups => {
                let field: FieldId = given(&self.query.field, "field")?;
                let groups = workspace.groups(&self.block()?, &self.rows()?, &field)?;
                answer.groups = groups.mirror();
            }
            Kind::Tables => (answer.count, answer.tables) = self.part(workspace.tables()?),
            Kind::Automations => {
                let automations = workspace.automations()?;
                answer.count = automations.len().mirror();
                for automation in self.within(automations) {
                    let stopped = workspace.stop_reason(&automation)?;
                    let mut shown = automation.mirror();
                    if let Some(last) = &mut shown.last {
                        last.stopped = stopped;
                    }
                    answer.automations.push(shown);
                }
            }
            Kind::Apps => answer.apps = workspace.apps()?.mirror(),
            Kind::App => {
                let summary = workspace.app_summary(&self.page()?, &self.block()?)?;
                answer.app = Some(summary.mirror());
            }
            Kind::Roles => (answer.count, answer.roles) = self.part(workspace.roles()?),
            Kind::Proposals => answer.proposals = workspace.proposals()?.mirror(),
            Kind::AgentGrants => {
                let mut grants = workspace.agent_grants()?;
                for grant in &mut grants {
                    if let Some(profile) = registry
                        .and_then(|folder| threads::profile_on(folder, &grant.host, &grant.thread))
                    {
                        grant.profile = profile;
                    }
                }
                answer.agent_grants = grants.mirror();
            }
            Kind::AgentRoles => answer.agent_roles = workspace.agent_roles()?.mirror(),
            Kind::Formulas => {
                answer.formulas = workspace.formula_last_values(&self.block()?)?.mirror();
            }
            Kind::Allows => {
                let block = self.block()?;
                for role in workspace.roles()? {
                    answer.allows.push(BridgeRoleAllows {
                        allows: workspace.allows(&role.id, &block)?.mirror(),
                        role: role.id.mirror(),
                    });
                }
            }
            Kind::TableViews => {
                let shown = workspace.table_views(&self.block()?)?;
                answer.count = shown.len().mirror();
                for (page, view) in self.within(shown) {
                    if let Some(shown) = workspace.view(&page, &view)? {
                        answer.shown.push(BridgeShown {
                            page: page.mirror(),
                            view: view.mirror(),
                            title: shown.title,
                            tabs: shown.tabs.mirror(),
                        });
                    }
                }
            }
        }
        Ok(answer)
    }
}

struct Unread(String);

impl From<String> for Unread {
    fn from(refusal: String) -> Self {
        Self(refusal)
    }
}

impl From<Error> for Unread {
    fn from(error: Error) -> Self {
        Self(message(error))
    }
}

fn nothing() -> BridgeAnswer {
    BridgeAnswer {
        dependents: Vec::new(),
        apps: Vec::new(),
        app: None,
        proposals: Vec::new(),
        agent_grants: Vec::new(),
        agent_roles: Vec::new(),
        formulas: Vec::new(),
        areas: Vec::new(),
        pages: Vec::new(),
        views: Vec::new(),
        count: 0,
        arranged: false,
        text: None,
        section: Vec::new(),
        language: None,
        media: None,
        drawing: None,
        database: None,
        rows: Vec::new(),
        groups: Vec::new(),
        hits: Vec::new(),
        tables: Vec::new(),
        shown: Vec::new(),
        icon: None,
        lines: Vec::new(),
        totals: Vec::new(),
        chart: None,
        conversation: None,
        follows: Vec::new(),
        automations: Vec::new(),
        roles: Vec::new(),
        allows: Vec::new(),
    }
}
