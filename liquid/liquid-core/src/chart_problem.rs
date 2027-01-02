use crate::model;
use crate::role::Scope;
use crate::source::SOURCES;
use crate::store::Store;
use crate::{ChartSource, Document, Workspace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartProblem {
    what: What,
    state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Table,
    Source,
    Calculation,
    Page,
    Field,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    First,
    Latest,
    Highest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Unread,
    Overflow {
        order: Order,
        shown: usize,
        total: usize,
    },
    Deleted,
    DeletedForGood,
}

impl ChartProblem {
    pub(crate) const FIELD: Self = Self {
        what: What::Field,
        state: State::Deleted,
    };

    pub(crate) const CALCULATION: Self = Self {
        what: What::Calculation,
        state: State::Deleted,
    };

    pub(crate) const UNREAD: Self = Self {
        what: What::Source,
        state: State::Unread,
    };

    pub(crate) fn of(source: &ChartSource) -> Self {
        let what = match source {
            ChartSource::Table(_) => What::Table,
            ChartSource::Source(_) => What::Source,
            ChartSource::Calculation { .. } => What::Page,
        };
        Self {
            what,
            state: State::Deleted,
        }
    }

    pub(crate) fn overflow(source: &ChartSource, order: Order, shown: usize, total: usize) -> Self {
        Self {
            state: State::Overflow {
                order,
                shown,
                total,
            },
            ..Self::of(source)
        }
    }

    pub(crate) fn left<S: Store>(workspace: &mut Workspace<S>, source: &ChartSource) -> Self {
        let state = match source.was_purged(workspace) {
            true => State::DeletedForGood,
            false => State::Deleted,
        };
        Self {
            state,
            ..Self::of(source)
        }
    }

    pub fn deleted(self) -> Option<&'static str> {
        match (self.state, self.what) {
            (State::Unread | State::Overflow { .. }, _) | (_, What::Field) => None,
            (_, What::Table) => Some("Deleted Table"),
            (_, What::Source) => Some("Deleted Source"),
            (_, What::Calculation | What::Page) => Some("Deleted Calculation"),
        }
    }

    pub fn says(self, may_change: bool) -> String {
        let what = match self.what {
            What::Field => return "A field this Chart needs is missing.".into(),
            What::Table => "The Table this Chart shows",
            What::Source => "The Source this Chart shows",
            What::Calculation => "The Calculation this Chart shows",
            What::Page => "The Page of this Calculation",
        };
        let (gone, instead) = match self.state {
            State::Overflow {
                order,
                shown,
                total,
            } => {
                let which = match order {
                    Order::First => "First",
                    Order::Latest => "Latest",
                    Order::Highest => "Highest",
                };
                return format!("{which} {shown} of {total} groups");
            }
            State::Unread => return "Liquid cannot read the file of this Source.".into(),
            State::Deleted => ("was deleted.", "Restore it, or choose other data."),
            State::DeletedForGood => ("was deleted for good.", "Choose other data."),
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

    fn was_purged<S: Store>(&self, workspace: &mut Workspace<S>) -> bool {
        let (map, id) = match self {
            Self::Table(table) => (model::TABLES, table.as_str()),
            Self::Source(source) => (SOURCES, source.as_str()),
            Self::Calculation { page, .. } => (model::PAGES, page.as_str()),
        };
        let document = match self {
            Self::Table(_) => Document::Workspace,
            _ => match workspace.area_holding(map, id) {
                Ok(Some(area)) => Document::Area(area),
                _ => return false,
            },
        };
        let doc = workspace.doc(&document);
        doc.is_ok_and(|doc| model::is_purged(doc, map, id))
    }
}
