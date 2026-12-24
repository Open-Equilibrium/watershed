use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use liquid_channel::CODE_LINK;

use crate::grouping::SubGrouping;
use crate::joined::{JoinedColumn, table_column};
use crate::joined_query::Plan;
use crate::markdown::{Item, Line, link_of};
use crate::role::Scope;
use crate::store::Store;
use crate::tab::{self, Layout, TabSetup};
use crate::workspace_markdown::{
    HIDDEN, LeftOut, OWN_LINK, linked_page, shown_text, source_reference,
};
use crate::{
    BlockId, BlockKind, CapabilityRef, Cell, Error, Field, FieldId, FieldKind, JoinedRow, PageId,
    Permission, RowId, RowQuery, TextMark, TextStyle, View, Workspace, calculation, database_query,
    section_value,
};

const MOST_ROWS: usize = 50;

struct Kept {
    rows: Vec<JoinedRow>,
    count: usize,
}

enum Said {
    Hidden,
    Now(String),
    Stored,
}

fn size(items: &[Item]) -> usize {
    let text = |text: &str| {
        text.chars()
            .filter(|letter| !letter.is_whitespace())
            .count()
    };
    let plain = |marks: &[TextMark]| {
        !marks
            .iter()
            .any(|mark| matches!(mark, TextMark::Value { .. }))
    };
    let each = items.iter().map(|item| match item {
        Item::Line(line) => {
            let runs = line.runs.iter().filter(|(_, marks)| plain(marks));
            runs.map(|(said, _)| text(said)).sum()
        }
        Item::Code { text: said, .. } | Item::Math(said) => text(said),
        Item::Table(rows) => rows.iter().flatten().map(|cell| text(cell)).sum(),
        Item::Break | Item::Image { .. } => 0,
    });
    each.sum()
}

fn asked(setup: &TabSetup, group: Option<&FieldId>, limit: usize) -> RowQuery {
    RowQuery {
        sorts: setup.sorts.clone(),
        filters: setup.filters.clone(),
        unit: setup.group_unit,
        within: Vec::new(),
        start: 0,
        limit,
        search: None,
        totals: Vec::new(),
        empty_groups: group.and_then(|group| setup.shows_empty_groups(group)),
    }
}

fn columns<'a>(plan: &'a Plan, setup: &TabSetup, group: Option<&FieldId>) -> Vec<&'a JoinedColumn> {
    let every = &plan.shown.columns;
    let column = |id: &FieldId| every.iter().find(|column| column.field.id == *id);
    let first = plan.database.title().and_then(|title| column(&title.id));
    let date = setup
        .date
        .as_ref()
        .filter(|_| setup.layout == Layout::Calendar);
    let placed = [group, setup.sub_group.as_ref(), date]
        .into_iter()
        .flatten()
        .filter_map(column);
    let chosen: Vec<_> = match (setup.layout, &setup.cards) {
        (Layout::Table, _) => every.iter().filter(|column| column.shown).collect(),
        (_, Some(cards)) => cards.iter().filter_map(column).collect(),
        (_, None) => every.iter().collect(),
    };
    let ordered: Vec<_> = match setup.layout {
        Layout::Table => chosen.into_iter().chain(placed).collect(),
        _ => first.into_iter().chain(placed).chain(chosen).collect(),
    };
    let mut known = HashSet::new();
    let ordered = ordered.into_iter();
    let ordered = ordered.filter(|column| column.field.kind != FieldKind::Button);
    ordered
        .filter(|column| known.insert(&column.field.id))
        .collect()
}

fn cell(plan: &Plan, column: &JoinedColumn, shown: &JoinedRow) -> String {
    if column.field.id == table_column() {
        let mut tables = plan.shown.tables.iter();
        let named = tables.find(|table| table.id == shown.table);
        return named.map(|table| table.name.clone()).unwrap_or_default();
    }
    let mut members = plan.members.iter();
    let member = members.find(|member| member.id == shown.table);
    let field = member.and_then(|member| {
        let native = member.native(&column.field.id)?;
        member.database.field(native).ok()
    });
    field.map_or_else(String::new, |field| {
        shown_text(field, &shown.row, &shown.hidden)
    })
}

