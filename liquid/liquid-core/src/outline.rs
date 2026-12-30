use crate::agent::unreadable;
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{BlockKind, Error, PageId, ParagraphId, Permission, TextStyle, ViewId};

pub struct Heading {
    pub view: ViewId,
    pub index: usize,
    pub paragraph: ParagraphId,
    pub line: usize,
    pub level: u8,
    pub text: String,
}

impl<S: Store> Workspace<S> {
    pub fn outline(&mut self, reader: &Permission, page: &PageId) -> Result<Vec<Heading>, Error> {
        if !self.opens(reader, Scope::Page(page.clone()))? {
            return Err(unreadable());
        }
        let mut found = Vec::new();
        for (index, view) in self.views(page, 0, usize::MAX)?.iter().enumerate() {
            if view.kind != BlockKind::Section {
                continue;
            }
            let hidden = self.hidden_values(reader, page, &view.block)?;
            let paragraphs = self.legible_section(page, &view.block, &hidden)?;
            for (line, paragraph) in paragraphs.into_iter().enumerate() {
                if let TextStyle::Heading(level) = paragraph.style {
                    found.push(Heading {
                        view: view.id.clone(),
                        index,
                        text: paragraph.text(),
                        paragraph: paragraph.id,
                        line,
                        level,
                    });
                }
            }
        }
        Ok(found)
    }
}
