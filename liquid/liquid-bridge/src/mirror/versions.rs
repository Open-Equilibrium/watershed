use liquid_core::{
    EarlierResult, MovedFrom, PartChange, PartShown, Piece, PieceChange, RowChanged, VersionBefore,
    VersionBlock, VersionCell, VersionChanges, VersionParagraph, VersionPart, VersionRow,
    VersionTable, VersionValue,
};

use super::{Mirror, mirrors};
use crate::api::versions::{
    BridgeEarlierKind, BridgeEarlierResult, BridgeFormulaChange, BridgeMovedFrom,
    BridgeNamedFormula, BridgePiece, BridgeVersionBlock, BridgeVersionCell, BridgeVersionChange,
    BridgeVersionChanges, BridgeVersionParagraph, BridgeVersionPart, BridgeVersionRow,
    BridgeVersionTable, BridgeVersionValue,
};

mirrors! {
    (piece: Piece) -> BridgePiece { change, text, marks }
    (moved: MovedFrom) -> BridgeMovedFrom { up, below }
    (formula: (String, String)) -> BridgeFormulaChange { before: formula.0, after: formula.1 }
    (paragraph: VersionParagraph) -> BridgeVersionParagraph {
        block, style, indent, pieces, rewritten, formulas,
    }
    (value: VersionValue) -> BridgeVersionValue { cell, names }
    (cell: VersionCell) -> BridgeVersionCell { field, before, after }
    (row: VersionRow) -> BridgeVersionRow { id, change, name, cells }
    (table: VersionTable) -> BridgeVersionTable { rows, more }
    (block: VersionBlock) -> BridgeVersionBlock { view, name, files, table }
}

impl Mirror<BridgeVersionChange> for PieceChange {
    fn mirror(self) -> BridgeVersionChange {
        match self {
            Self::Same => BridgeVersionChange::Same,
            Self::Removed => BridgeVersionChange::Removed,
            Self::Added => BridgeVersionChange::Added,
        }
    }
}

impl Mirror<BridgeVersionChange> for PartChange {
    fn mirror(self) -> BridgeVersionChange {
        match self {
            Self::Same => BridgeVersionChange::Same,
            Self::Added => BridgeVersionChange::Added,
            Self::Removed => BridgeVersionChange::Removed,
            Self::Changed => BridgeVersionChange::Changed,
        }
    }
}

impl Mirror<BridgeVersionChange> for RowChanged {
    fn mirror(self) -> BridgeVersionChange {
        match self {
            Self::Changed => BridgeVersionChange::Changed,
            Self::Added => BridgeVersionChange::Added,
            Self::Removed => BridgeVersionChange::Removed,
        }
    }
}

impl Mirror<BridgeVersionPart> for VersionPart {
    fn mirror(self) -> BridgeVersionPart {
        let (paragraph, block) = match self.shown {
            PartShown::Paragraph(paragraph) => (Some(paragraph.mirror()), None),
            PartShown::Block(block) => (None, Some(block.mirror())),
        };
        BridgeVersionPart {
            change: self.change.mirror(),
            moved: self.moved.mirror(),
            joined: self.joined,
            view: self.view.mirror(),
            notes: self.notes,
            paragraph,
            block,
        }
    }
}

impl Mirror<BridgeVersionChanges> for VersionChanges {
    fn mirror(self) -> BridgeVersionChanges {
        BridgeVersionChanges {
            deleted: self.before == VersionBefore::Deleted,
            before: match self.before {
                VersionBefore::Version(version) => Some(version.mirror()),
                VersionBefore::First | VersionBefore::Deleted => None,
            },
            title: self.title.mirror(),
            titled_by: self.titled_by.mirror(),
            notes: self.notes,
            fields: self.fields.mirror(),
            parts: self.parts.mirror(),
            unchanged: self.unchanged,
            named: self
                .named
                .into_iter()
                .map(|(formula, named)| BridgeNamedFormula { formula, named })
                .collect(),
        }
    }
}

impl Mirror<BridgeEarlierResult> for EarlierResult {
    fn mirror(self) -> BridgeEarlierResult {
        let (kind, text) = match self {
            Self::Shown(text) => (BridgeEarlierKind::Shown, text),
            Self::Deleted => (BridgeEarlierKind::Deleted, String::new()),
            Self::NotKept(text) => (BridgeEarlierKind::NotKept, text),
            Self::Outside(text) => (BridgeEarlierKind::Outside, text),
        };
        BridgeEarlierResult { kind, text }
    }
}