impl<S: Store> Workspace<S> {
    pub(crate) fn reachable_items(
        &mut self,
        page: &PageId,
        by: &Permission,
        room: usize,
        left_out: &mut Vec<LeftOut>,
    ) -> Result<Vec<Item>, Error> {
        let (mut items, mut used) = (Vec::new(), 0);
        let mut lines = Vec::new();
        let mut previous = None;
        for view in self.views(page, 0, usize::MAX)? {
            if used > room {
                break;
            }
            let from = items.len();
            match view.kind {
                BlockKind::Section => {
                    if previous == Some(BlockKind::Section) {
                        items.push(Item::Break);
                    }
                    for said in self.section(page, &view.block)?.unwrap_or_default() {
                        if used > room {
                            break;
                        }
                        let runs = said.runs.into_iter().map(|run| (run.text, run.marks));
                        let line = Item::Line(Line {
                            style: said.style,
                            indent: said.indent,
                            runs: runs.collect(),
                        });
                        used += size(std::slice::from_ref(&line));
                        lines.push((items.len(), view.block.clone()));
                        items.push(line);
                    }
                }
                BlockKind::Database => {
                    items.extend(self.shown_view(page, &view, by, left_out)?);
                    used += size(&items[from..]);
                }
                _ => {
                    items.extend(self.view_items(page, &view, by.into(), left_out)?);
                    used += size(&items[from..]);
                }
            }
            previous = Some(view.kind);
        }
        self.reach_lines(page, by, &mut items, lines)?;
        Ok(items)
    }

    fn shown_view(
        &mut self,
        page: &PageId,
        view: &View,
        by: &Permission,
        left_out: &mut Vec<LeftOut>,
    ) -> Result<Vec<Item>, Error> {
        let plan = self.joined_plan(by, page, &view.id)?;
        let known = |table: &&BlockId| plan.members.iter().any(|member| member.id == **table);
        let left = || LeftOut {
            kind: BlockKind::Database,
            name: view.title.clone(),
        };
        let missing = view.tables().iter().filter(|table| !known(table));
        left_out.extend(missing.map(|_| left()));
        if plan.members.is_empty() {
            return Ok(Vec::new());
        }
        let chosen = self.remembered(&format!("tab/{}", view.id))?;
        let chosen = view
            .tabs
            .iter()
            .find(|tab| Some(tab.id.as_str()) == chosen.as_deref());
        let setup = chosen.or(view.tabs.first()).map(|tab| &tab.setup);
        let setup = setup
            .cloned()
            .unwrap_or_else(|| TabSetup::of(Layout::Table));
        let setup = tab::live(&plan.database, &setup);
        let group = match setup.layout {
            Layout::Board => tab::board_group(&plan.database, &setup),
            Layout::Table => {
                let mut fields = plan.database.fields.iter();
                fields.find(|field| Some(&field.id) == setup.group.as_ref())
            }
            Layout::Calendar => None,
        };
        let readable = |field: &&Field| {
            let (closed, all) = plan.withholding(&field.id);
            all == 0 || closed < all
        };
        let group = group.filter(readable).cloned();
        let kept = match &group {
            Some(group) => self.grouped_rows(page, view, &plan, &setup, group)?,
            None => {
                let query = database_query::usable(&plan.database, asked(&setup, None, MOST_ROWS));
                let read = self.planned_rows(&plan, page, &query)?;
                Kept {
                    rows: read.rows,
                    count: read.count,
                }
            }
        };
        if plan.leaves_out(&asked(&setup, None, 0)) {
            left_out.push(left());
        }
        let columns = columns(&plan, &setup, group.as_ref().map(|group| &group.id));
        let mut table = vec![
            columns
                .iter()
                .map(|column| column.field.name.clone())
                .collect(),
        ];
        let rows = kept.rows.iter();
        let rows = rows.map(|row| {
            columns
                .iter()
                .map(|column| cell(&plan, column, row))
                .collect()
        });
        table.extend(rows);
        let mut items = vec![Item::Table(table)];
        let more = kept.count - kept.rows.len();
        if more > 0 {
            let rows = if more == 1 { "row" } else { "rows" };
            items.push(Item::Line(Line {
                runs: vec![(format!("and {more} more {rows}"), Vec::new())],
                style: TextStyle::Paragraph,
                indent: 0,
            }));
        }
        Ok(items)
    }

    fn grouped_rows(
        &mut self,
        page: &PageId,
        view: &View,
        plan: &Arc<Plan>,
        setup: &TabSetup,
        group: &Field,
    ) -> Result<Kept, Error> {
        let mut hidden: Vec<Cell> = setup
            .hidden
            .iter()
            .filter(|known| known.field == group.id)
            .map(|known| known.value.clone())
            .collect();
        if setup.layout == Layout::Board {
            hidden.extend(setup.folded.iter().cloned());
        }
        let sub = setup.sub_group.as_ref().filter(|sub| **sub != group.id);
        let sub = sub.filter(|sub| {
            let (closed, all) = plan.withholding(sub);
            all == 0 || closed < all
        });
        let fields = std::iter::once(&group.id).chain(sub);
        let mut fields = fields.filter_map(|field| plan.database.field(field).ok());
        let repeats = fields.any(|field| field.several || field.kind == FieldKind::Link);
        let limit = if repeats { usize::MAX } else { MOST_ROWS };
        let query = asked(setup, Some(&group.id), limit);
        let (mut every, mut count) = (Vec::new(), 0);
        if let Some(sub) = sub {
            let sub = SubGrouping {
                field: sub.clone(),
                folded: Vec::new(),
                hidden,
                most: usize::MAX,
            };
            let by = &plan.from.reader;
            let read = self.joined_sub_groups(by, page, &view.id, &query, (&group.id, &sub))?;
            for lane in read.subs {
                for held in lane.cells {
                    if !sub.hidden.contains(&read.groups[held.at].value) {
                        count += held.count;
                        every.extend(held.rows);
                    }
                }
            }
        } else {
            let read = self.planned_groups(plan, page, &query, &group.id)?;
            for held in read.groups {
                if !hidden.contains(&held.value) {
                    count += held.count;
                    every.extend(held.rows);
                }
            }
        }
        if repeats {
            let mut known: HashSet<(BlockId, RowId)> = HashSet::new();
            every.retain(|row: &JoinedRow| known.insert((row.table.clone(), row.row.id.clone())));
            count = every.len();
        }
        every.truncate(MOST_ROWS);
        Ok(Kept { rows: every, count })
    }

