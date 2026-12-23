use liquid_core::{
    Attention, Automation, AutomationSetup, CellInput, FieldId, LastRun, Ran, Step, Trigger,
};

use super::database::filters;
use super::{Mirror, mirrors};
use crate::api::automation::{
    BridgeAttention, BridgeAttentionKind, BridgeAutomationSetup, BridgeLastRun, BridgeRan,
    BridgeStep, BridgeStepCell, BridgeStepKind, BridgeTrigger, BridgeTriggerKind,
    BridgeWorkspaceAutomation,
};
use crate::given::{each, given, needed};
use crate::message::message;

mirrors! {
    (automation: Automation) -> BridgeWorkspaceAutomation {
        id, setup, on, attention, last, owner, role,
    }
    (setup: AutomationSetup) -> BridgeAutomationSetup { name, trigger, conditions, steps }
    (last: LastRun) -> BridgeLastRun { at, set, added, pages, notified, kept }
    (ran: Ran) -> BridgeRan { automation, name, notices, failure: ran.outcome.err().map(message) }
}

impl Mirror<BridgeTrigger> for Trigger {
    fn mirror(self) -> BridgeTrigger {
        let (kind, table, field) = match self {
            Self::RowAdded(table) => (BridgeTriggerKind::RowAdded, table, None),
            Self::FieldChanged(table, field) => {
                (BridgeTriggerKind::FieldChanged, table, Some(field))
            }
            Self::Clicked(table, field) => (BridgeTriggerKind::Clicked, table, Some(field)),
        };
        BridgeTrigger {
            kind,
            table: table.mirror(),
            field: field.mirror(),
        }
    }
}

impl BridgeTrigger {
    fn to_core(&self) -> Result<Trigger, String> {
        let table = given(&self.table, "table")?;
        let field = || given(&self.field, "field");
        Ok(match self.kind {
            BridgeTriggerKind::RowAdded => Trigger::RowAdded(table),
            BridgeTriggerKind::FieldChanged => Trigger::FieldChanged(table, field()?),
            BridgeTriggerKind::Clicked => Trigger::Clicked(table, field()?),
        })
    }
}

impl Mirror<BridgeStepCell> for (FieldId, CellInput) {
    fn mirror(self) -> BridgeStepCell {
        let (value, from) = match self.1 {
            CellInput::Value(value) => (Some(value.mirror()), None),
            CellInput::Trigger(from) => (None, Some(from.mirror())),
        };
        BridgeStepCell {
            field: self.0.mirror(),
            value,
            from,
        }
    }
}

impl BridgeStepCell {
    fn to_core(&self) -> Result<(FieldId, CellInput), String> {
        let input = match given(&self.from, "from")? {
            Some(from) => CellInput::Trigger(from),
            None => CellInput::Value(needed(&self.value, "value")?.to_core()?),
        };
        Ok((given(&self.field, "field")?, input))
    }
}

impl Mirror<BridgeStep> for Step {
    fn mirror(self) -> BridgeStep {
        let empty = |kind| BridgeStep {
            kind,
            field: None,
            value: None,
            remove: None,
            table: None,
            cells: Vec::new(),
            message: None,
            template: None,
            area: None,
            parent: None,
            row: false,
        };
        match self {
            Self::Set { field, value } => BridgeStep {
                field: Some(field.mirror()),
                value: Some(value.mirror()),
                ..empty(BridgeStepKind::Set)
            },
            Self::Change { field, add, remove } => BridgeStep {
                field: Some(field.mirror()),
                value: Some(add.mirror()),
                remove: Some(remove.mirror()),
                ..empty(BridgeStepKind::Change)
            },
            Self::AddRow { table, cells } => BridgeStep {
                table: Some(table.mirror()),
                cells: cells.mirror(),
                ..empty(BridgeStepKind::AddRow)
            },
            Self::CreatePage {
                template,
                area,
                parent,
                title,
                row,
            } => BridgeStep {
                row,
                field: title.mirror(),
                template: Some(template.mirror()),
                area: Some(area.mirror()),
                parent: parent.mirror(),
                ..empty(BridgeStepKind::CreatePage)
            },
            Self::Notify { message } => BridgeStep {
                message: Some(message),
                ..empty(BridgeStepKind::Notify)
            },
        }
    }
}

impl BridgeStep {
    fn to_core(&self) -> Result<Step, String> {
        Ok(match self.kind {
            BridgeStepKind::Set => Step::Set {
                field: given(&self.field, "field")?,
                value: needed(&self.value, "value")?.to_core()?,
            },
            BridgeStepKind::Change => Step::Change {
                field: given(&self.field, "field")?,
                add: needed(&self.value, "value")?.to_core()?,
                remove: needed(&self.remove, "remove")?.to_core()?,
            },
            BridgeStepKind::AddRow => Step::AddRow {
                table: given(&self.table, "table")?,
                cells: each(&self.cells, BridgeStepCell::to_core)?,
            },
            BridgeStepKind::CreatePage => Step::CreatePage {
                template: given(&self.template, "template")?,
                area: given(&self.area, "area")?,
                parent: given(&self.parent, "parent")?,
                title: given(&self.field, "title")?,
                row: self.row,
            },
            BridgeStepKind::Notify => Step::Notify {
                message: given(&self.message, "message")?,
            },
        })
    }
}

impl BridgeAutomationSetup {
    pub(crate) fn to_core(&self) -> Result<AutomationSetup, String> {
        let trigger = self.trigger.as_ref().map(BridgeTrigger::to_core);
        Ok(AutomationSetup {
            name: self.name.clone(),
            trigger: trigger.transpose()?,
            conditions: filters(&self.conditions)?,
            steps: each(&self.steps, BridgeStep::to_core)?,
        })
    }
}

impl Mirror<BridgeAttention> for Attention {
    fn mirror(self) -> BridgeAttention {
        let empty = |kind| BridgeAttention {
            kind,
            table: String::new(),
            field: None,
            option: None,
            page: None,
        };
        match self {
            Self::TableDeleted { name } => BridgeAttention {
                table: name,
                ..empty(BridgeAttentionKind::TableDeleted)
            },
            Self::TemplateDeleted { name } => BridgeAttention {
                page: Some(name),
                ..empty(BridgeAttentionKind::TemplateDeleted)
            },
            Self::FieldRemoved { table, field } => BridgeAttention {
                table,
                field: Some(field),
                ..empty(BridgeAttentionKind::FieldRemoved)
            },
            Self::OptionRemoved {
                table,
                field,
                option,
            } => BridgeAttention {
                table,
                field: Some(field),
                option: Some(option),
                ..empty(BridgeAttentionKind::OptionRemoved)
            },
        }
    }
}
