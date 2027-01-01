use liquid_core::{
    Access, Assign, Assignee, Attention, Automation, AutomationSetup, AutomationStep, CellChange,
    CellInput, ChangeRows, FieldId, Fill, LastRun, LeftRow, ModelPick, NamedAgent, NewThread,
    Order, OrderRow, PlannedRow, PlannedStep, Ran, SharedThreads, Start, StartFor, StartState,
    Step, TestPlan, ThreadPermissions, Trigger, Worker,
};

use super::database::filters;
use super::{Mirror, mirrors, same_fields, same_kinds};
use crate::api::automation::{
    BridgeAssign, BridgeAttention, BridgeAttentionKind, BridgeAutomationSetup, BridgeCellChange,
    BridgeFill, BridgeLastRun, BridgeLeftRow, BridgeNamedAgent, BridgeNewThread, BridgeOrder,
    BridgeOrderRow, BridgePlannedRow, BridgePlannedStep, BridgeRan, BridgeRepeat,
    BridgeSharedThreads, BridgeStart, BridgeStartComment, BridgeStartRow, BridgeStartState,
    BridgeStep, BridgeStepCell, BridgeStepKind, BridgeTestPlan, BridgeTrigger, BridgeTriggerKind,
    BridgeWorker, BridgeWorkspaceAutomation,
};
use crate::api::session::{BridgeModelChoice, BridgePermissions};
use crate::given::{each, each_given, given, needed};
use crate::message::message;

mirrors! {
    (automation: Automation) -> BridgeWorkspaceAutomation {
        missing: automation.setup.missing().mirror(),
        mark: liquid_core::fingerprint(&automation).unwrap_or_default(),
        id, setup, on, attention, last, owner, role, template, came_with, pairing,
    }
    (setup: AutomationSetup) -> BridgeAutomationSetup {
        name, trigger, conditions, steps, outside,
    }
    (last: LastRun) -> BridgeLastRun {
        at, set, added, pages, notified, kept, assigned, skipped, filled, unsure, changed,
        threads,
        stopped: None,
    }
    (step: PlannedStep) -> BridgePlannedStep { what, skipped, waits, fields, rows, more }
    (row: PlannedRow) -> BridgePlannedRow { title, changes, hidden }
    (plan: TestPlan) -> BridgeTestPlan { title, steps, failure: plan.failure.map(message) }
    (ran: Ran) -> BridgeRan {
        automation,
        name,
        notices,
        action: ran.outcome.clone().ok().flatten().mirror(),
        failure: ran.outcome.err().map(message),
    }
    (worker: Worker) -> BridgeWorker {
        host, host_name, thread, agent, assignment: worker.message, shared, rows,
    }
    (fill: Fill) -> BridgeFill { read, fill, instruction, like, unsure }
    (order: Order) -> BridgeOrder {
        title, message, previous, calls, fresh, stale, rows, left,
    }
    (row: OrderRow) -> BridgeOrderRow { start: row.id, title, previous }
    (row: LeftRow) -> BridgeLeftRow { start: row.id, title, reason }
    (shared: SharedThreads) -> BridgeSharedThreads { tables, taken_out }
    (start: Start) -> BridgeStart {
        id,
        row: match &start.what {
            StartFor::Row { automation, name, table, row } => Some(BridgeStartRow {
                automation: automation.clone().mirror(),
                name: name.clone(),
                table: table.clone().mirror(),
                row: row.clone().mirror(),
            }),
            StartFor::Comment { .. } => None,
        },
        comment: match &start.what {
            StartFor::Comment { page, comment } => Some(BridgeStartComment {
                page: page.clone().mirror(),
                comment: comment.clone().mirror(),
            }),
            StartFor::Row { .. } => None,
        },
        title,
        to,
        thread,
        over,
        held,
        state: match &start.state {
            StartState::Asked => BridgeStartState::Asked,
            StartState::Ready => BridgeStartState::Ready,
            StartState::Sending => BridgeStartState::Sending,
            StartState::Canceled => BridgeStartState::Canceled,
            StartState::Refused(_) => BridgeStartState::Refused,
        },
        refused: match start.state {
            StartState::Refused(reason) => Some(reason),
            _ => None,
        },
        outside: start.outside,
        shows: start.shows,
        unread: start.unread,
        together: start.together,
        gathers: start.gathers,
    }
}

same_fields! {
    BridgeNamedAgent = NamedAgent { id, name }
}

same_kinds! {
    BridgePermissions = ThreadPermissions { Supervised, AutoAcceptEdits, Auto, FullAccess }
}