    fn reach_lines(
        &mut self,
        page: &PageId,
        by: &Permission,
        items: &mut [Item],
        lines: Vec<(usize, BlockId)>,
    ) -> Result<(), Error> {
        let runs = items.iter().filter_map(|item| match item {
            Item::Line(line) => Some(&line.runs),
            _ => None,
        });
        let urls = runs.flatten().filter_map(|(_, marks)| link_of(marks));
        let urls: BTreeSet<String> = urls.map(str::to_owned).collect();
        let open = self.open_links(by, urls)?;
        let mut values: HashMap<(BlockId, String), Said> = HashMap::new();
        for (at, block) in lines {
            let Item::Line(line) = &mut items[at] else {
                continue;
            };
            for (text, marks) in &mut line.runs {
                if link_of(marks).is_some_and(|url| !open.contains(url)) {
                    marks.retain(|mark| !matches!(mark, TextMark::Link(_)));
                }
                let mut value = marks.iter_mut();
                let value = value.find_map(|mark| match mark {
                    TextMark::Value { formula, shown } => Some((formula, shown)),
                    _ => None,
                });
                let Some((formula, shown)) = value else {
                    continue;
                };
                let key = (block.clone(), formula.clone());
                if !values.contains_key(&key) {
                    let said = self.value_now(by, page, &block, formula)?;
                    values.insert(key.clone(), said);
                }
                match &values[&key] {
                    Said::Hidden => (*text, *marks) = (HIDDEN.to_owned(), Vec::new()),
                    Said::Now(now) => shown.clone_from(now),
                    Said::Stored => {}
                }
            }
        }
        Ok(())
    }

    fn value_now(
        &mut self,
        by: &Permission,
        page: &PageId,
        block: &BlockId,
        formula: &str,
    ) -> Result<Said, Error> {
        if self.hides_value(by, page, block, formula)? {
            return Ok(Said::Hidden);
        }
        let before = std::mem::take(&mut self.unread_source);
        let (value, _) = calculation::evaluate_uses(self, formula, Some(page));
        let unread = std::mem::replace(&mut self.unread_source, before);
        Ok(match unread {
            true => Said::Stored,
            false => Said::Now(section_value::shown(value.to_string())),
        })
    }

    fn open_links(
        &mut self,
        by: &Permission,
        urls: BTreeSet<String>,
    ) -> Result<HashSet<String>, Error> {
        let pages = urls
            .iter()
            .filter_map(|url| PageId::parse(linked_page(url)?));
        let nowhere = self.meet_row_pages(pages.collect())?;
        let mut answers: HashMap<String, bool> = HashMap::new();
        let mut open = HashSet::new();
        for url in urls {
            if !url.starts_with(OWN_LINK) {
                open.insert(url);
                continue;
            }
            let (key, scope) = if let Some(page) = linked_page(&url) {
                let page = PageId::parse(page).filter(|page| !nowhere.contains(page));
                (
                    page.as_ref().map(ToString::to_string),
                    page.map(Scope::Page),
                )
            } else if let Some(link) = source_reference(&url) {
                (
                    Some(link.source.to_string()),
                    Some(Scope::Source(link.source)),
                )
            } else {
                let code = url.strip_prefix(CODE_LINK).and_then(BlockId::parse);
                (
                    code.as_ref().map(ToString::to_string),
                    self.code_scope(code)?,
                )
            };
            let (Some(key), Some(scope)) = (key, scope) else {
                continue;
            };
            let opens = match answers.get(&key) {
                Some(opens) => *opens,
                None => self.reads_scope(by, &scope)?,
            };
            answers.insert(key, opens);
            if opens {
                open.insert(url);
            }
        }
        Ok(open)
    }

    fn code_scope(&mut self, code: Option<BlockId>) -> Result<Option<Scope>, Error> {
        let (Some(code), Some(area)) = (code, self.capabilities_area()?) else {
            return Ok(None);
        };
        let lives = self.is_capability(&CapabilityRef::Code(code))?;
        Ok(lives.then_some(Scope::Area(area)))
    }
}
