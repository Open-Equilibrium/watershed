use std::collections::HashSet;

use automerge::legacy::OpType;
use automerge::{AutoCommit, Patch, Prop};

use crate::chart::READERS;
use crate::model::{self, BLOCKS, PAGE, VIEWS};
use crate::order::Order;
use crate::section::VALUE_MARK;
use crate::source::USED;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    BlockId, BlockKind, Changed, ChartSource, Document, Error, Field, FieldKind, PageId, SourceId,
    Used, ViewId, calculation, chart, patch,
};

#[derive(PartialEq, Eq, Hash)]
pub(crate) enum Connection {
    Source {
        source: SourceId,
        page: PageId,
        block: BlockId,
    },
    Reader {
        reader: Used,
        page: PageId,
        chart: BlockId,
    },
    View {
        holder: Document,
        page: PageId,
        view: ViewId,
    },
}

pub(crate) fn is_link(document: &Document, path: &[&str], key: &str) -> bool {
    match document {
        Document::Source(_) => path.is_empty() && key.starts_with(USED),
        Document::App(_) | Document::Table(_) => path.first().is_some_and(|top| *top == VIEWS),
        Document::Page(_) => {
            let beside = path.is_empty() || path.len() == 2 && path[0] == BLOCKS;
            beside && key.starts_with(READERS)
        }
        Document::Workspace | Document::Area(_) | Document::Code(_) | Document::Comments(_) => {
            false
        }
    }
}

pub(crate) fn is_linking(document: &Document, patch: &Patch) -> bool {
    let path = patch.path.iter().map(|(_, step)| match step {
        Prop::Map(key) => key.as_str(),
        Prop::Seq(_) => "",
    });
    let path: Vec<&str> = path.collect();
    patch::key(patch).is_some_and(|key| is_link(document, &path, key))
}

pub(crate) fn connects(document: &Document, path: &[String], operation: &OpType) -> bool {
    match operation {
        OpType::MarkBegin(mark) => matches!(document, Document::Page(_)) && mark.name == VALUE_MARK,
        OpType::MarkEnd(_) => matches!(document, Document::Page(_)),
        _ => {
            let keys: Vec<&str> = path.iter().map(String::as_str).collect();
            keys.split_last().is_some_and(|(key, within)| {
                is_link(document, within, key)
                    || matches!(document, Document::Table(_)) && patch::is_mark_key(key)
            })
        }
    }
}

fn readers(reader: &Used, formulas: &[String]) -> Vec<Connection> {
    formulas
        .iter()
        .flat_map(|formula| chart::chart_references(formula))
        .map(|(page, chart)| Connection::Reader {
            reader: reader.clone(),
            page,
            chart,
        })
        .collect()
}

pub(crate) fn of_block(doc: &AutoCommit, page: &PageId, block: &BlockId) -> Vec<Connection> {
    let reader = Used::Block(page.clone(), block.clone());
    let mut found = readers(&reader, &calculation::formulas(doc, block));
    if let Some(ChartSource::Source(source)) =
        chart::stored(doc, block).and_then(|setup| setup.source)
    {
        found.push(Connection::Source {
            source,
            page: page.clone(),
            block: block.clone(),
        });
    }
    found
}

pub(crate) fn of_page(doc: &AutoCommit, page: &PageId) -> Vec<Connection> {
    let mut found = Vec::new();
    for view in Order::read(doc).window(0, usize::MAX) {
        let holder = match view.kind {
            BlockKind::Database => Document::Table(view.block),
            BlockKind::App => Document::App(view.block),
            _ => {
                found.extend(of_block(doc, page, &view.block));
                continue;
            }
        };
        found.push(Connection::View {
            holder,
            page: page.clone(),
            view: view.id,
        });
    }
    found
}

pub(crate) fn of_table(table: &BlockId, fields: &[Field]) -> Vec<Connection> {
    let formulas: Vec<String> = fields
        .iter()
        .filter(|field| field.kind == FieldKind::Formula)
        .map(|field| field.formula.clone())
        .collect();
    readers(&Used::Table(table.clone()), &formulas)
}

pub(crate) fn read_otherwise(now: &[Connection], before: &[Connection]) -> Vec<Changed> {
    let [now, before]: [HashSet<&Connection>; 2] =
        [now, before].map(|known| known.iter().collect());
    let turned = now.symmetric_difference(&before);
    turned
        .filter_map(|known| match known {
            Connection::Reader { page, chart, .. } => {
                Some(Changed::Block(page.clone(), chart.clone()))
            }
            _ => None,
        })
        .collect()
}

pub(crate) fn connect<S: Store>(
    workspace: &mut Workspace<S>,
    connections: Vec<Connection>,
) -> Result<(Vec<Document>, Vec<Changed>), Error> {
    link(workspace, connections, true)
}

pub(crate) fn disconnect<S: Store>(
    workspace: &mut Workspace<S>,
    connections: Vec<Connection>,
) -> Result<(Vec<Document>, Vec<Changed>), Error> {
    link(workspace, connections, false)
}

fn link_view<S: Store>(
    workspace: &mut Workspace<S>,
    holder: &Document,
    page: &PageId,
    view: &ViewId,
    on: bool,
) -> Result<bool, Error> {
    let doc = match workspace.doc(holder) {
        Ok(doc) => doc,
        Err(Error::NotFound) => return Ok(false),
        Err(error) => return Err(error),
    };
    let views = model::top(doc, VIEWS)?;
    let live = model::live_in(doc, &views, view.as_str());
    match (on, live, model::child(doc, &views, view.as_str())) {
        (false, Some(entry), _) => model::mark_deleted(doc, &entry)?,
        (true, None, Some(entry)) => model::revive(doc, &entry)?,
        (true, None, None) => {
            let fields = [(PAGE, page.as_str())];
            model::insert_in(doc, &views, view.as_str(), &fields)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn link<S: Store>(
    workspace: &mut Workspace<S>,
    connections: Vec<Connection>,
    on: bool,
) -> Result<(Vec<Document>, Vec<Changed>), Error> {
    let mut touched = Vec::new();
    let mut changed = Vec::new();
    for connection in connections {
        match connection {
            Connection::Source {
                source,
                page,
                block,
            } => match workspace.use_source(&source, &page, &block, on) {
                Ok(written) => {
                    touched.extend(written.touched);
                    changed.extend(written.changed);
                }
                Err(Error::NotFound) => {}
                Err(error) => return Err(error),
            },
            Connection::Reader {
                reader,
                page,
                chart,
            } => {
                if chart::link_reader(workspace, &reader, &page, &chart, on)? == Some(true) {
                    touched.push(Document::Page(page.clone()));
                    changed.push(Changed::Block(page, chart));
                }
            }
            Connection::View { holder, page, view } => {
                if link_view(workspace, &holder, &page, &view, on)? {
                    changed.push(match &holder {
                        Document::App(app) => Changed::App(app.clone()),
                        Document::Table(table) => Changed::Table(table.clone()),
                        _ => continue,
                    });
                    touched.push(holder);
                }
            }
        }
    }
    Ok((touched, changed))
}