impl Mirror<BridgeWorker> for Box<Worker> {
    fn mirror(self) -> BridgeWorker {
        (*self).mirror()
    }
}

impl Mirror<BridgeAssign> for Assign {
    fn mirror(self) -> BridgeAssign {
        let (agent, thread) = match self.to {
            Assignee::Agent(agent) => (Some(agent.mirror()), None),
            Assignee::Thread(thread) => (None, Some((*thread).mirror())),
        };
        BridgeAssign {
            host: self.host,
            host_name: self.host_name,
            agent,
            thread,
            task: self.task,
        }
    }
}

impl Mirror<BridgeNewThread> for NewThread {
    fn mirror(self) -> BridgeNewThread {
        let (role, area) = match self.access {
            Some(Access { role, area }) => (Some(role.mirror()), area.mirror()),
            None => (None, None),
        };
        let (option_ids, values) = self.model.options.into_iter().unzip();
        BridgeNewThread {
            root: self.root,
            project: self.project,
            model: BridgeModelChoice {
                instance: self.model.instance,
                model: self.model.model,
                option_ids,
                values,
                toggle_ids: self.model.toggles,
            },
            permissions: self.permissions.mirror(),
            role,
            area,
            ask_access: self.ask_access,
            together: self.together,
        }
    }
}

impl BridgeAssign {
    fn to_core(&self) -> Result<Assign, String> {
        let to = match (&self.agent, &self.thread) {
            (Some(agent), None) => Assignee::Agent(agent.clone().mirror()),
            (None, Some(thread)) => Assignee::Thread(Box::new(thread.to_core()?)),
            (Some(_), Some(_)) => {
                return Err("the step names both an agent and a new thread; choose one".into());
            }
            (None, None) => return Err("the step names no agent".into()),
        };
        Ok(Assign {
            host: self.host.clone(),
            host_name: self.host_name.clone(),
            to,
            task: self.task.clone(),
            field: None,
        })
    }
}

impl BridgeFill {
    pub(crate) fn to_core(&self) -> Result<Fill, String> {
        Ok(Fill {
            read: each_given(&self.read, "field")?,
            fill: each_given(&self.fill, "field")?,
            instruction: self.instruction.clone(),
            like: self.like,
            unsure: self.unsure.mirror(),
        })
    }
}

impl BridgeNewThread {
    fn to_core(&self) -> Result<NewThread, String> {
        let model = self.model.clone();
        if model.option_ids.len() != model.values.len() {
            return Err("the model's options do not match their values".into());
        }
        let access = match given::<Option<_>>(&self.role, "role")? {
            Some(role) => Some(Access {
                role,
                area: given(&self.area, "area")?,
            }),
            None => None,
        };
        Ok(NewThread {
            root: self.root.clone(),
            project: self.project.clone(),
            model: ModelPick {
                instance: model.instance,
                model: model.model,
                options: model.option_ids.into_iter().zip(model.values).collect(),
                toggles: model.toggle_ids,
            },
            permissions: self.permissions.mirror(),
            ask_access: self.ask_access && access.is_none(),
            together: self.together,
            access,
        })
    }
}

impl Mirror<BridgeTrigger> for Trigger {
    fn mirror(self) -> BridgeTrigger {
        use liquid_core::Repeat;
        let mut minute = None;
        let mut repeat = None;

        let (kind, table, field) = match self {
            Self::DateComes(table, id, at) => {
                minute = Some(at);
                (BridgeTriggerKind::DateComes, table, Some(id))
            }
            Self::TimeComes(table, at, cycle) => {
                minute = Some(at);
                repeat = Some(match cycle {
                    Repeat::Daily => (BridgeRepeat::Daily, 1),
                    Repeat::Weekdays => (BridgeRepeat::Weekdays, 1),
                    Repeat::Weekly(day) => (BridgeRepeat::Weekly, day),
                    Repeat::Monthly(day) => (BridgeRepeat::Monthly, day),
                });
                (BridgeTriggerKind::TimeComes, table, None)
            }
            Self::RowAdded(table) => (BridgeTriggerKind::RowAdded, table, None),
            Self::FieldChanged(table, field) => {
                (BridgeTriggerKind::FieldChanged, table, Some(field))
            }
            Self::Clicked(table, field) => (BridgeTriggerKind::Clicked, table, Some(field)),
        };
        BridgeTrigger {
            minute,
            repeat,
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
            BridgeTriggerKind::DateComes => {
                Trigger::DateComes(table, field()?, self.minute.ok_or("Choose a time")?)
            }
            BridgeTriggerKind::TimeComes => Trigger::TimeComes(
                table,
                self.minute.ok_or("Choose a time")?,
                match self.repeat.ok_or("Choose when")? {
                    (BridgeRepeat::Daily, _) => liquid_core::Repeat::Daily,
                    (BridgeRepeat::Weekdays, _) => liquid_core::Repeat::Weekdays,
                    (BridgeRepeat::Weekly, d) => liquid_core::Repeat::Weekly(d),
                    (BridgeRepeat::Monthly, d) => liquid_core::Repeat::Monthly(d),
                },
            ),
            BridgeTriggerKind::RowAdded => Trigger::RowAdded(table),
            BridgeTriggerKind::FieldChanged => Trigger::FieldChanged(table, field()?),
            BridgeTriggerKind::Clicked => Trigger::Clicked(table, field()?),
        })
    }
}

