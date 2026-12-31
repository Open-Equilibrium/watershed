use automerge::ReadDoc;
use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId};
use serde::{Deserialize, Serialize};

use crate::model::{self, KIND};
use crate::section::{self, SectionEdit};
use crate::workspace::Written;
use crate::{
    BlockKind, Callout, CalloutId, CalloutKind, Changed, Error, PageId, Paragraph, Store,
    TextStyle, View, ViewId, Workspace,
};

const DONE: TextStyle = TextStyle::Todo { done: true };

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockTurn {
    Paragraph,
    Heading1,
    Heading2,
    Heading3,
    Bullet,
    Numbered,
    Todo,
    Quote,
    Callout,
    Code,
    Math,
}

const KINDS: [(BlockTurn, &str, Option<TextStyle>); 11] = [
    (BlockTurn::Paragraph, "Text", Some(TextStyle::Paragraph)),
    (
        BlockTurn::Heading1,
        "Heading 1",
        Some(TextStyle::Heading(1)),
    ),
    (
        BlockTurn::Heading2,
        "Heading 2",
        Some(TextStyle::Heading(2)),
    ),
    (
        BlockTurn::Heading3,
        "Heading 3",
        Some(TextStyle::Heading(3)),
    ),
    (BlockTurn::Bullet, "Bulleted list", Some(TextStyle::Bullet)),
    (
        BlockTurn::Numbered,
        "Numbered list",
        Some(TextStyle::Numbered),
    ),
    (
        BlockTurn::Todo,
        "To-do list",
        Some(TextStyle::Todo { done: false }),
    ),
    (BlockTurn::Quote, "Quote", Some(TextStyle::Quote)),
    (BlockTurn::Callout, "Callout", None),
    (BlockTurn::Code, "Code", None),
    (BlockTurn::Math, "Math", None),
];

impl BlockTurn {
    pub(crate) fn name(self) -> &'static str {
        KINDS[self as usize].1
    }

    fn style(self) -> Option<TextStyle> {
        KINDS[self as usize].2
    }

    fn kind(self) -> BlockKind {
        match self {
            Self::Code => BlockKind::Code,
            Self::Math => BlockKind::Math,
            _ => BlockKind::Section,
        }
    }
}

struct Source {
    view: View,
    entry: ObjId,
    text: ObjId,
    lines: Vec<Paragraph>,
}

impl Source {
    fn top(&self) -> impl Iterator<Item = &Paragraph> {
        let root = self.lines.iter().map(|line| line.indent).min();
        let lines = self.lines.iter();
        lines.filter(move |line| Some(line.indent) == root)
    }

    fn keeps(&self, turn: BlockTurn) -> bool {
        match turn {
            BlockTurn::Callout | BlockTurn::Todo => true,
            BlockTurn::Code | BlockTurn::Math => self.lines.iter().all(|line| {
                let plain = !matches!(line.style, DONE | TextStyle::Toggle { .. });
                plain
                    && line.indent == 0
                    && line.callout.is_none()
                    && line.runs.iter().all(|run| run.marks.is_empty())
            }),
            _ => self.top().all(|line| line.style != DONE),
        }
    }

    fn is(&self, turn: BlockTurn) -> bool {
        let framed = turn == BlockTurn::Callout;
        let mut lines = self.lines.iter();
        self.view.kind == turn.kind()
            && lines.all(|line| line.callout.is_some() == framed)
            && turn.style().is_none_or(|style| {
                self.top()
                    .all(|line| line.style == style || line.style == DONE)
            })
    }

    fn write(&self, doc: &mut AutoCommit, turn: BlockTurn) -> Result<(), Error> {
        let Self { entry, text, .. } = self;
        let section = self.view.kind == BlockKind::Section;
        if turn.kind() != BlockKind::Section {
            if section {
                doc.join_block(text, 0)?;
            }
            doc.put(entry, KIND, turn.kind().name())?;
            return Ok(());
        }
        if !section {
            crate::workspace_section::into_section(doc, entry, text)?;
        }
        let callout = (turn == BlockTurn::Callout)
            .then(CalloutId::new)
            .transpose()?
            .map(|id| Callout {
                kind: CalloutKind::Note,
                id,
            });
        let lines = section::paragraphs(doc, text)?;
        let root = lines.iter().map(|line| line.indent).min();
        let markers = (0..doc.length(text)).filter(|at| section::is_marker(doc, text, *at));
        for (at, line) in markers.collect::<Vec<_>>().into_iter().zip(&lines) {
            if let Some(style) = turn.style()
                && Some(line.indent) == root
                && line.style != DONE
            {
                section::edit(doc, text, &SectionEdit::Style { at, style })?;
            }
            if line.callout.is_some() != callout.is_some() {
                let callout = callout.clone();
                section::edit(doc, text, &SectionEdit::Callout { at, callout })?;
            }
        }
        Ok(())
    }
}

impl<S: Store> Workspace<S> {
    fn turn_sources(&mut self, page: &PageId, views: &[ViewId]) -> Result<Vec<Source>, Error> {
        let (doc, order) = self.page(page)?;
        let run = views
            .first()
            .zip(views.last())
            .and_then(|(first, last)| order.run(first, last))
            .ok_or(Error::NotFound)?;
        if !run.iter().map(|view| &view.id).eq(views) {
            return Err(Error::OutOfRange);
        }
        let mut sources = Vec::new();
        for view in run {
            let lines = match view.kind {
                BlockKind::Section => model::section(doc, view.block.as_str()),
                BlockKind::Code | BlockKind::Math => Some(Vec::new()),
                _ => return Err(Error::WrongKind),
            };
            let entry = model::of_kind(doc, view.block.as_str(), view.kind.clone())
                .ok_or(Error::NotFound)?;
            sources.push(Source {
                text: section::content(doc, &entry)?,
                lines: lines.ok_or(Error::NotFound)?,
                view,
                entry,
            });
        }
        Ok(sources)
    }

    pub fn block_turns(
        &mut self,
        page: &PageId,
        views: &[ViewId],
    ) -> Result<Vec<(BlockTurn, bool)>, Error> {
        let sources = self.turn_sources(page, views)?;
        let kept = KINDS.into_iter().map(|(turn, ..)| turn);
        Ok(kept
            .filter(|turn| sources.iter().all(|source| source.keeps(*turn)))
            .map(|turn| (turn, sources.iter().all(|source| source.is(turn))))
            .collect())
    }

    pub(crate) fn write_turn_blocks(
        &mut self,
        page: &PageId,
        views: &[ViewId],
        turn: BlockTurn,
    ) -> Result<Written, Error> {
        let sources = self.turn_sources(page, views)?;
        if !sources.iter().all(|source| source.keeps(turn)) {
            return Err(Error::WrongKind);
        }
        let (doc, order) = self.page(page)?;
        let mut written = Written::views(page);
        for source in sources.iter().filter(|source| !source.is(turn)) {
            let block = &source.view.block;
            source.write(doc, turn)?;
            order.set_kind(block, turn.kind());
            let changed = Changed::Block(page.clone(), block.clone());
            written.changed.push(changed);
        }
        Ok(written)
    }
}
