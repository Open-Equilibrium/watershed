use std::path::Path;

use liquid_core::{
    Actor, AreaId, BlockId, Chart, ChartRead, CommentId, Error, FieldId, Found, GrantState,
    GroupUnit, GroupsShown, Hit, OverTime, PageId, Permission, RowId, RowPlace, RowQuery,
    RowsShown, SubGrouping, SubGroups, Used, ViewId, Workspace,
};

use crate::api::cells::BridgeRowId;
use crate::api::comment::BridgeComments;
use crate::api::database::{BridgeMatch, BridgeRow};
use crate::api::joined::{BridgeConversion, BridgeJoinedTable, BridgeJoinedTables};
use crate::api::replica::LiquidWorkspace;
use crate::api::role::BridgeRoleAllows;
use crate::api::several_rows::BridgeRowsShown;
use crate::api::workspace::{
    BridgeAgentGrant, BridgeAnswer, BridgeChange, BridgeFound, BridgeHit, BridgePageText,
    BridgeQuery, BridgeQueryKind as Kind, BridgeResource, BridgeShown,
};
use crate::charts::Settled;
use crate::given::{each, each_given, given, units, window};
use crate::message::message;
use crate::mirror::Mirror;
use crate::mirror::database::{filters, sorts, totals};
use crate::replica_store::Replica;
use crate::state::{Charted, Inner};
use crate::threads;

