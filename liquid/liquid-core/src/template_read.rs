use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT, ReadDoc, Value};

use crate::app::{ENTRY, put_connections, read_connections};
use crate::app_files::read_files;
use crate::database;
use crate::joined;
use crate::model::{
    self, APP, ATTACHMENT, BLOCK, BLOCKS, KIND, LANGUAGE, NAME, SIZE, SORT, STYLE, TABLE, TEXT,
    TILE, TITLE, TYPE, VIEWS,
};
use crate::root_map;
use crate::row_page::id_of;
use crate::store::Store;
use crate::template::{
    AppPart, Copied, Definition, Kept, Names, PagePart, Renamed, RowPart, Staying, TablePart,
};
use crate::template_automation::Stays;
use crate::template_brought::{Becomes, Node, Nodes, Plan};
use crate::workspace::Workspace;
use crate::{BlockId, BlockKind, Document, Error, PageEntry, PageId, RowId, View, ViewId, patch};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Threads {
    Kept,
    LeftOut,
}

fn of_brought(brought: bool, threads: Threads) -> Threads {
    match brought {
        true => Threads::LeftOut,
        false => threads,
    }
}

pub(crate) fn taken(kind: &BlockKind, threads: Threads) -> Option<&'static [&'static str]> {
    Some(match kind {
        BlockKind::Section | BlockKind::Math => &[KIND, TEXT],
        BlockKind::Code => &[KIND, TEXT, LANGUAGE],
        BlockKind::Media => &[
            KIND,
            NAME,
            TYPE,
            ATTACHMENT,
            SIZE,
            STYLE,
            crate::drawing::ELEMENTS,
        ],
        BlockKind::Whiteboard => &[KIND, STYLE, crate::drawing::ELEMENTS],
        BlockKind::Calculation => &[KIND, crate::calculation::LINES],
        BlockKind::Chart => &[KIND, crate::chart::SETUP],
        BlockKind::Conversation if threads == Threads::LeftOut => {
            &[KIND, crate::conversation::HEIGHT]
        }
        BlockKind::Conversation | BlockKind::Unknown(_) | BlockKind::Database | BlockKind::App => {
            return None;
        }
    })
}

pub(crate) const VIEW: &[&str] = &[
    TITLE,
    TILE,
    crate::tab::TABS,
    model::ROW_SORT,
    model::ROW_FILTER,
];

fn take(
    source: &AutoCommit,
    from: &ObjId,
    target: &mut AutoCommit,
    to: &ObjId,
    keys: &[&str],
    names: &Names,
) -> Result<(), Error> {
    for key in keys {
        match source.get(from, *key)? {
            Some((Value::Object(kind), child)) => {
                let made = target.put_object(to, *key, kind)?;
                patch::copy(source, &child, target, &made, names)?;
            }
            Some((Value::Scalar(scalar), _)) => {
                target.put(to, *key, patch::renamed(&scalar, names))?;
            }
            None => {}
        }
    }
    Ok(())
}

pub(crate) const ORIGIN: &str = "origin/";
const PAST_ORIGIN: &str = "origin0";

pub(crate) fn keep_origins(doc: &mut AutoCommit, renamed: &[Renamed]) -> Result<(), Error> {
    let mut kept = BTreeMap::new();
    let parts = renamed.iter().filter(|part| part.origin != part.new);
    let (now, before): (Vec<_>, Vec<_>) = parts.partition(|part| part.origin == part.old);
    for part in before.into_iter().chain(now) {
        kept.insert(part.origin.clone(), part.new.clone());
    }
    let held = read_origins(doc);
    for gone in held.keys().filter(|origin| !kept.contains_key(*origin)) {
        doc.delete(ROOT, format!("{ORIGIN}{gone}"))?;
    }
    for (origin, new) in &kept {
        if held.get(origin) != Some(new) {
            doc.put(ROOT, format!("{ORIGIN}{origin}"), new.as_str())?;
        }
    }
    Ok(())
}

fn read_origins(doc: &AutoCommit) -> BTreeMap<String, String> {
    doc.map_range(ROOT, ORIGIN.to_owned()..PAST_ORIGIN.to_owned())
        .filter_map(|item| {
            let copy = model::string(doc, &ROOT, &item.key)?;
            Some((item.key.strip_prefix(ORIGIN)?.to_owned(), copy))
        })
        .collect()
}

