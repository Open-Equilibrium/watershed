use automerge::AutoCommit;

use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    BlockId, Changed, ChartSource, Document, Error, Field, FieldKind, PageId, SourceId, Used,
    calculation, chart,
};

pub(crate) enum Connection {
    Source {
        source: SourceId,
        page: PageId,
        block: BlockId,
    },
    Readers {
        reader: Used,
        formulas: Vec<String>,
    },
}

pub(crate) fn of_block(doc: &AutoCommit, page: &PageId, block: &BlockId) -> Vec<Connection> {
    let mut found = Vec::new();
    if let Some(ChartSource::Source(source)) =
        chart::stored(doc, block).and_then(|setup| setup.source)
    {
        found.push(Connection::Source {
            source,
            page: page.clone(),
            block: block.clone(),
        });
    }
    let formulas = calculation::formulas(doc, block);
    if !formulas.is_empty() {
        found.push(Connection::Readers {
            reader: Used::Block(page.clone(), block.clone()),
            formulas,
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
    if formulas.is_empty() {
        return Vec::new();
    }
    vec![Connection::Readers {
        reader: Used::Table(table.clone()),
        formulas,
    }]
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
            } => {
                if let Ok(area) = workspace.use_source(&source, &page, &block, on) {
                    touched.push(Document::Area(area.clone()));
                    changed.push(Changed::Pages(area));
                }
            }
            Connection::Readers { reader, formulas } => {
                touched.extend(chart::readers(workspace, &reader, &formulas, on)?);
            }
        }
    }
    Ok((touched, changed))
}
