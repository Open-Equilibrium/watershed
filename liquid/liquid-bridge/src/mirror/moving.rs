use liquid_core::{
    FieldId, FieldMove, Landing, MoveBack, MoveOffer, MovedSince, OfferedField, RowId, Since,
    StaysBehind, Worker,
};

use super::Mirror;
use crate::api::automation::BridgeWorker;
use crate::api::moving::{
    BridgeFieldMove, BridgeLanding, BridgeMoveBack, BridgeMoveHow, BridgeMoveOffer,
    BridgeMovedOption, BridgeMovedSince, BridgeOfferedField, BridgeOfferedTitle, BridgeSince,
    BridgeStaysBehind,
};
use crate::given::{each, given};

impl Mirror<BridgeFieldMove> for (FieldId, FieldMove) {
    fn mirror(self) -> BridgeFieldMove {
        let (field, how) = self;
        let (how, into, options) = match how {
            FieldMove::Into { field, options } => (BridgeMoveHow::Into, Some(field), options),
            FieldMove::Add => (BridgeMoveHow::Add, None, Vec::new()),
            FieldMove::Page => (BridgeMoveHow::Page, None, Vec::new()),
            FieldMove::LeaveOut => (BridgeMoveHow::LeaveOut, None, Vec::new()),
        };
        let options = options.into_iter().map(|(from, to)| BridgeMovedOption {
            from: from.mirror(),
            to: to.mirror(),
        });
        BridgeFieldMove {
            field: field.mirror(),
            how,
            into: into.mirror(),
            options: options.collect(),
        }
    }
}

impl BridgeFieldMove {
    pub(crate) fn to_core(&self) -> Result<(FieldId, FieldMove), String> {
        let how = match self.how {
            BridgeMoveHow::Into => FieldMove::Into {
                field: given(&self.into, "field")?,
                options: each(&self.options, |pair| {
                    Ok((given(&pair.from, "option")?, given(&pair.to, "option")?))
                })?,
            },
            BridgeMoveHow::Add => FieldMove::Add,
            BridgeMoveHow::Page => FieldMove::Page,
            BridgeMoveHow::LeaveOut => FieldMove::LeaveOut,
        };
        Ok((given(&self.field, "field")?, how))
    }
}

impl Mirror<BridgeOfferedField> for OfferedField {
    fn mirror(self) -> BridgeOfferedField {
        BridgeOfferedField {
            name: self.name,
            kind: self.kind.mirror(),
            address: self.address.mirror(),
            shown: self.shown,
            filled: self.filled.mirror(),
            how: (self.field, self.how).mirror(),
            into: self.into.mirror(),
        }
    }
}

impl Mirror<BridgeLanding> for Landing {
    fn mirror(self) -> BridgeLanding {
        BridgeLanding {
            field: self.field.mirror(),
            name: self.name,
            shown: self.shown,
            left: self.left,
            lost: self.lost.mirror(),
        }
    }
}

impl Mirror<BridgeWorker> for (RowId, Worker) {
    fn mirror(self) -> BridgeWorker {
        self.1.mirror()
    }
}

impl Mirror<BridgeMoveOffer> for MoveOffer {
    fn mirror(self) -> BridgeMoveOffer {
        BridgeMoveOffer {
            name: self.name,
            title: BridgeOfferedTitle {
                name: self.title.name,
                shown: self.title.shown,
                into: self.title.into,
                left: self.title.left,
                lost: self.title.lost.mirror(),
            },
            fields: self.fields.mirror(),
            linking: self.linking.mirror(),
            comments: self.comments.mirror(),
            leaves_area: self.leaves_area,
            enters_area: self.enters_area,
            workers: self.workers.mirror(),
        }
    }
}

impl Mirror<BridgeStaysBehind> for StaysBehind {
    fn mirror(self) -> BridgeStaysBehind {
        BridgeStaysBehind {
            table: self.table,
            rows: self.rows.mirror(),
        }
    }
}

impl Mirror<BridgeMoveBack> for MoveBack {
    fn mirror(self) -> BridgeMoveBack {
        BridgeMoveBack {
            from: self.from.mirror(),
            rows: self.rows.mirror(),
            to: self.to.mirror(),
        }
    }
}

impl Mirror<BridgeMovedSince> for MovedSince {
    fn mirror(self) -> BridgeMovedSince {
        let (since, what) = match self.since {
            Since::Changed { field } => (BridgeSince::Changed, Some(field)),
            Since::PageChanged => (BridgeSince::PageChanged, None),
            Since::Deleted => (BridgeSince::Deleted, None),
            Since::MovedOn { table } => (BridgeSince::MovedOn, Some(table)),
            Since::NoWayBack => (BridgeSince::NoWayBack, None),
        };
        BridgeMovedSince {
            since,
            what,
            by: self.by.mirror(),
            table: self.table,
            back: self.back.mirror(),
        }
    }
}
