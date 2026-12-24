use crate::role::Scope;
use crate::store::Store;
use crate::{ChartSource, Document, Workspace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartGone {
    what: What,
    for_good: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Table,
    Source,
    Calculation,
    Page,
}

impl ChartGone {
    pub(crate) const CALCULATION: Self = Self {
        what: What::Calculation,
        for_good: false,
    };

    pub(crate) fn of(source: &ChartSource) -> Self {
        let what = match source {
            ChartSource::Table(_) => What::Table,
            ChartSource::Source(_) => What::Source,
            ChartSource::Calculation { .. } => What::Page,
        };
        Self {
            what,
            for_good: false,
        }
    }

    pub(crate) fn left<S: Store>(workspace: &mut Workspace<S>, source: &ChartSource) -> Self {
        let held = workspace.held(&source.document());
        Self {
            for_good: held.is_ok_and(|held| held.is_none()),
            ..Self::of(source)
        }
    }

    pub fn says(self, may_change: bool) -> String {
        let what = match self.what {
            What::Table => "The Table this Chart shows",
            What::Source => "The Source this Chart shows",
            What::Calculation => "The Calculation this Chart shows",
            What::Page => "The Page of this Calculation",
        };
        let (gone, instead) = match self.for_good {
            true => ("was deleted for good.", "Choose other data."),
            false => ("was deleted.", "Restore it, or choose other data."),
        };
        match may_change {
            true => format!("{what} {gone} {instead}"),
            false => format!("{what} {gone}"),
        }
    }
}

impl ChartSource {
    pub(crate) fn scope(&self) -> Scope {
        match self {
            Self::Table(table) => Scope::Table(table.clone()),
            Self::Source(source) => Scope::Source(source.clone()),
            Self::Calculation { page, .. } => Scope::Page(page.clone()),
        }
    }

    pub(crate) fn document(&self) -> Document {
        match self {
            Self::Table(table) => Document::Table(table.clone()),
            Self::Source(source) => Document::Source(source.clone()),
            Self::Calculation { page, .. } => Document::Page(page.clone()),
        }
    }
}
