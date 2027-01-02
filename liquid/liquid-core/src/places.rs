use automerge::{ChangeHash, ROOT};

use crate::agent::scope_of;
use crate::app::read_connections;
use crate::revision::{Part, holds};
use crate::revision_undo::reverted_by;
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    ActionId, AreaId, BlockId, Changed, Document, Error, Mutation, Operation, PageId, RowId,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevisedPlace {
    pub at: Changed,
    pub area: Option<AreaId>,
    pub row: Option<RowId>,
    pub pages: Vec<PageId>,
}

impl<S: Store> Workspace<S> {
    pub fn revised_places(&mut self, revert: &ActionId) -> Result<Vec<RevisedPlace>, Error> {
        let mut actions = self.actions(std::slice::from_ref(revert))?;
        while let Some((_, reverted)) = actions.first().and_then(reverted_by) {
            let reverted = reverted.to_vec();
            actions = self.actions(&reverted)?;
        }
        let named = actions.iter().filter_map(|action| match &action.operation {
            Operation::Mutation(mutation) => match scope_of(mutation)? {
                Scope::Page(page) => Some(Document::Page(page)),
                Scope::Table(table) => Some(Document::Table(table)),
                _ => None,
            },
            _ => None,
        });
        let written = actions.iter().flat_map(|action| &action.changes);
        let written = written.map(|(document, _)| document.clone());
        let mut documents: Vec<Document> = Vec::new();
        for document in named.chain(written) {
            if !documents.contains(&document) {
                documents.push(document);
            }
        }
        let mut places = Vec::new();
        for document in documents {
            let changes = actions.iter().flat_map(|action| &action.changes);
            let changes = changes.filter(|(kept, _)| *kept == document);
            let hashes: Vec<ChangeHash> = changes.map(|(_, hash)| *hash).collect();
            places.extend(self.place_in(&document, &hashes).ok().flatten());
        }
        if places.is_empty()
            && actions.iter().any(|action| {
                matches!(
                    action.operation,
                    Operation::Mutation(
                        Mutation::SetAutomationOn { .. }
                            | Mutation::SetAutomation { .. }
                            | Mutation::SetAutomationRole { .. }
                            | Mutation::RemoveAutomation { .. }
                            | Mutation::CreateAutomation { .. }
                    )
                )
            })
        {
            places.push(RevisedPlace {
                at: Changed::Automations,
                area: None,
                row: None,
                pages: Vec::new(),
            });
        }
        Ok(places)
    }

    fn place_in(
        &mut self,
        document: &Document,
        hashes: &[ChangeHash],
    ) -> Result<Option<RevisedPlace>, Error> {
        let part = match hashes {
            [] => None,
            _ => self.part_of(document, hashes)?,
        };
        Ok(match document {
            Document::Page(page) | Document::Comments(page) => {
                Some(self.place_on(page, part.as_ref())?)
            }
            Document::Table(table) => self.place_of_table(table, part)?,
            Document::App(app) => Some(RevisedPlace {
                at: Changed::App(app.clone()),
                area: None,
                row: None,
                pages: self.pages_with(app)?,
            }),
            _ => None,
        })
    }

    fn place_on(&mut self, page: &PageId, part: Option<&Part>) -> Result<RevisedPlace, Error> {
        let area = Some(self.area_of(page)?);
        let mut views = self.page(page)?.1.placed_views();
        let block = views.find(|view| match part {
            Some(Part::Texts(blocks)) => blocks.contains(&view.block),
            Some(Part::Entries(_)) => holds(part, view.block.as_str()),
            _ => false,
        });
        Ok(RevisedPlace {
            at: match block {
                Some(view) => Changed::Block(page.clone(), view.block.clone()),
                None => Changed::Views(page.clone()),
            },
            area,
            row: None,
            pages: vec![page.clone()],
        })
    }

    fn place_of_table(
        &mut self,
        table: &BlockId,
        part: Option<Part>,
    ) -> Result<Option<RevisedPlace>, Error> {
        if !self.tables()?.iter().any(|known| known.id == *table) {
            return Ok(None);
        }
        let mut pages = self.pages_showing(table)?;
        for app in self.apps()? {
            let document = Document::App(app.id.clone());
            let connected = self.visiting(document, |workspace| {
                let doc = workspace.app_doc(&app.id)?;
                Ok::<_, Error>(read_connections(doc, &ROOT))
            });
            let connected = connected.is_ok_and(|all| all.values().any(|used| used == table));
            if connected || self.app_tables(&app.id)?.contains(table) {
                pages.extend(self.pages_with(&app.id)?);
            }
        }
        let mut row = None;
        if let Some(Part::Rows { rows, .. }) = part {
            let (_, index) = self.database_index(table)?;
            let rows = index.named(&rows);
            row = rows.first().map(|row| row.id.clone());
            pages.extend(rows.iter().map(|row| row.page_in(table)));
        }
        Ok(Some(RevisedPlace {
            at: Changed::Table(table.clone()),
            area: None,
            row,
            pages,
        }))
    }

    fn pages_with(&mut self, app: &BlockId) -> Result<Vec<PageId>, Error> {
        let views = self.app_views(app)?;
        Ok(views.into_iter().map(|(_, page)| page).collect())
    }
}