const SEARCHED: [(Found, BridgeFound); 7] = [
    (Found::Page, BridgeFound::Page),
    (Found::Table, BridgeFound::Table),
    (Found::Text, BridgeFound::Text),
    (Found::Source, BridgeFound::Source),
    (Found::Row, BridgeFound::Row),
    (Found::Media, BridgeFound::Media),
    (Found::Comment, BridgeFound::Comment),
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

    pub(crate) fn every(query: &'a BridgeQuery) -> Result<Self, String> {
        Ok(Self {
            query,
            start: units(query.start, "start")?,
            limit: units(query.limit, "limit")?,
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

    fn row(&self) -> Result<Option<RowId>, String> {
        given(&self.query.row, "row")
    }

    fn row_place(&self, workspace: &mut Workspace<Replica>) -> Result<Option<RowPlace>, Unread> {
        Ok(match self.row()? {
            Some(row) => workspace.place_of_row(&self.block()?, &row)?,
            None => workspace.row_place(&self.page()?)?,
        })
    }

    fn view(&self) -> Result<Option<ViewId>, String> {
        given(&self.query.view, "view")
    }

    fn followed(&self, mut uses: Vec<Used>) -> Vec<BridgeResource> {
        let mut asked = self.query.filters.iter().chain(&self.query.within);
        if asked.any(|filter| filter.matches == BridgeMatch::Moving) {
            uses.push(Used::Today);
        }
        uses.mirror()
    }

    fn asked_rows(&self) -> Result<RowQuery, Unread> {
        let query = self.query;
        let search = query.search.clone();
        if search
            .as_ref()
            .is_some_and(|search| search.chars().count() > liquid_core::MAX_FILTER_TEXT)
        {
            return Err(Unread("the search is too long".into()));
        }
        Ok(RowQuery {
            sorts: sorts(&query.sorts)?,
            filters: filters(&query.filters)?,
            within: filters(&query.within)?,
            start: self.start,
            limit: self.limit,
            unit: query
                .group_unit
                .map_or(GroupUnit::default(), Mirror::mirror),
            search,
            totals: totals(&query.totals)?,
            empty_groups: query.empty_groups,
        })
    }

    fn rows(
        &self,
        workspace: &mut Workspace<Replica>,
        table: &BlockId,
    ) -> Result<RowQuery, Unread> {
        let page: Option<PageId> = given(&self.query.page, "page")?;
        Ok(workspace.on_page(page.as_ref(), table, self.asked_rows()?)?)
    }

    pub(crate) fn rows_shown(
        &self,
        workspace: &mut Workspace<Replica>,
        shown: &BridgeRowsShown,
    ) -> Result<(BlockId, RowsShown), String> {
        let table = self.block()?;
        let query = self.rows(workspace, &table);
        let query = query.map_err(|Unread(refusal)| refusal)?;
        let groups = each(&shown.groups, |groups| {
            Ok(GroupsShown {
                shown: filters(&groups.shown)?,
                hidden: filters(&groups.hidden)?,
            })
        })?;
        let query = RowQuery {
            start: 0,
            limit: usize::MAX,
            ..query
        };
        Ok((table, RowsShown { query, groups }))
    }

    pub(crate) fn row_ids(
        &self,
        workspace: &mut Workspace<Replica>,
    ) -> Result<Vec<BridgeRowId>, String> {
        let found = workspace.on_one_day(|workspace| self.found_ids(workspace));
        found.map_err(|Unread(refusal)| refusal)
    }

    fn found_ids(&self, workspace: &mut Workspace<Replica>) -> Result<Vec<BridgeRowId>, Unread> {
        if let Some(view) = self.view()? {
            let (page, query) = (self.page()?, self.asked_rows()?);
            let owner = &Permission::Owner;
            let rows = workspace.joined_row_ids(owner, &page, &view, &query)?;
            let shown = rows.into_iter().map(|(table, row)| BridgeRowId {
                table: Some(table.mirror()),
                row: row.mirror(),
            });
            return Ok(shown.collect());
        }
        let table = self.block()?;
        let rows = match self.row()? {
            Some(row) => {
                let rows = workspace.one_row(&table, &row)?.rows.into_iter();
                rows.map(|row| row.id).collect()
            }
            None => {
                let query = self.rows(workspace, &table)?;
                workspace.row_ids(&table, &query)?
            }
        };
        let shown = rows.into_iter().map(|row| BridgeRowId {
            table: None,
            row: row.mirror(),
        });
        Ok(shown.collect())
    }

    fn planned(
        &self,
        inner: &mut Inner,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Option<(Vec<BridgeChange>, ChartRead)>, String> {
        let read = inner.workspace.read_chart(page, block).map_err(message)?;
        Ok(read.map(|read| {
            let own = Used::Block(page.clone(), block.clone());
            let uses = read.uses().iter().cloned().chain([own]);
            let from = uses.map(|used| inner.subscriptions.standing(used.mirror()));
            (from.collect(), read)
        }))
    }

    pub(crate) fn chart(&self, of: &LiquidWorkspace) -> Result<BridgeAnswer, String> {
        let (page, block) = (self.page()?, self.block()?);
        let charted = |inner: &mut Inner, drawn_from, settled: Settled<Chart>| {
            if let Settled::OverTime(plan, _) = &settled {
                let page = page.clone();
                let tables = plan.tables().cloned().collect();
                inner
                    .charted
                    .insert(block.clone(), Charted { page, tables });
            } else {
                inner.charted.remove(&block);
            }
            let chart = settled.chart();
            Ok(BridgeAnswer {
                follows: chart.uses.clone().mirror(),
                drawn_from,
                chart: Some(chart.mirror()),
                ..nothing()
            })
        };
        let read = |inner: &mut Inner| self.planned(inner, &page, &block);
        let answer = of.settled(read, OverTime::draw, charted)?;
        Ok(answer.unwrap_or_else(nothing))
    }

    pub(crate) fn chart_moves(&self, of: &LiquidWorkspace) -> Result<BridgeAnswer, String> {
        let (page, block) = (self.page()?, self.block()?);
        let step = self.query.step.as_deref().ok_or("the step is missing")?;
        let named = |inner: &mut Inner, mut drawn_from: Vec<BridgeChange>, settled| {
            let Settled::OverTime(plan, moves) = settled else {
                return Ok(nothing());
            };
            let moves = inner.workspace.chart_moves(&plan, moves).map_err(message)?;
            let named = moves.named.iter().cloned();
            let mut follows: Vec<BridgeResource> =
                named.map(Used::Table).map(Mirror::mirror).collect();
            follows.retain(|named| drawn_from.iter().all(|from| from.resource != *named));
            for named in &follows {
                drawn_from.push(inner.subscriptions.standing(named.clone()));
            }
            Ok(BridgeAnswer {
                follows,
                drawn_from,
                moves: Some(moves.mirror()),
                ..nothing()
            })
        };
        let read = |inner: &mut Inner| self.planned(inner, &page, &block);
        let answer = of.settled(read, |plan| plan.moves(step), named)?;
        Ok(answer.unwrap_or_else(nothing))
    }

    fn sub_groups(
        &self,
        workspace: &mut Workspace<Replica>,
        field: &FieldId,
        sub: &SubGrouping,
        answer: BridgeAnswer,
    ) -> Result<BridgeAnswer, Unread> {
        let Some(view) = self.view()? else {
            let table = self.block()?;
            let query = self.rows(workspace, &table)?;
            let mut found = workspace.sub_groups(&table, &query, field, sub)?;
            let follows = self.followed(std::mem::take(&mut found.uses));
            return Ok(split(found, follows, answer));
        };
        let (page, query) = (self.page()?, self.asked_rows()?);
        let asked = (field, sub);
        let owner = &Permission::Owner;
        let mut found = workspace.joined_sub_groups(owner, &page, &view, &query, asked)?;
        let follows = self.followed(std::mem::take(&mut found.uses));
        Ok(split(found, follows, answer))
    }

    pub(crate) fn answer(
        &self,
        workspace: &mut Workspace<Replica>,
        registry: Option<&Path>,
    ) -> Result<BridgeAnswer, String> {
        workspace
            .on_one_day(|workspace| self.read(workspace, registry))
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
            Kind::PageText => {
                let page = self.page()?;
                for (view, text) in workspace.view_texts(&page)? {
                    answer.page_text.push(BridgePageText {
                        view: view.id.to_string(),
                        block: view.block.to_string(),
                        kind: view.kind.mirror(),
                        text,
                    });
                }
            }
            Kind::Outline => {
                answer.outline = workspace
                    .outline(&Permission::Owner, &self.page()?)?
                    .mirror();
            }
            Kind::Section => {
                let section = workspace.section(&self.page()?, &self.block()?)?;
                answer.section = section.unwrap_or_default().mirror();
            }
            Kind::Library => {
                use liquid_core::LibraryItem;
                let entries = workspace.library(&self.area()?)?;
                answer.count = entries.len().mirror();
                for (item, parent) in self.within(entries) {
                    let (id, row) = match item {
                        LibraryItem::Page(id) => (id.to_string(), None),
                        LibraryItem::Table(id) => (
                            id.to_string(),
                            match &parent {
                                Some(page) => workspace.row_place(page)?.mirror(),
                                None => None,
                            },
                        ),
                    };
                    answer.library.push(crate::api::workspace::BridgePlacement {
                        id,
                        parent: parent.mirror(),
                        row,
                    });
                }
            }
            Kind::TablesTaken => {
                let mutation = match &self.query.page {
                    Some(_) => liquid_core::Mutation::DeletePage { page: self.page()? },
                    None => liquid_core::Mutation::DeleteTable {
                        block: self.block()?,
                    },
                };
                answer.deletion = Some(workspace.deletion(&mutation)?.mirror());
            }
            Kind::TableDependents => {
                let table = self.block()?;
                match self.row()? {
                    Some(row) => {
                        answer.dependents = workspace.row_dependents(&table, &row)?.mirror();
                    }
                    None => {
                        answer.dependents = workspace.table_dependents(&table)?.mirror();
                        if workspace.table_header(&table)?.is_some() {
                            answer.count = workspace.written_row_pages(&table)?.len().mirror();
                        }
                    }
                }
            }
            Kind::RowPage => {
                if let Some(place) = self.row_place(workspace)? {
                    if place.written {
                        answer.text = workspace.page_excerpt(&place.page)?;
                    }
                    answer.earlier_page = workspace.earlier_page(&place.page)?.mirror();
                    answer.row_page = Some(place.mirror());
                }
            }
            Kind::BlockMarkdown => {
                let view = self.view()?.ok_or("view is missing")?;
                answer.text = Some(workspace.block_markdown(&self.page()?, &view)?);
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
                answer.count = drawing.as_ref().map_or(0, |read| read.until.into());
                answer.drawing = drawing.mirror();
            }
            Kind::Calculation => {
                if let Some(calculation) = workspace.calculation(&self.page()?, &self.block()?)? {
                    answer.follows = calculation.uses.mirror();
                    answer.lines = calculation.lines.mirror();
                }
            }
            Kind::Chart | Kind::ChartMoves => {
                return Err("a Chart is read outside the Workspace".into());
            }
            Kind::Conversation => {
                answer.conversation = workspace
                    .conversation(&self.page()?, &self.block()?)?
                    .mirror()
            }
            Kind::Embed => {
                if let Some((embed, entered_here)) =
                    workspace.embed(&self.page()?, &self.block()?)?
                {
                    answer.embed = Some(embed.mirror());
                    answer.entered_here = entered_here;
                }
            }
            Kind::Database => {
                let table = self.block()?;
                let header = workspace.table_header(&table)?;
                if let Some(schema) = &header
                    && self.query.page.is_some()
                {
                    let (count, rows) = workspace.opening_rows(&table, schema, self.limit)?;
                    answer.count = count.mirror();
                    answer.rows = rows.mirror();
                }
                answer.database = header.mirror();
            }
            Kind::JoinedTables => {
                let (page, view) = (self.page()?, self.view()?.ok_or("view is missing")?);
                let chosen = each_given(&self.query.tables, "table")?;
                let shown = if chosen.is_empty() {
                    workspace.joined_tables(&Permission::Owner, &page, &view)?
                } else {
                    workspace.joined_choice(&Permission::Owner, &page, &view, &chosen)?
                };
                let mut tables = Vec::new();
                for table in shown.tables {
                    let database = workspace.database(&table.id)?;
                    tables.push(BridgeJoinedTable {
                        id: table.id.mirror(),
                        name: table.name,
                        fields: database.map_or_else(Vec::new, |known| known.fields.mirror()),
                    });
                }
                answer.joined = Some(BridgeJoinedTables {
                    tables,
                    columns: shown.columns.mirror(),
                    incomplete: shown.incomplete,
                });
            }
            Kind::Surplus => {
                let field: FieldId = given(&self.query.field, "field")?;
                let table = self.block()?;
                let found = workspace.surplus(&table, &field, self.start, self.limit)?;
                if self.start == 0 {
                    answer.text = Some(workspace.field_mark(&table, &field, true)?);
                }
                answer.conversion = Some(BridgeConversion {
                    values: found.rows.mirror(),
                    fitting: (found.rows - found.count).mirror(),
                    kept: Vec::new(),
                });
                answer.rows = found.shown.mirror();
            }
            Kind::Rows if self.query.view.is_some() => {
                let (page, view) = (self.page()?, self.view()?.ok_or("view is missing")?);
                let query = self.asked_rows()?;
                let rows = workspace.joined_rows(&Permission::Owner, &page, &view, &query)?;
                answer.totals = rows.totals.mirror();
                answer.follows = self.followed(rows.uses);
                answer.count = rows.count.mirror();
                answer.rows = rows.rows.mirror();
                answer.incomplete = rows.incomplete;
            }
            Kind::Rows => {
                let table = self.block()?;
                if let Some(field) = &self.query.field {
                    answer.text =
                        Some(workspace.field_mark(&table, &given(field, "field")?, false)?);
                }
                let rows = match self.row()? {
                    Some(row) => workspace.one_row(&table, &row)?,
                    None => {
                        let query = self.rows(workspace, &table)?;
                        workspace.rows(&table, &query)?
                    }
                };
                answer.totals = rows.totals.mirror();
                answer.follows = self.followed(rows.uses);
                answer.count = rows.count.mirror();
                answer.rows = rows.rows.mirror();
            }
            Kind::Search => {
                let text = self.query.search.as_deref().unwrap_or_default();
                let kinds = SEARCHED.map(|(kind, _)| kind);
                let mut hits = workspace.search_each(text, &kinds, self.limit)?;
                for (kind, found) in SEARCHED {
                    let of_kind = hits.extract_if(.., |hit| hit.found == kind).collect();
                    answer.hits.extend(placed(workspace, found, of_kind)?);
                }
            }
            Kind::IdAtEnd => {
                let text = self.query.search.as_deref().unwrap_or_default();
                if let Some((id, hits)) = workspace.id_at_end(text)? {
                    answer.text = Some(id);
                    answer.hits = placed(workspace, BridgeFound::Row, hits)?;
                }
            }
            Kind::IdOffer => {
                let offer = workspace.id_offer(&self.block()?, self.query.search.as_deref())?;
                answer.id_offer = Some(offer.mirror());
            }
            Kind::Groups => {
                let field: FieldId = given(&self.query.field, "field")?;
                if let Some(sub) = &self.query.sub {
                    return self.sub_groups(workspace, &field, &sub.to_core()?, answer);
                }
                if let Some(view) = self.view()? {
                    let (page, query) = (self.page()?, self.asked_rows()?);
                    let found = workspace.joined_groups(
                        &Permission::Owner,
                        &page,
                        &view,
                        &query,
                        &field,
                    )?;
                    answer.groups = found.groups.mirror();
                    answer.follows = self.followed(found.uses);
                    return Ok(answer);
                }
                let table = self.block()?;
                let query = self.rows(workspace, &table)?;
                let found = workspace.groups(&table, &query, &field)?;
                answer.groups = found.groups.mirror();
                answer.follows = self.followed(found.uses);
            }
            Kind::Tables => (answer.count, answer.tables) = self.part(workspace.every_table()?),
            Kind::Automations => {
                let automations = workspace.automations()?;
                answer.count = automations.len().mirror();
                let automations: Vec<_> = self.within(automations).collect();
                let reverted = workspace.reverted_runs(&automations)?;
                for automation in automations {
                    let undone = automation
                        .last
                        .as_ref()
                        .and_then(|last| last.run.as_ref())
                        .is_some_and(|id| reverted.contains(id));
                    let stopped = workspace.stop_reason(&automation)?;
                    let mut shown = automation.mirror();
                    if let Some(last) = &mut shown.last {
                        last.stopped = stopped;
                        last.reverted = undone;
                    }
                    answer.automations.push(shown);
                }
            }
            Kind::Apps => answer.apps = workspace.apps()?.mirror(),
            Kind::App if self.query.search.is_some() => {
                let href = self.query.search.as_deref().unwrap_or_default();
                answer.row_page = workspace
                    .app_row(&Permission::Owner, &self.page()?, &self.block()?, href)?
                    .mirror();
            }
            Kind::App => {
                let (page, block) = (self.page()?, self.block()?);
                let summary = match self.view()? {
                    Some(view) => {
                        let (summary, count) = workspace.app_view_summary(&page, &block, &view)?;
                        answer.count = count.mirror();
                        summary
                    }
                    None => workspace.app_summary(&page, &block)?,
                };
                answer.app = Some(summary.mirror());
            }
            Kind::AppDraft => {
                answer.app = workspace.agent_draft(&self.block()?)?.map(Mirror::mirror);
            }
            Kind::Roles => (answer.count, answer.roles) = self.part(workspace.roles()?),
            Kind::Proposals => {
                for proposal in workspace.proposals()? {
                    let under = workspace.proposed_under(&proposal)?;
                    let loss = workspace.proposed_loss(&proposal)?;
                    let mut shown: crate::api::workspace::BridgeProposal = proposal.mirror();
                    shown.loss = loss.mirror();
                    if let Some(under) = under {
                        (shown.under, shown.joins) = (Some(under.title), under.template);
                    }
                    answer.proposals.push(shown);
                }
            }
            Kind::AgentGrants => {
                for mut grant in workspace.agent_grants()? {
                    if let Some(profile) = registry
                        .and_then(|folder| threads::profile_on(folder, &grant.host, &grant.thread))
                    {
                        grant.profile = profile;
                    }
                    let offered = match grant.state {
                        GrantState::Requested => workspace.roles_within(&grant.profile)?,
                        _ => Vec::new(),
                    };
                    let mut shown: BridgeAgentGrant = grant.mirror();
                    shown.offered = offered.mirror();
                    answer.agent_grants.push(shown);
                }
            }
            Kind::LinkedFrom => {
                let (page, start, limit) = (self.page()?, self.start, self.limit);
                let found = workspace.linked_from(&Permission::Owner, &page, start, limit)?;
                answer.count = found.count.mirror();
                answer.linked_from = found.links.mirror();
            }
            Kind::Comments => {
                let page = self.page()?;
                let all = workspace.comments(&page)?;
                let mut comments = BridgeComments::of(all, |all| self.within(all).collect());
                for (id, worker) in workspace.workers_on(&page)? {
                    let shown = comments.comments.iter_mut();
                    if let Some(comment) = shown.into_iter().find(|on| on.id == id.as_str()) {
                        comment.asked.push(worker.mirror());
                    }
                }
                answer.comments = Some(comments);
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
            Kind::TableViews if self.query.page.is_some() => {
                answer.count = workspace
                    .other_table_pages(&self.block()?, &self.page()?)?
                    .mirror();
            }
            Kind::TableViews => {
                let table = self.block()?;
                let (page, opened) = workspace.table_view(&Permission::Owner, &table)?;
                answer.views.push(opened.mirror());
                if let Some(page) = page {
                    answer
                        .follows
                        .push(BridgeResource::of(&liquid_core::Changed::Views(page)));
                }
                let shown = workspace.table_views(&table)?;
                answer.count = shown.len().mirror();
                for (page, view) in self.within(shown) {
                    let found = match workspace.view(&page, &view) {
                        Err(liquid_core::Error::NotFound) => continue,
                        other => other?,
                    };
                    if let Some(shown) = found {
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

fn placed(
    workspace: &mut Workspace<Replica>,
    found: BridgeFound,
    hits: Vec<Hit>,
) -> Result<Vec<BridgeHit>, Error> {
    hits.into_iter()
        .map(|hit| {
            let place = hit_place(workspace, &hit)?;
            let author = hit_author(workspace, &hit)?;
            let mut last = 0;
            let mut offset = 0;
            let dates = hit
                .dates
                .into_iter()
                .flat_map(|date| [date.start, date.end])
                .map(|end| {
                    offset += hit.text[last..end].encode_utf16().count();
                    last = end;
                    offset.mirror()
                })
                .collect();
            Ok(BridgeHit {
                dates,
                found,
                author: author.mirror(),
                id: hit.id,
                page: hit.page.mirror(),
                row_page: place.mirror(),
                text: hit.text,
                shown_id: hit.shown_id,
            })
        })
        .collect()
}

fn hit_place(workspace: &mut Workspace<Replica>, hit: &Hit) -> Result<Option<RowPlace>, Error> {
    match (&hit.page, hit.found) {
        (Some(page), Found::Text | Found::Media | Found::Comment) => workspace.row_place(page),
        (_, Found::Row) => {
            let Some((table, row)) = hit.id.split_once('/') else {
                return Ok(None);
            };
            let (Some(table), Some(row)) = (BlockId::parse(table), RowId::parse(row)) else {
                return Ok(None);
            };
            workspace.place_of_row(&table, &row)
        }
        _ => Ok(None),
    }
}

fn hit_author(workspace: &mut Workspace<Replica>, hit: &Hit) -> Result<Option<Actor>, Error> {
    let (Found::Comment, Some(page)) = (hit.found, &hit.page) else {
        return Ok(None);
    };
    let Some(id) = CommentId::parse(&hit.id) else {
        return Ok(None);
    };
    Ok(workspace.comment(page, &id)?.map(|comment| comment.author))
}

struct Unread(String);

impl From<&str> for Unread {
    fn from(refusal: &str) -> Self {
        Self(refusal.to_owned())
    }
}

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

fn split<R: Mirror<BridgeRow>>(
    found: SubGroups<R>,
    follows: Vec<BridgeResource>,
    answer: BridgeAnswer,
) -> BridgeAnswer {
    BridgeAnswer {
        groups: found.groups.mirror(),
        subs: found.subs.mirror(),
        count: found.left.mirror(),
        follows,
        ..answer
    }
}

fn nothing() -> BridgeAnswer {
    BridgeAnswer {
        deletion: None,
        library: Vec::new(),
        revision: 0,
        dependents: Vec::new(),
        apps: Vec::new(),
        app: None,
        proposals: Vec::new(),
        agent_grants: Vec::new(),
        id_offer: None,
        agent_roles: Vec::new(),
        formulas: Vec::new(),
        areas: Vec::new(),
        pages: Vec::new(),
        views: Vec::new(),
        page_text: Vec::new(),
        count: 0,
        arranged: false,
        text: None,
        section: Vec::new(),
        language: None,
        media: None,
        drawing: None,
        database: None,
        joined: None,
        conversion: None,
        incomplete: false,
        rows: Vec::new(),
        row_page: None,
        earlier_page: None,
        groups: Vec::new(),
        outline: Vec::new(),
        subs: Vec::new(),
        hits: Vec::new(),
        tables: Vec::new(),
        shown: Vec::new(),
        icon: None,
        unsaved: None,
        lines: Vec::new(),
        totals: Vec::new(),
        chart: None,
        conversation: None,
        embed: None,
        entered_here: false,
        follows: Vec::new(),
        drawn_from: Vec::new(),
        moves: None,
        automations: Vec::new(),
        roles: Vec::new(),
        allows: Vec::new(),
        comments: None,
        linked_from: Vec::new(),
    }
}