struct RowShown {
    row: RowId,
    page: PageId,
    views: Vec<View>,
}

fn name_views(names: &mut Names, views: &[View], stay: bool) -> Result<(), Error> {
    for view in views {
        match view.kind {
            BlockKind::Database | BlockKind::App => {}
            _ if stay => names.keep(view.block.as_str()),
            _ => names.block(&view.block)?,
        }
    }
    Ok(())
}

pub(crate) struct Chosen {
    origins: BTreeMap<String, String>,
    pub(crate) tables: Vec<(BlockId, bool)>,
    pub(crate) own: Vec<(BlockId, Kept)>,
    pub(crate) all: Vec<(BlockId, Kept)>,
}

impl Chosen {
    pub(crate) fn origins(&self) -> impl Iterator<Item = (&str, &str)> {
        let known = self.origins.iter();
        known.map(|(origin, copy)| (origin.as_str(), copy.as_str()))
    }
}

#[derive(Default)]
struct Group {
    pages: Vec<PageId>,
    shown: Vec<Vec<View>>,
    with: Copied,
    brought: HashMap<PageId, PageId>,
    far: HashSet<PageId>,
    stays: HashSet<String>,
    rows: Vec<Vec<RowShown>>,
    row_ids: Vec<Vec<RowId>>,
}

struct Named {
    group: Group,
    chosen: Chosen,
    names: Names,
    origin_names: Names,
}

#[derive(Default)]
pub(crate) struct Uses {
    pub(crate) pages: Vec<PageId>,
    pub(crate) tables: Vec<BlockId>,
    pub(crate) shares: Vec<BlockId>,
}

impl Named {
    fn new(group: Group, chosen: Chosen, names: Names, rows: &BTreeMap<String, String>) -> Self {
        let mut origins = chosen.origins.clone();
        origins.extend(rows.clone());
        Self {
            origin_names: names.with_origins(&origins),
            group,
            chosen,
            names,
        }
    }

    fn near(&self, own: Option<&PageId>) -> bool {
        own.is_some_and(|own| !self.group.far.contains(own))
    }

    fn names(&self, near: bool) -> &Names {
        match near {
            true => &self.names,
            false => &self.origin_names,
        }
    }

    fn names_on(&self, page: &PageId) -> &Names {
        self.names(!self.group.far.contains(page))
    }
}

impl Group {
    fn row_origins(&self, chosen: &Chosen) -> BTreeMap<String, String> {
        let mut origins = BTreeMap::new();
        for ((table, _), rows) in chosen.tables.iter().zip(&self.row_ids) {
            let held = chosen.origins.iter();
            for (origin, _) in held.filter(|(_, copy)| *copy == table.as_str()) {
                let origin = BlockId::stored(origin);
                let page = |table, row| id_of(table, row).to_string();
                let rows = rows.iter();
                origins.extend(rows.map(|row| (page(&origin, row), page(table, row))));
            }
        }
        origins
    }

