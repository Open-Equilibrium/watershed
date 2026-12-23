use std::collections::{BTreeMap, BTreeSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT, ReadDoc, Value};

use crate::app::{ENTRY, put_connections, read_connections, read_files};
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
    AppPart, Copied, Definition, Kept, Names, PagePart, Renamed, RowPart, TablePart,
};
use crate::template_brought::Brought;
use crate::workspace::Workspace;
use crate::{
    AreaId, BlockId, BlockKind, Document, Error, PageEntry, PageId, RowId, View, ViewId, patch,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Threads {
    Kept,
    LeftOut,
}

fn taken(kind: &BlockKind, threads: Threads) -> Option<&'static [&'static str]> {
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

const VIEW: &[&str] = &[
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

const ORIGIN: &str = "origin/";
const PAST_ORIGIN: &str = "origin0";

pub(crate) fn keep_origins(doc: &mut AutoCommit, renamed: &[Renamed]) -> Result<(), Error> {
    let mut kept = BTreeMap::new();
    for part in renamed.iter().filter(|part| part.origin != part.new) {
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

fn name_views(names: &mut Names, views: &[View]) -> Result<(), Error> {
    for view in views {
        if !matches!(view.kind, BlockKind::Database | BlockKind::App) {
            names.block(&view.block)?;
        }
    }
    Ok(())
}

fn name_rows(names: &mut Names, table: &BlockId, rows: &[RowShown]) -> Result<(), Error> {
    let copy = BlockId::stored(&names.of(table.as_str()));
    for shown in rows {
        let page = id_of(&copy, &shown.row);
        names.set(shown.page.as_str(), page.as_str());
        name_views(names, &shown.views)?;
    }
    Ok(())
}

pub(crate) struct Chosen {
    template: Option<PageId>,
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

    pub(crate) fn copy_of(&self, page: &PageId) -> Option<&str> {
        self.origins.get(page.as_str()).map(String::as_str)
    }
}

impl<S: Store> Workspace<S> {
    fn origins(&mut self, template: &PageId) -> Result<BTreeMap<String, String>, Error> {
        Ok(read_origins(self.page_doc(template)?))
    }

    pub(crate) fn chosen(&mut self, page: &PageId, with: &Copied) -> Result<Chosen, Error> {
        let template = self.template_of(page)?;
        let origins = match &template {
            Some(template) => self.origins(template)?,
            None => BTreeMap::new(),
        };
        let tables = self.copied_tables(with)?;
        let own: Vec<_> = tables
            .iter()
            .map(|(table, rows)| (table.clone(), if *rows { Kept::All } else { Kept::None }))
            .collect();
        let mut all = own.clone();
        for (origin, copy) in &origins {
            let (origin, copy) = (BlockId::stored(origin), BlockId::stored(copy));
            let Some((_, rows)) = tables.iter().find(|(table, _)| *table == copy) else {
                continue;
            };
            if Kept::of(&own, &origin).is_none() {
                let kept = match rows {
                    true => Kept::Rows(self.table_index(&copy)?.1.row_ids().into_iter().collect()),
                    false => Kept::None,
                };
                all.push((origin, kept));
            }
        }
        Ok(Chosen {
            template,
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
    ) -> Result<Definition, Error> {
        let area = self.area_of(root)?;
        let pages = if with.pages {
            self.branch(&area, root)?
        } else {
            vec![root.clone()]
        };
        let mut ids = vec![id];
        for _ in &pages[1..] {
            ids.push(PageId::new()?);
        }
        self.read_pages(&area, &pages, with, threads, &ids)
    }

    pub(crate) fn read_pages(
        &mut self,
        area: &AreaId,
        pages: &[PageId],
        with: &Copied,
        threads: Threads,
        ids: &[PageId],
    ) -> Result<Definition, Error> {
        let mut shown = Vec::new();
        for page in pages {
            shown.push(self.views(page, 0, usize::MAX)?);
        }
        self.read_parts(area, pages, shown, with, threads, ids)
    }

    pub(crate) fn copied_tables(&mut self, with: &Copied) -> Result<Vec<(BlockId, bool)>, Error> {
        let mut tables: Vec<(BlockId, bool)> = Vec::new();
        let mut own = |table: BlockId, rows| {
            if !tables.iter().any(|(known, _)| *known == table) {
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
        let area = self.area_of(page)?;
        let mut with = Copied::default();
        if view.kind == BlockKind::App {
            with.apps.push(crate::CopiedPart {
                part: view.block.clone(),
                rows: true,
            });
        }
        let shown = vec![vec![view]];
        self.read_parts(
            &area,
            std::slice::from_ref(page),
            shown,
            &with,
            Threads::Kept,
            &[id],
        )
    }

    pub(crate) fn read_table(
        &mut self,
        table: &BlockId,
        name: &str,
    ) -> Result<(TablePart, BTreeSet<String>), Error> {
        let mut names = Names::default();
        names.block(table)?;
        let rows = self.rows_shown(table)?;
        name_rows(&mut names, table, &rows)?;
        let threads = Threads::Kept;
        let mut part = self.table_part(table, Some(&[]), &rows, threads, &names)?;
        part.name = name.to_owned();
        part.app = None;
        Ok((part, names.outside()))
    }

    fn read_parts(
        &mut self,
        area: &AreaId,
        pages: &[PageId],
        shown: Vec<Vec<View>>,
        with: &Copied,
        threads: Threads,
        ids: &[PageId],
    ) -> Result<Definition, Error> {
        let brought = self.brought_templates(pages, with)?;
        self.read_with(area, pages, shown, &brought, threads, ids)
    }

    pub(crate) fn outside_of(
        &mut self,
        area: &AreaId,
        pages: &[PageId],
        with: &Copied,
    ) -> Result<BTreeSet<String>, Error> {
        let mut shown = Vec::new();
        for page in pages {
            shown.push(self.views(page, 0, usize::MAX)?);
        }
        let alone = Brought::nothing(with);
        let read = self.read_with(area, pages, shown, &alone, Threads::LeftOut, pages)?;
        Ok(read.outside)
    }

    fn read_with(
        &mut self,
        area: &AreaId,
        pages: &[PageId],
        mut shown: Vec<Vec<View>>,
        brought: &Brought,
        threads: Threads,
        ids: &[PageId],
    ) -> Result<Definition, Error> {
        let with = &brought.with;
        let mut names = Names::default();
        for (page, id) in pages.iter().zip(ids) {
            names.set(page.as_str(), id.as_str());
        }
        for page in &brought.pages {
            names.set(page.as_str(), PageId::new()?.as_str());
            shown.push(self.views(page, 0, usize::MAX)?);
        }
        for views in &shown {
            name_views(&mut names, views)?;
        }
        let chosen = self.chosen(&pages[0], with)?;
        brought.name(&chosen, &mut names);
        for app in &with.apps {
            names.block(&app.part)?;
        }
        for (table, _) in &chosen.tables {
            names.block(table)?;
        }
        let mut rows = Vec::new();
        for (table, kept) in &chosen.tables {
            let shown = match kept {
                true => self.rows_shown(table)?,
                false => {
                    names.without_rows(table);
                    Vec::new()
                }
            };
            name_rows(&mut names, table, &shown)?;
            rows.push(shown);
        }
        let in_rows = rows.iter().flatten().flat_map(|row| &row.views);
        let referred = shown.iter().flatten().chain(in_rows).filter_map(|view| {
            let refers = matches!(view.kind, BlockKind::Chart | BlockKind::Calculation);
            refers.then(|| view.block.as_str().to_owned())
        });
        let renamed = pages
            .iter()
            .chain(&brought.pages)
            .map(|page| page.as_str().to_owned())
            .chain(chosen.tables.iter().map(|(table, _)| table.to_string()))
            .chain(referred)
            .map(|old| {
                let first = chosen.origins.iter().find(|(_, copy)| **copy == old);
                Renamed {
                    origin: first.map_or_else(|| old.clone(), |(origin, _)| origin.clone()),
                    new: names.of(&old),
                    old,
                }
            })
            .collect();
        let mut origins = chosen.origins.clone();
        for ((table, _), rows) in chosen.tables.iter().zip(&rows) {
            let held = chosen.origins.iter();
            for (origin, _) in held.filter(|(_, copy)| *copy == table.as_str()) {
                let origin = BlockId::stored(origin);
                let page = |row: &RowShown| id_of(&origin, &row.row).to_string();
                origins.extend(rows.iter().map(|row| (page(row), row.page.to_string())));
            }
        }
        let origin_names = names.with_origins(&origins);
        let mut parts = Definition {
            area: area.clone(),
            pages: Vec::new(),
            tables: Vec::new(),
            apps: Vec::new(),
            automations: Vec::new(),
            outside: BTreeSet::new(),
            renamed,
        };
        for (at, (page, views)) in pages.iter().chain(&brought.pages).zip(shown).enumerate() {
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
            let template = at > 0 && entry.template;
            let parent = match brought.under(page) {
                _ if at == 0 => None,
                Some(under) => under.clone(),
                None if template => entry.parent.filter(|parent| *parent != pages[0]),
                None => entry.parent,
            };
            let names = match at < pages.len() {
                true => &names,
                false => &origin_names,
            };
            parts.pages.push(PagePart {
                id: PageId::stored(&names.of(page.as_str())),
                parent: parent.map(|parent| PageId::stored(&names.of(parent.as_str()))),
                title: entry.title,
                icon: entry.icon,
                template,
                doc: self.page_part(page, &views, threads, names)?,
            });
        }
        for ((table, kept), rows) in chosen.tables.iter().zip(&rows) {
            let template = self.table_template(table)?;
            let inside =
                |own: &PageId| chosen.template.as_ref() == Some(own) || pages.contains(own);
            let (with, own_names) = match template.as_ref().is_some_and(inside) {
                true => (&chosen.own, &names),
                false => (&chosen.all, &origin_names),
            };
            let with = kept.then_some(with.as_slice());
            let mut part = self.table_part(table, with, rows, threads, own_names)?;
            part.template = template
                .filter(|own| *own != pages[0] && names.knows(own.as_str()))
                .map(|own| PageId::stored(&names.of(own.as_str())));
            parts.tables.push(part);
        }
        for app in &with.apps {
            let template = self.app_template(&app.part)?;
            let names = match template.is_some() && template == chosen.template {
                true => &names,
                false => &origin_names,
            };
            parts.apps.push(self.app_part(&app.part, names)?);
        }
        for (automation, stays) in self.automations_copied(&chosen)? {
            if stays.is_none() {
                let names = match automation.template {
                    Some(_) => &names,
                    None => &origin_names,
                };
                parts.automations.push(automation.part(names)?);
            }
        }
        parts.outside = names.outside();
        parts.outside.extend(origin_names.outside());
        Ok(parts)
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

    fn page_part(
        &mut self,
        page: &PageId,
        views: &[View],
        threads: Threads,
        names: &Names,
    ) -> Result<AutoCommit, Error> {
        let mut target = root_map::document(root_map::PAGE, &self.device);
        let mut joined = Vec::new();
        for view in views {
            joined.push(self.whole_joined(page, view)?);
        }
        let source = self.page_doc(page)?;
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
            let made = ViewId::new()?;
            let sort = model::string(source, &from, SORT).unwrap_or_default();
            let fields = [(field, id.as_str()), (SORT, sort.as_str())];
            let to = model::insert(&mut target, VIEWS, made.as_str(), &fields)?;
            take(source, &from, &mut target, &to, VIEW, names)?;
            if let Some(joined) = joined {
                joined::write(&mut target, &to, None, &joined.renamed(names))?;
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
        let app = entry
            .get(crate::app::OWNING_APP)
            .filter(|app| names.knows(app))
            .map(|app| BlockId::stored(&names.of(app)));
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
            let doc = self.page_part(page, views, threads, names)?;
            let row = row.clone();
            pages.push(RowPart { row, doc });
        }
        Ok(TablePart {
            id,
            name: text(NAME),
            icon: text(model::ICON),
            app,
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