impl Mirror<BridgeStepCell> for (FieldId, CellInput) {
    fn mirror(self) -> BridgeStepCell {
        let from_row = self.1 == CellInput::TriggerRow;
        let (value, from) = match self.1 {
            CellInput::Value(value) => (Some(value.mirror()), None),
            CellInput::Trigger(from) => (None, Some(from.mirror())),
            CellInput::TriggerRow => (None, None),
        };
        BridgeStepCell {
            field: self.0.mirror(),
            value,
            from,
            from_row,
            change: BridgeCellChange::Set,
        }
    }
}

impl Mirror<BridgeStepCell> for (FieldId, CellChange) {
    fn mirror(self) -> BridgeStepCell {
        let (change, input) = match self.1 {
            CellChange::Set(input) => (BridgeCellChange::Set, input),
            CellChange::Add(input) => (BridgeCellChange::Add, input),
            CellChange::Remove(input) => (BridgeCellChange::Remove, input),
        };
        BridgeStepCell {
            change,
            ..(self.0, input).mirror()
        }
    }
}

impl BridgeStepCell {
    fn to_core(&self) -> Result<(FieldId, CellInput), String> {
        let input = match given(&self.from, "from")? {
            Some(from) => CellInput::Trigger(from),
            None if self.from_row => CellInput::TriggerRow,
            None => CellInput::Value(needed(&self.value, "value")?.to_core()?),
        };
        Ok((given(&self.field, "field")?, input))
    }

    fn change(&self) -> Result<(FieldId, CellChange), String> {
        let (field, input) = self.to_core()?;
        let change = match self.change {
            BridgeCellChange::Set => CellChange::Set,
            BridgeCellChange::Add => CellChange::Add,
            BridgeCellChange::Remove => CellChange::Remove,
        };
        Ok((field, change(input)))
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
            assign: None,
            only_if: Vec::new(),
            fill: None,
            filters: Vec::new(),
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
            Self::Assign(assign) => BridgeStep {
                assign: Some((*assign).mirror()),
                ..empty(BridgeStepKind::Assign)
            },
            Self::Fill(fill) => BridgeStep {
                fill: Some((*fill).mirror()),
                ..empty(BridgeStepKind::Fill)
            },
            Self::ChangeRows(change) => BridgeStep {
                table: Some(change.table.mirror()),
                filters: change.filters.mirror(),
                cells: change.cells.mirror(),
                ..empty(BridgeStepKind::ChangeRows)
            },
        }
    }
}

impl Mirror<BridgeStep> for AutomationStep {
    fn mirror(self) -> BridgeStep {
        BridgeStep {
            only_if: self.only_if.mirror(),
            ..self.act.mirror()
        }
    }
}

impl BridgeStep {
    fn to_core(&self) -> Result<AutomationStep, String> {
        Ok(AutomationStep {
            act: self.act()?,
            only_if: filters(&self.only_if)?,
        })
    }

    fn act(&self) -> Result<Step, String> {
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
            BridgeStepKind::Assign => {
                Step::Assign(Box::new(needed(&self.assign, "assign")?.to_core()?))
            }
            BridgeStepKind::Fill => Step::Fill(Box::new(needed(&self.fill, "fill")?.to_core()?)),
            BridgeStepKind::ChangeRows => Step::ChangeRows(Box::new(ChangeRows {
                table: given(&self.table, "table")?,
                filters: filters(&self.filters)?,
                cells: each(&self.cells, BridgeStepCell::change)?,
            })),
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
            outside: self.outside,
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
            Self::FieldChanged { table, field } => BridgeAttention {
                table,
                field: Some(field),
                ..empty(BridgeAttentionKind::FieldChanged)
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