    fn renamed(&self, chosen: &Chosen, names: &Names) -> Vec<Renamed> {
        let in_rows = self.rows.iter().flatten().flat_map(|row| &row.views);
        let referred = self.shown.iter().flatten().chain(in_rows);
        let referred =
            referred.filter(|view| matches!(view.kind, BlockKind::Chart | BlockKind::Calculation));
        let mut first = BTreeMap::new();
        for (origin, copy) in chosen.origins() {
            first.entry(copy).or_insert(origin);
        }
        let pages = self.pages.iter().map(PageId::as_str);
        let tables = chosen.tables.iter().map(|(table, _)| table.as_str());
        let apps = self.with.apps.iter().map(|app| app.part.as_str());
        pages
            .chain(tables)
            .chain(apps)
            .chain(referred.map(|view| view.block.as_str()))
            .map(|old| Renamed {
                origin: (*first.get(old).unwrap_or(&old)).to_owned(),
                new: names.of(old),
                old: old.to_owned(),
            })
            .collect()
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn origins(&mut self, template: &PageId) -> Result<BTreeMap<String, String>, Error> {
        Ok(read_origins(self.page_doc(template)?))
    }

    pub(crate) fn chosen(&mut self, page: &PageId, with: &Copied) -> Result<Chosen, Error> {
        let template = self.template_of(page)?;
        let origins = match &template {
            Some(template) => self.origins(template)?,
            None => BTreeMap::new(),
        };
        let tables = self.copied_tables(with)?;
        let known: HashMap<BlockId, bool> = tables.iter().cloned().collect();
        let own: Vec<_> = tables
            .iter()
            .map(|(table, rows)| (table.clone(), if *rows { Kept::All } else { Kept::None }))
            .collect();
        let mut all = own.clone();
        for (origin, copy) in &origins {
            let (origin, copy) = (BlockId::stored(origin), BlockId::stored(copy));
            let Some(rows) = known.get(&copy) else {
                continue;
            };
            if !known.contains_key(&origin) {
                let kept = match rows {
                    true => Kept::Rows(self.table_index(&copy)?.1.row_ids().into_iter().collect()),
                    false => Kept::None,
                };
                all.push((origin, kept));
            }
        }
        Ok(Chosen {
            origins,
            tables,
            own,
            all,
        })
    }

    pub(crate) fn read_definition(
        &mut self,
        root: &PageId,
        with: &Copied,
        threads: Threads,
        id: PageId,
        becomes: &Becomes,
    ) -> Result<Definition, Error> {
        let (plan, shown) = self.planned(root, with, becomes)?;
        let mut ids = vec![id];
        for page in &plan.pages[1..] {
            ids.push(match becomes {
                Becomes::Same(_) => page.clone(),
                _ => PageId::new()?,
            });
        }
        self.read_plan(&plan, shown, threads, &ids)
    }

    pub(crate) fn outside(
        &mut self,
        pages: &[PageId],
        with: &Copied,
        threads: Threads,
    ) -> Result<BTreeSet<String>, Error> {
        let plan = Plan::alone(pages.to_vec(), with.clone());
        let mut shown = Vec::new();
        let mut ids = Vec::new();
        for page in pages {
            shown.push(self.views(page, 0, usize::MAX)?);
            ids.push(PageId::new()?);
        }
        Ok(self.read_plan(&plan, shown, threads, &ids)?.outside)
    }

    fn planned(
        &mut self,
        root: &PageId,
        with: &Copied,
        becomes: &Becomes,
    ) -> Result<(Plan, Vec<Vec<View>>), Error> {
        let plan = self.plan(root, with, becomes, &mut Nodes::default())?;
        let mut shown = Vec::new();
        for page in &plan.pages {
            shown.push(self.views(page, 0, usize::MAX)?);
        }
        Ok((plan, shown))
    }

    pub(crate) fn copied_tables(&mut self, with: &Copied) -> Result<Vec<(BlockId, bool)>, Error> {
        let mut tables: Vec<(BlockId, bool)> = Vec::new();
        let mut seen = HashSet::new();
        let mut own = |table: BlockId, rows| {
            if seen.insert(table.clone()) {
                tables.push((table, rows));
            }
        };
        for app in &with.apps {
            for (table, _) in self.owned_tables(&app.part)? {
                own(table, app.rows);
            }
        }
        for table in &with.tables {
            own(table.part.clone(), table.rows);
        }
        Ok(tables)
    }

    pub(crate) fn read_view(
        &mut self,
        page: &PageId,
        view: View,
        id: PageId,
    ) -> Result<Definition, Error> {
        let mut with = Copied::default();
        if view.kind == BlockKind::App {
            with.apps.push(crate::CopiedPart {
                part: view.block.clone(),
                rows: true,
            });
        }
        let plan = Plan::alone(vec![page.clone()], with);
        self.read_plan(&plan, vec![vec![view]], Threads::Kept, &[id])
    }

    pub(crate) fn read_page(&mut self, page: &PageId, id: &PageId) -> Result<Definition, Error> {
        let shown = vec![self.views(page, 0, usize::MAX)?];
        let plan = Plan::alone(vec![page.clone()], Copied::default());
        self.read_plan(&plan, shown, Threads::Kept, std::slice::from_ref(id))
    }

    pub(crate) fn read_table(
        &mut self,
        table: &BlockId,
        name: &str,
    ) -> Result<(TablePart, BTreeSet<String>), Error> {
        let mut names = Names::default();
        names.block(table)?;
        let rows = self.rows_shown(table)?;
        self.name_rows(&mut names, table, &rows)?;
        let threads = Threads::Kept;
        let mut part = self.table_part(table, Some(&[]), &rows, threads, &names)?;
        part.name = name.to_owned();
        Ok((part, names.outside()))
    }

    fn read_plan(
        &mut self,
        plan: &Plan,
        shown: Vec<Vec<View>>,
        threads: Threads,
        ids: &[PageId],
    ) -> Result<Definition, Error> {
        let (main, again) = self.named(plan, shown, ids)?;
        let mut parts = Definition {
            renamed: main.group.renamed(&main.chosen, &main.names),
            ..Definition::default()
        };
        let old = |renamed: &[Renamed]| -> Vec<String> {
            renamed.iter().map(|part| part.old.clone()).collect()
        };
        parts.sources.extend(old(&parts.renamed));
        self.read_group(&mut parts, plan, main, threads)?;
        if let Some(again) = again {
            let renamed = again.group.renamed(&again.chosen, &again.names);
            parts.sources.extend(old(&renamed));
            self.read_group(&mut parts, plan, again, Threads::LeftOut)?;
        }
        Ok(parts)
    }

    fn named(
        &mut self,
        plan: &Plan,
        shown: Vec<Vec<View>>,
        ids: &[PageId],
    ) -> Result<(Named, Option<Named>), Error> {
        let root = &plan.pages[0];
        let mut main = Group {
            pages: plan.pages.clone(),
            shown,
            with: plan.all(),
            ..Group::default()
        };
        let mut names = Names::default();
        for (page, id) in plan.pages.iter().zip(ids) {
            names.set(page.as_str(), id.as_str());
        }
        for node in &plan.brought {
            if !node.near {
                main.far.extend(node.pages.iter().cloned());
            }
            self.bring(&mut main, node, &mut names)?;
        }
        if let Some(stays) = &plan.stays {
            let own = self.copied_tables(stays)?.into_iter();
            let own = own.map(|(table, _)| table.to_string());
            main.stays.extend(own);
            let apps = stays.apps.iter().map(|app| app.part.to_string());
            main.stays.extend(apps);
            main.stays.extend(plan.pages.iter().map(PageId::to_string));
            main.stays.iter().for_each(|part| names.keep(part));
        }
        let chosen = self.chosen(root, &main.with)?;
        self.name(&mut main, &chosen, &mut names)?;
        let own = self.template_of(root)?;
        for (table, _) in &chosen.tables {
            let template = self.table_template(table)?;
            if !self.near(own.as_ref(), template.as_ref())? {
                main.far.extend(template);
            }
        }
        if !plan.moves_root {
            names.set_template(root, root);
        }
        let mut rows = main.row_origins(&chosen);
        let mut again = None;
        if let Some(node) = &plan.again {
            let mut group = Group {
                with: node.parts.clone(),
                ..Group::default()
            };
            let mut own = Names::default();
            self.bring(&mut group, node, &mut own)?;
            let chosen = self.chosen(&node.root, &node.parts)?;
            self.name(&mut group, &chosen, &mut own)?;
            let alone = names.clone();
            names.set_template(root, &own.template(root));
            names.or(&own, &self.kept_inside(&chosen, &group.with)?);
            own.or(&alone, &HashSet::new());
            rows.extend(group.row_origins(&chosen));
            again = Some((group, chosen, own));
        }
        let again = again.map(|(group, chosen, own)| Named::new(group, chosen, own, &rows));
        Ok((Named::new(main, chosen, names, &rows), again))
    }

    fn kept_inside(&mut self, chosen: &Chosen, with: &Copied) -> Result<HashSet<BlockId>, Error> {
        let tables = chosen.tables.iter().map(|(table, _)| table.clone());
        let mut kept: HashSet<BlockId> = tables.collect();
        for app in &with.apps {
            for table in self.app_uses(&app.part)? {
                if self.table_template(&table)?.is_some() {
                    kept.insert(app.part.clone());
                }
            }
        }
        Ok(kept)
    }

    pub(crate) fn uses(
        &mut self,
        root: &PageId,
        with: &Copied,
        becomes: &Becomes,
    ) -> Result<Uses, Error> {
        let (plan, shown) = self.planned(root, with, becomes)?;
        let mut ids = Vec::new();
        for _ in &plan.pages {
            ids.push(PageId::new()?);
        }
        let (main, again) = self.named(&plan, shown, &ids)?;
        let mut uses = Uses::default();
        for named in std::iter::once(main).chain(again) {
            let group = &named.group;
            let mut shows = |names: &Names, views: &[View]| {
                let shown = views.iter().flat_map(View::tables);
                let shares = shown.filter(|table| !names.knows(table.as_str()));
                uses.shares.extend(shares.cloned());
            };
            for (page, views) in group.pages.iter().zip(&group.shown) {
                shows(named.names_on(page), views);
            }
            for ((table, _), rows) in named.chosen.tables.iter().zip(&group.rows) {
                let template = self.table_template(table)?;
                let names = named.names(named.near(template.as_ref()));
                rows.iter().for_each(|row| shows(names, &row.views));
                uses.tables.push(table.clone());
            }
            uses.pages.extend(named.group.pages);
        }
        Ok(uses)
    }

    fn bring(&mut self, group: &mut Group, node: &Node, names: &mut Names) -> Result<(), Error> {
        for page in &node.pages {
            names.set(page.as_str(), PageId::new()?.as_str());
            group.shown.push(self.views(page, 0, usize::MAX)?);
            group.pages.push(page.clone());
            group.brought.insert(page.clone(), node.root.clone());
        }
        Ok(())
    }

    fn name(&mut self, group: &mut Group, chosen: &Chosen, names: &mut Names) -> Result<(), Error> {
        for (page, views) in group.pages.iter().zip(&group.shown) {
            name_views(names, views, group.stays.contains(page.as_str()))?;
        }
        for app in &group.with.apps {
            names.block(&app.part)?;
        }
        for (table, _) in &chosen.tables {
            names.block(table)?;
        }
        for (table, kept) in &chosen.tables {
            let mut shown = Vec::new();
            let mut ids = Vec::new();
            if *kept {
                shown = self.rows_shown(table)?;
                ids = self.name_rows(names, table, &shown)?;
            } else {
                names.without_rows(table);
            }
            group.rows.push(shown);
            group.row_ids.push(ids);
        }
        Ok(())
    }

    fn name_rows(
        &mut self,
        names: &mut Names,
        table: &BlockId,
        shown: &[RowShown],
    ) -> Result<Vec<RowId>, Error> {
        let copy = BlockId::stored(&names.of(table.as_str()));
        let rows = self.table_index(table)?.1.row_ids();
        for row in &rows {
            names.set(id_of(table, row).as_str(), id_of(&copy, row).as_str());
        }
        for shown in shown {
            name_views(names, &shown.views, copy == *table)?;
        }
        Ok(rows)
    }

    fn read_group(
        &mut self,
        parts: &mut Definition,
        plan: &Plan,
        named: Named,
        threads: Threads,
    ) -> Result<(), Error> {
        let (group, chosen) = (&named.group, &named.chosen);
        let root = &group.pages[0];
        let stays = |part: &str| group.stays.contains(part);
        let mut staying = Staying::default();
        for (page, views) in group.pages.iter().zip(&group.shown) {
            if stays(page.as_str()) {
                staying.pages.push(page.clone());
                continue;
            }
            let entry = match self.row_page_title(page)? {
                Some(title) => PageEntry {
                    id: page.clone(),
                    parent: None,
                    title,
                    icon: String::new(),
                    template: false,
                    protected: false,
                },
                None => {
                    let area = self.area_of(page)?;
                    let doc = self.doc(&Document::Area(area))?;
                    model::page(doc, page.as_str()).ok_or(Error::NotFound)?
                }
            };
            let with = group.brought.get(page);
            let top = page == root || with == Some(page);
            let brought = with.is_some();
            let parent = entry.parent.filter(|_| !top);
            let names = named.names_on(page);
            parts.pages.push(PagePart {
                id: PageId::stored(&names.of(page.as_str())),
                parent: parent.map(|parent| PageId::stored(&names.of(parent.as_str()))),
                title: entry.title,
                icon: entry.icon,
                template: entry.template && (brought || page != root),
                doc: self.page_part(page, views, of_brought(brought, threads), names, false)?,
            });
        }
        let pages: HashSet<&PageId> = group.pages.iter().collect();
        for ((table, kept), rows) in chosen.tables.iter().zip(&group.rows) {
            let template = self.table_template(table)?;
            let near = named.near(template.as_ref());
            let top = |page: &PageId| group.brought.get(page);
            let within = template.as_ref().and_then(top);
            let mut shows = None;
            if let Some(page) = self.table_shows(table)? {
                let beside = within.is_some() && within == top(&page);
                let copy = named.names.template(&plan.meant(&page, near || beside));
                shows = Some(copy).filter(|copy| *copy != page);
            }
            if stays(table.as_str()) {
                staying
                    .shows
                    .extend(shows.map(|copy| (table.clone(), copy)));
                staying.tables.push(table.clone());
                staying
                    .pages
                    .extend(rows.iter().map(|row| row.page.clone()));
                continue;
            }
            let names = named.names(near);
            let with = match near {
                true => &chosen.own,
                false => &chosen.all,
            };
            let with = kept.then_some(with.as_slice());
            let brought = template
                .as_ref()
                .is_some_and(|own| group.brought.contains_key(own));
            let threads = of_brought(brought, threads);
            let mut part = self.table_part(table, with, rows, threads, names)?;
            if let Some(copy) = shows {
                crate::page_template::set(&mut part.doc, &part.id, &copy)?;
            }
            let workspace = self.doc(&Document::Workspace)?;
            let entry = model::entry(workspace, model::TABLES, table.as_str());
            let app = entry.as_ref().and_then(|e| e.get(crate::app::OWNING_APP));
            let along = |app: &&str| {
                group
                    .with
                    .apps
                    .iter()
                    .any(|with| with.part.as_str() == *app)
            };
            part.app = app.filter(along).map(|app| BlockId::stored(&names.of(app)));
            let moved = |own: &PageId| brought || own != root && pages.contains(own);
            part.template = template
                .filter(moved)
                .map(|own| PageId::stored(&names.of(own.as_str())));
            parts.tables.push(part);
        }
        for app in &group.with.apps {
            if stays(app.part.as_str()) {
                staying.apps.push(app.part.clone());
                continue;
            }
            let near = named.near(self.app_template(&app.part)?.as_ref());
            let names = named.names(near);
            parts.apps.push(self.app_part(&app.part, names)?);
        }
        for (automation, left) in self.automations_copied(chosen)? {
            let own = automation.template.as_ref();
            let own = own.is_some_and(|own| stays(own.as_str()));
            if let Some(left) = left {
                if own && matches!(left, Stays::RowsStay(_)) {
                    staying.automations.push((automation.id, None));
                }
                continue;
            }
            let near = named.near(automation.template.as_ref());
            let names = named.names(near);
            let top = |page: &PageId| group.brought.get(page);
            let within = automation.template.as_ref().and_then(top);
            let mut made = HashMap::new();
            for (asked, page) in self.page_templates(&automation.setup)? {
                let beside = within.is_some() && within == top(&page);
                let copy = named.names.template(&plan.meant(&page, near || beside));
                if copy != page {
                    made.insert(asked, copy);
                }
            }
            let area = self.area_of(automation.template.as_ref().unwrap_or(root))?;
            if own {
                parts.outside.extend(names.outside());
                let kept = self.without_left_rows(automation.setup.clone(), names)?;
                let setup = kept.clone().renamed(names, &made)?;
                let setup = setup.beside_parents(&kept, &area);
                let named = names.outside();
                if setup != automation.setup {
                    parts.outside.extend(named);
                    staying.automations.push((automation.id, Some(setup)));
                }
                continue;
            }
            parts.automations.push(automation.part(area, names, &made)?);
        }
        parts.outside.extend(named.names.outside());
        parts.outside.extend(named.origin_names.outside());
        if !staying.pages.is_empty() {
            staying.names = named.names;
            parts.stays = staying;
        }
        Ok(())
    }

    fn rows_shown(&mut self, table: &BlockId) -> Result<Vec<RowShown>, Error> {
        let rows: Vec<RowId> = self.table_index(table)?.1.written_rows().cloned().collect();
        let mut shown = Vec::new();
        for row in rows {
            let page = self.row_page(table, &row)?;
            let views = self.views(&page, 0, usize::MAX)?;
            shown.push(RowShown { row, page, views });
        }
        Ok(shown)
    }

    pub(crate) fn page_part(
        &mut self,
        page: &PageId,
        views: &[View],
        threads: Threads,
        names: &Names,
        fixed: bool,
    ) -> Result<AutoCommit, Error> {
        let mut target = root_map::document(root_map::PAGE, &self.device);
        let mut joined = Vec::new();
        for view in views {
            joined.push(self.whole_joined(page, view)?);
        }
        let source = self.page_doc(page)?;
        let mut last = None;
        for (view, joined) in views.iter().zip(joined) {
            let id = names.of(view.block.as_str());
            let field = match view.kind {
                BlockKind::Database => TABLE,
                BlockKind::App => APP,
                _ => {
                    if model::live(&target, BLOCKS, &id).is_none() {
                        let from = model::live(source, BLOCKS, view.block.as_str())
                            .ok_or(Error::NotFound)?;
                        let to = model::insert(&mut target, BLOCKS, &id, &[])?;
                        match taken(&view.kind, threads) {
                            Some(keys) => take(source, &from, &mut target, &to, keys, names)?,
                            None => patch::copy(source, &from, &mut target, &to, names)?,
                        }
                        match view.kind {
                            BlockKind::Conversation => {
                                crate::conversation::begin(&mut target, &to)?;
                            }
                            BlockKind::Media => {
                                crate::drawing::begin(&mut target, &to)?;
                            }
                            _ => {}
                        }
                    }
                    BLOCK
                }
            };
            let from = model::live(source, VIEWS, view.id.as_str()).ok_or(Error::NotFound)?;
            let made = match fixed {
                true => ViewId::stored(&names.of(view.id.as_str())),
                false => ViewId::new()?,
            };
            let sort = match model::string(source, &from, SORT).filter(|_| fixed) {
                Some(sort) => sort,
                None => crate::sort_key::between(last.as_deref(), None)?,
            };
            let fields = [(field, id.as_str()), (SORT, sort.as_str())];
            let to = model::insert(&mut target, VIEWS, made.as_str(), &fields)?;
            last = Some(sort);
            take(source, &from, &mut target, &to, VIEW, names)?;
            if let Some(joined) = joined {
                joined::write(&mut target, &to, None, &joined.of_shown().renamed(names)?)?;
            }
        }
        Ok(target)
    }

    fn table_part(
        &mut self,
        table: &BlockId,
        rows_with: Option<&[(BlockId, Kept)]>,
        rows: &[RowShown],
        threads: Threads,
        names: &Names,
    ) -> Result<TablePart, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        let entry =
            model::entry(workspace, model::TABLES, table.as_str()).ok_or(Error::NotFound)?;
        let text = |key| entry.get(key).unwrap_or_default().to_owned();
        let id = BlockId::stored(&names.of(table.as_str()));
        let mut doc = root_map::document(root_map::TABLE, &self.device);
        database::copy(
            self.table_doc(table)?,
            table,
            &mut doc,
            &id,
            rows_with,
            names,
        )?;
        let mut pages = Vec::new();
        for RowShown { row, page, views } in rows {
            let doc = self.page_part(page, views, threads, names, false)?;
            let row = row.clone();
            pages.push(RowPart { row, doc });
        }
        Ok(TablePart {
            id,
            name: text(NAME),
            icon: text(model::ICON),
            app: None,
            template: None,
            doc,
            pages,
        })
    }

    fn app_part(&mut self, app: &BlockId, names: &Names) -> Result<AppPart, Error> {
        let source = self.app_doc(app)?;
        let entry = model::string(source, &ROOT, ENTRY).unwrap_or_default();
        let files = read_files(source, &ROOT)?;
        let connections = read_connections(source, &ROOT)
            .into_iter()
            .map(|(alias, table)| (alias, BlockId::stored(&names.of(table.as_str()))))
            .collect();
        let mut doc = self.new_app_document(&entry, &files)?;
        put_connections(&mut doc, &ROOT, &connections)?;
        Ok(AppPart {
            id: BlockId::stored(&names.of(app.as_str())),
            doc,
        })
    }
}
