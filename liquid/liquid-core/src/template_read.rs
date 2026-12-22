use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT, ReadDoc, Value};

use crate::app::{ENTRY, put_connections, read_connections, read_files};
use crate::database::{self, Rows};
use crate::model::{
    self, APP, ATTACHMENT, BLOCK, BLOCKS, KIND, LANGUAGE, NAME, SIZE, SORT, STYLE, TABLE, TEXT,
    TILE, TITLE, TYPE, VIEWS,
};
use crate::store::Store;
use crate::template::{AppPart, Copied, Definition, Names, PagePart, TablePart};
use crate::workspace::Workspace;
use crate::{AreaId, BlockId, BlockKind, Document, Error, PageId, View, ViewId, patch};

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

impl<S: Store> Workspace<S> {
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

    pub(crate) fn read_table(&mut self, table: &BlockId, name: &str) -> Result<TablePart, Error> {
        let mut names = Names::default();
        names.block(table)?;
        let mut part = self.table_part(table, true, &[], &names)?;
        part.name = name.to_owned();
        part.app = None;
        Ok(part)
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
        let mut names = Names::default();
        for (page, id) in pages.iter().zip(ids) {
            names.set(page.as_str(), id.as_str());
        }
        for view in shown.iter().flatten() {
            if !matches!(view.kind, BlockKind::Database | BlockKind::App) {
                names.block(&view.block)?;
            }
        }
        let tables = self.copied_tables(with)?;
        for app in &with.apps {
            names.block(&app.part)?;
        }
        for (table, _) in &tables {
            names.block(table)?;
        }
        let mut parts = Definition {
            area: area.clone(),
            pages: Vec::new(),
            tables: Vec::new(),
            apps: Vec::new(),
            automations: Vec::new(),
            outside: Default::default(),
        };
        let entries = model::pages(self.doc(&Document::Area(area.clone()))?);
        for (page, views) in pages.iter().zip(shown) {
            let entry = entries
                .iter()
                .find(|entry| entry.id == *page)
                .ok_or(Error::NotFound)?;
            let parent = entry.parent.as_ref().filter(|_| *page != pages[0]);
            parts.pages.push(PagePart {
                id: PageId::stored(&names.of(page.as_str())),
                parent: parent.map(|parent| PageId::stored(&names.of(parent.as_str()))),
                title: entry.title.clone(),
                icon: entry.icon.clone(),
                doc: self.page_part(page, &views, threads, &names)?,
            });
        }
        let without: Vec<BlockId> = tables
            .iter()
            .filter(|(_, rows)| !rows)
            .map(|(table, _)| table.clone())
            .collect();
        for (table, rows) in &tables {
            let part = self.table_part(table, *rows, &without, &names)?;
            parts.tables.push(part);
        }
        for app in &with.apps {
            parts.apps.push(self.app_part(&app.part, &names)?);
        }
        parts.automations = self.automation_parts(&tables, &names)?;
        parts.outside = names.outside();
        Ok(parts)
    }

    fn page_part(
        &mut self,
        page: &PageId,
        views: &[View],
        threads: Threads,
        names: &Names,
    ) -> Result<AutoCommit, Error> {
        let mut target = model::document(&self.device);
        model::create_maps(&mut target, &[BLOCKS, VIEWS])?;
        let source = self.page_doc(page)?;
        for view in views {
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
                        if view.kind == BlockKind::Conversation {
                            crate::conversation::keep_seen(&mut target, &to)?;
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
        }
        Ok(target)
    }

    fn table_part(
        &mut self,
        table: &BlockId,
        rows: bool,
        without: &[BlockId],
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
        let mut doc = model::document(&self.device);
        model::create_maps(&mut doc, &[BLOCKS, VIEWS])?;
        let kept = if rows {
            Rows::Without(without)
        } else {
            Rows::None
        };
        database::copy(self.table_doc(table)?, table, &mut doc, &id, kept, names)?;
        Ok(TablePart {
            id,
            name: text(NAME),
            icon: text(model::ICON),
            app,
            doc,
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
