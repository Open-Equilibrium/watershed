use liquid_core::{
    AreaId, Attention, Automation, AutomationSetup, BlockId, CellInput, FieldId, LastRun, PageId,
    Ran, Step, Trigger,
};

use super::database::{BridgeCell, BridgeFilter, filter};
use super::workspace::{id, message};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTriggerKind {
    RowAdded,
    FieldChanged,
    Clicked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTrigger {
    pub kind: BridgeTriggerKind,
    pub table: String,
    pub field: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeStepKind {
    Set,
    AddRow,
    CreatePage,
    Notify,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeStepCell {
    pub field: String,
    pub value: Option<BridgeCell>,
    pub from: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeStep {
    pub kind: BridgeStepKind,
    pub field: Option<String>,
    pub value: Option<BridgeCell>,
    pub table: Option<String>,
    pub cells: Vec<BridgeStepCell>,
    pub message: Option<String>,
    pub template: Option<String>,
    pub area: Option<String>,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeAutomationSetup {
    pub name: String,
    pub trigger: Option<BridgeTrigger>,
    pub conditions: Vec<BridgeFilter>,
    pub steps: Vec<BridgeStep>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAttentionKind {
    TableDeleted,
    FieldRemoved,
    OptionRemoved,
    TemplateDeleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAttention {
    pub kind: BridgeAttentionKind,
    pub table: String,
    pub field: Option<String>,
    pub option: Option<String>,
    pub page: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLastRun {
    pub at: i64,
    pub set: i64,
    pub added: i64,
    pub pages: i64,
    pub notified: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeWorkspaceAutomation {
    pub id: String,
    pub setup: BridgeAutomationSetup,
    pub on: bool,
    pub attention: Option<BridgeAttention>,
    pub last: Option<BridgeLastRun>,
    pub owner: Option<String>,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRan {
    pub automation: String,
    pub name: String,
    pub notices: Vec<String>,
    pub failure: Option<String>,
}

impl BridgeTrigger {
    fn of(trigger: &Trigger) -> Self {
        let (kind, table, field) = match trigger {
            Trigger::RowAdded(table) => (BridgeTriggerKind::RowAdded, table, None),
            Trigger::FieldChanged(table, field) => {
                (BridgeTriggerKind::FieldChanged, table, Some(field))
            }
            Trigger::Clicked(table, field) => (BridgeTriggerKind::Clicked, table, Some(field)),
        };
        Self {
            kind,
            table: table.to_string(),
            field: field.map(ToString::to_string),
        }
    }

    fn to_core(&self) -> Result<Trigger, String> {
        let table = id(&Some(self.table.clone()), BlockId::parse, "table")?;
        let field = || id(&self.field, FieldId::parse, "field");
        Ok(match self.kind {
            BridgeTriggerKind::RowAdded => Trigger::RowAdded(table),
            BridgeTriggerKind::FieldChanged => Trigger::FieldChanged(table, field()?),
            BridgeTriggerKind::Clicked => Trigger::Clicked(table, field()?),
        })
    }
}

impl BridgeStep {
    fn of(step: &Step) -> Self {
        let empty = Self {
            kind: BridgeStepKind::Notify,
            field: None,
            value: None,
            table: None,
            cells: Vec::new(),
            message: None,
            template: None,
            area: None,
            parent: None,
        };
        match step {
            Step::Set { field, value } => Self {
                kind: BridgeStepKind::Set,
                field: Some(field.to_string()),
                value: Some(BridgeCell::of(value)),
                ..empty
            },
            Step::AddRow { table, cells } => Self {
                kind: BridgeStepKind::AddRow,
                table: Some(table.to_string()),
                cells: cells
                    .iter()
                    .map(|(field, input)| BridgeStepCell {
                        field: field.to_string(),
                        value: match input {
                            CellInput::Value(value) => Some(BridgeCell::of(value)),
                            CellInput::Trigger(_) => None,
                        },
                        from: match input {
                            CellInput::Value(_) => None,
                            CellInput::Trigger(from) => Some(from.to_string()),
                        },
                    })
                    .collect(),
                ..empty
            },
            Step::CreatePage {
                template,
                area,
                parent,
                title,
            } => Self {
                kind: BridgeStepKind::CreatePage,
                field: title.as_ref().map(ToString::to_string),
                template: Some(template.to_string()),
                area: Some(area.to_string()),
                parent: parent.as_ref().map(ToString::to_string),
                ..empty
            },
            Step::Notify { message } => Self {
                message: Some(message.clone()),
                ..empty
            },
        }
    }

    fn to_core(&self) -> Result<Step, String> {
        Ok(match self.kind {
            BridgeStepKind::Set => Step::Set {
                field: id(&self.field, FieldId::parse, "field")?,
                value: self.value.as_ref().ok_or("value is missing")?.to_core()?,
            },
            BridgeStepKind::AddRow => Step::AddRow {
                table: id(&self.table, BlockId::parse, "table")?,
                cells: self
                    .cells
                    .iter()
                    .map(|cell| {
                        let field = id(&Some(cell.field.clone()), FieldId::parse, "field")?;
                        let input = match (&cell.from, &cell.value) {
                            (Some(from), _) => {
                                CellInput::Trigger(id(&Some(from.clone()), FieldId::parse, "from")?)
                            }
                            (None, Some(value)) => CellInput::Value(value.to_core()?),
                            (None, None) => return Err("value is missing".to_string()),
                        };
                        Ok((field, input))
                    })
                    .collect::<Result<_, String>>()?,
            },
            BridgeStepKind::CreatePage => Step::CreatePage {
                template: id(&self.template, PageId::parse, "template")?,
                area: id(&self.area, AreaId::parse, "area")?,
                parent: self
                    .parent
                    .as_ref()
                    .map(|_| id(&self.parent, PageId::parse, "parent"))
                    .transpose()?,
                title: self
                    .field
                    .as_ref()
                    .map(|_| id(&self.field, FieldId::parse, "title"))
                    .transpose()?,
            },
            BridgeStepKind::Notify => Step::Notify {
                message: self.message.clone().ok_or("message is missing")?,
            },
        })
    }
}

impl BridgeAutomationSetup {
    fn of(setup: &AutomationSetup) -> Self {
        Self {
            name: setup.name.clone(),
            trigger: setup.trigger.as_ref().map(BridgeTrigger::of),
            conditions: setup.conditions.iter().map(BridgeFilter::of).collect(),
            steps: setup.steps.iter().map(BridgeStep::of).collect(),
        }
    }

    pub(crate) fn to_core(&self) -> Result<AutomationSetup, String> {
        Ok(AutomationSetup {
            name: self.name.clone(),
            trigger: self
                .trigger
                .as_ref()
                .map(BridgeTrigger::to_core)
                .transpose()?,
            conditions: self
                .conditions
                .iter()
                .map(filter)
                .collect::<Result<_, String>>()?,
            steps: self
                .steps
                .iter()
                .map(BridgeStep::to_core)
                .collect::<Result<_, _>>()?,
        })
    }
}

impl BridgeWorkspaceAutomation {
    pub(crate) fn of(automation: Automation) -> Self {
        Self {
            id: automation.id.to_string(),
            setup: BridgeAutomationSetup::of(&automation.setup),
            on: automation.on,
            attention: automation.attention.map(|attention| match attention {
                Attention::TableDeleted { name } => BridgeAttention {
                    kind: BridgeAttentionKind::TableDeleted,
                    table: name,
                    field: None,
                    option: None,
                    page: None,
                },
                Attention::TemplateDeleted { name } => BridgeAttention {
                    kind: BridgeAttentionKind::TemplateDeleted,
                    table: String::new(),
                    field: None,
                    option: None,
                    page: Some(name),
                },
                Attention::FieldRemoved { table, field } => BridgeAttention {
                    kind: BridgeAttentionKind::FieldRemoved,
                    table,
                    field: Some(field),
                    option: None,
                    page: None,
                },
                Attention::OptionRemoved {
                    table,
                    field,
                    option,
                } => BridgeAttention {
                    kind: BridgeAttentionKind::OptionRemoved,
                    table,
                    field: Some(field),
                    option: Some(option),
                    page: None,
                },
            }),
            last: automation.last.map(|last: LastRun| BridgeLastRun {
                at: last.at,
                set: last.set as i64,
                added: last.added as i64,
                pages: last.pages as i64,
                notified: last.notified as i64,
            }),
            owner: automation.owner.map(|owner| owner.to_string()),
            role: automation.role.to_string(),
        }
    }
}

impl BridgeRan {
    pub(crate) fn of(ran: Ran) -> Self {
        Self {
            automation: ran.automation.to_string(),
            name: ran.name,
            notices: ran.notices,
            failure: ran.outcome.err().map(message),
        }
    }
}
