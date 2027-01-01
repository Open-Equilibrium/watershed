use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use visible_text::hides_in_name;

use crate::Capability::Read;
use crate::automation::{encode, field_text, fill};
use crate::database::Database;
use crate::store::{KeptKind, Store, Write};
use crate::told_name::{self, ToldName};
use crate::{
    Actor, AreaId, Automation, AutomationId, AutomationSetup, AutomationStep, BlockId,
    ChosenPairing, Created, Error, FieldId, FieldKind, Mutation, Permission, RoleId, Row, RowId,
    Step, Workspace,
};

pub const MAX_TASK: usize = 4_000;
pub(crate) const MAX_NAME: usize = 200;
pub(crate) const MAX_FIELD_NAME: usize = 80;
const MAX_ALLOWED: usize = 50;
const PERSONS: &str = "Assign takes only the task as text, and outside is not yours to turn on: \
                       only a person chooses the agent, host, project and access.";
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadPermissions {
    Supervised,
    AutoAcceptEdits,
    Auto,
    FullAccess,
}

impl ThreadPermissions {
    fn label(self) -> &'static str {
        match self {
            Self::Supervised => "Supervised",
            Self::AutoAcceptEdits => "Auto-accept edits",
            Self::Auto => "Auto",
            Self::FullAccess => "Full Access",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPick {
    pub instance: String,
    pub model: String,
    pub options: Vec<(String, String)>,
    pub toggles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub role: RoleId,
    pub area: Option<AreaId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewThread {
    pub root: String,
    pub project: String,
    pub model: ModelPick,
    pub permissions: ThreadPermissions,
    pub access: Option<Access>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ask_access: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub together: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedAgent {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Assignee {
    Agent(NamedAgent),
    Thread(Box<NewThread>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assign {
    pub host: String,
    pub host_name: String,
    pub to: Assignee,
    pub task: String,
    pub field: Option<FieldId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worker {
    pub host: String,
    pub host_name: String,
    pub thread: String,
    pub agent: Option<NamedAgent>,
    pub message: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
    #[serde(skip)]
    pub rows: usize,
}

impl AutomationSetup {
    pub fn assigns(&self) -> Option<&Assign> {
        self.assign_step().and_then(|(_, step)| match &step.act {
            Step::Assign(assign) => Some(assign.as_ref()),
            _ => None,
        })
    }

    pub fn fills(&self) -> bool {
        (self.steps.iter()).any(|step| matches!(step.act, Step::Fill(_)))
    }

    pub(crate) fn sets_to_work(&self) -> bool {
        self.fills() || self.assigns().is_some()
    }

    pub(crate) fn passes_outside(&self) -> bool {
        self.outside && self.fills() && self.assigns().is_some()
    }

    pub(crate) fn asks_first(&self) -> bool {
        self.sets_to_work() || self.trigger.as_ref().is_some_and(crate::Trigger::scheduled)
    }

    pub(crate) fn stays_off(&self) -> String {
        format!(
            "{} stays off. Switch it on here to allow its steps.",
            told_name::quoted(&self.name)
        )
    }
}

impl Assign {
    pub(crate) fn access(&self) -> Option<&Access> {
        match &self.to {
            Assignee::Agent(_) => None,
            Assignee::Thread(thread) => thread.access.as_ref(),
        }
    }

    pub(crate) fn shares(&self) -> bool {
        matches!(&self.to, Assignee::Thread(thread) if thread.together)
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        let long = |text: &str| text.chars().count() > MAX_NAME;
        let named = match &self.to {
            Assignee::Agent(agent) => long(&agent.id) || long(&agent.name),
            Assignee::Thread(thread) => {
                thread.root.len() > 1_024
                    || long(&thread.project)
                    || long(&thread.model.instance)
                    || long(&thread.model.model)
                    || thread.model.options.len() + thread.model.toggles.len() > 20
                    || thread.model.toggles.iter().any(|id| id.len() > 64)
                    || thread
                        .model
                        .options
                        .iter()
                        .any(|(id, value)| id.len() + value.len() > 128)
            }
        };
        if named
            || long(&self.host)
            || long(&self.host_name)
            || self.task.chars().count() > MAX_TASK
        {
            return Err(Error::TooLong);
        }
        Ok(())
    }
}

pub fn fingerprint(automation: &Automation) -> Result<String, Error> {
    let setup = encode(&automation.setup)?;
    let switch = automation
        .switched
        .as_deref()
        .filter(|_| {
            automation
                .setup
                .trigger
                .as_ref()
                .is_some_and(crate::Trigger::scheduled)
        })
        .unwrap_or_default();
    Ok(digest(&format!("{}{setup}{switch}", automation.role)))
}

pub(crate) fn digest(text: &str) -> String {
    let hash = Sha256::digest(text);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn on_one_line(text: &str, most: usize) -> String {
    let kept = text
        .split(|letter: char| letter.is_whitespace() || hides_in_name(letter))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    kept.chars().take(most).collect()
}

impl Worker {
    pub(crate) fn label(&self) -> &str {
        self.agent.as_ref().map_or("Thread", |agent| &agent.name)
    }
}

pub(crate) fn known<T>(found: Result<T, Error>) -> Result<Option<T>, Error> {
    match found {
        Ok(found) => Ok(Some(found)),
        Err(Error::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) struct Arming {
    automation: Option<AutomationId>,
    on: bool,
    chooses: bool,
    keep_clock: bool,
}

impl<S: Store> Workspace<S> {
    pub(crate) fn armed(&mut self, automation: &Automation) -> Result<bool, Error> {
        if !automation.setup.asks_first() {
            return Ok(true);
        }
        let print = self.store.kept(KeptKind::Armed, automation.id.as_str())?;
        Ok(print.as_deref() == Some(&fingerprint(automation)?))
    }

    fn asking_first(&mut self, automation: &AutomationId) -> Result<bool, Error> {
        Ok(self.automation(automation)?.setup.asks_first())
    }

    pub(crate) fn needs_person(&mut self, mutation: &Mutation) -> Result<bool, Error> {
        match mutation {
            Mutation::CreateAutomation { setup } => Ok(setup.asks_first()),
            Mutation::SetAutomation { automation, setup } => {
                Ok(setup.asks_first() || self.asking_first(automation)?)
            }
            Mutation::SetAutomationOn { automation, .. }
            | Mutation::SetAutomationRole { automation, .. } => self.asking_first(automation),
            _ => Ok(false),
        }
    }

    pub(crate) fn check_choices(&mut self, mutation: &Mutation) -> Result<(), Error> {
        let (setup, stored) = match mutation {
            Mutation::CreateAutomation { setup } => (setup, None),
            Mutation::SetAutomation { automation, setup } => {
                (setup, Some(self.automation(automation)?.setup))
            }
            _ => return Ok(()),
        };
        let stored = stored.as_ref();
        let chosen = stored.and_then(AutomationSetup::assigns);
        let chooses = |step: &AutomationStep| {
            let Step::Assign(given) = &step.act else {
                return false;
            };
            let mut kept = chosen.cloned();
            kept.iter_mut()
                .for_each(|kept| kept.task.clone_from(&given.task));
            **given != Assign::open(&given.task) && kept.as_ref() != Some(&**given)
        };
        let outside = setup.outside && !stored.is_some_and(|stored| stored.outside);
        match outside || setup.steps.iter().any(chooses) {
            true => Err(Error::Refused(PERSONS.into())),
            false => Ok(()),
        }
    }

    pub(crate) fn arming(
        &mut self,
        actor: &Actor,
        approver: Option<&Actor>,
        mutation: &Mutation,
    ) -> Result<Option<Arming>, Error> {
        let person = matches!(actor, Actor::Person(_)) && approver.is_none();
        let arming = |automation: Option<&AutomationId>, on, chooses| Arming {
            automation: automation.cloned(),
            on: on && person,
            chooses: chooses && person,
            keep_clock: false,
        };
        Ok(Some(match mutation {
            Mutation::CreateAutomation { .. } => arming(None, false, true),
            Mutation::SetAutomationOn { automation, on } => {
                let missing = *on
                    && known(self.automation(automation))?
                        .is_some_and(|known| known.pairing == ChosenPairing::Missing);
                arming(Some(automation), *on, missing)
            }
            Mutation::SetAutomation { automation, setup } => {
                let known = known(self.automation(automation))?;
                let given = |setup: &AutomationSetup| {
                    let assign = setup.assigns()?;
                    Some((assign.host.clone(), assign.access()?.clone()))
                };
                let before = known.as_ref().and_then(|known| given(&known.setup));
                let on = known
                    .as_ref()
                    .is_some_and(|known| known.on && !setup.drops_conditions(&known.setup));
                let mut change = arming(Some(automation), on, before != given(setup));
                if change.on
                    && let Some(mut known) = known
                {
                    known.setup.name.clone_from(&setup.name);
                    change.keep_clock = known.setup == **setup;
                }
                change
            }
            Mutation::SetAutomationRole { automation, .. } => {
                let known = known(self.automation(automation))?;
                arming(Some(automation), known.is_some_and(|known| known.on), false)
            }
            _ => return Ok(None),
        }))
    }

    pub(crate) fn keep_switch(
        &mut self,
        id: &AutomationId,
        setup: &AutomationSetup,
    ) -> Result<(), Error> {
        let mut stored = self.automation(id)?;
        let on = stored.on;
        stored.setup.clone_from(setup);
        self.arm_stored(stored, on, true)
    }

    pub(crate) fn restore_switch(
        &mut self,
        id: &AutomationId,
        left: &mut crate::Left,
    ) -> Result<(), Error> {
        let Some(stored) = self.stored_automation(id)? else {
            return Ok(());
        };
        let on = stored.on && !stored.setup.sets_to_work() && self.was_armed(&stored)?;
        if stored.on && !on && stored.setup.asks_first() {
            left.notices.push(stored.setup.stays_off());
        }
        self.arm_stored(stored, on, false)
    }

    fn was_armed(&mut self, stored: &Automation) -> Result<bool, Error> {
        if self.armed(stored)? {
            return Ok(true);
        }
        let print = fingerprint(stored)?;
        let before = self.store.kept(KeptKind::Allowed, stored.id.as_str())?;
        Ok(before.is_some_and(|before| before.split(' ').any(|known| known == print)))
    }

    pub(crate) fn arm(&mut self, arming: Arming, made: Option<&Created>) -> Result<(), Error> {
        let automation = match (arming.automation, made) {
            (Some(automation), _) => automation,
            (None, Some(Created::Automation(automation))) => automation.clone(),
            (None, _) => return Ok(()),
        };
        if arming.chooses {
            let chosen = self.pairing_now(&automation)?;
            self.pending.extend(chosen);
        }
        let stored = self.automation(&automation)?;
        self.arm_stored(stored, arming.on, arming.keep_clock)
    }

    fn arm_stored(&mut self, stored: Automation, on: bool, keep_clock: bool) -> Result<(), Error> {
        let (kind, id) = (KeptKind::Armed, stored.id.to_string());
        let print = match on && stored.setup.asks_first() {
            true => Some(fingerprint(&stored)?),
            false => None,
        };
        let scheduled = stored
            .setup
            .trigger
            .as_ref()
            .is_some_and(crate::Trigger::scheduled);
        if !keep_clock && (scheduled || self.store.kept(KeptKind::Clock, &id)?.is_some()) {
            let value =
                (scheduled && on).then(|| crate::due::Clock::start(crate::clock::now_ms() / 1000));
            self.pending.push(Write::Keep {
                kind: KeptKind::Clock,
                id: id.clone(),
                value,
            });
        }
        let held = self.store.kept(kind, &id)?;
        if print.is_none() && held.is_none() {
            return Ok(());
        }
        if let Some(held) = held.filter(|held| scheduled && Some(held) != print.as_ref()) {
            let before = self.store.kept(KeptKind::Allowed, &id)?.unwrap_or_default();
            let older = before
                .split(' ')
                .filter(|known| !known.is_empty() && *known != held);
            let prints: Vec<_> = [held.as_str()]
                .into_iter()
                .chain(older)
                .take(MAX_ALLOWED)
                .collect();
            self.pending.push(Write::Keep {
                kind: KeptKind::Allowed,
                id: id.clone(),
                value: Some(prints.join(" ")),
            });
        }
        let value = print;
        self.pending.push(Write::Keep { kind, id, value });
        Ok(())
    }

    pub(crate) fn shown_title(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        row: &RowId,
    ) -> Result<String, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let shown = self.shown_row(reader, table, row)?;
        Ok(database
            .title()
            .map(|field| field_text(field, &shown))
            .unwrap_or_default())
    }

    pub(crate) fn title_for(
        &mut self,
        role: &RoleId,
        table: &BlockId,
        row: &RowId,
    ) -> Result<String, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        if !self.allows(role, table)?.allows(Read) {
            return Ok(String::new());
        }
        let role = Permission::Role(role.clone());
        let hidden = self.hidden_fields(&role, table, &database, &[])?;
        match database.title() {
            Some(first) if hidden.contains(&first.id) => Ok(String::new()),
            _ => Ok(on_one_line(&self.shown_title(&role, table, row)?, MAX_NAME)),
        }
    }

    pub(crate) fn shown_row(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        row: &RowId,
    ) -> Result<Row, Error> {
        self.reading_as(reader, |w| {
            w.tab_database(table)?;
            let mut shown = w.calculated_row(table, row)?;
            w.finish_rows(reader, table, std::slice::from_mut(&mut shown))?;
            Ok(shown)
        })
    }

    pub fn test_message(&mut self, automation: &AutomationId) -> Result<(String, String), Error> {
        let automation = self.automation(automation)?;
        let (table, row) = self.test_row(&automation)?;
        let (at, _) = automation.setup.assign_step().ok_or(Error::NotFound)?;
        self.rehearse(&automation, &table, &row, 0..at, |this| {
            let title = this.title_for(&automation.role, &table, &row)?;
            let host = automation.setup.assigns().map(|assign| &*assign.host);
            let liq = match automation.pairing {
                ChosenPairing::Other => None,
                _ => this.liq_on(host.unwrap_or_default())?,
            };
            let row = this.row_told(&automation, &table, &row, "")?;
            let message = this.assign_message(&automation, &table, &[row], liq.as_deref())?;
            Ok((title, message))
        })
    }
}

pub(crate) fn assign_told(assign: &Assign) -> String {
    if assign.host.is_empty() {
        return "Full Access, a person still chooses the agent, project and Workspace access"
            .into();
    }
    let host = told_name::quoted(&assign.host_name);
    let thread = match &assign.to {
        Assignee::Agent(_) => return format!("on {host}"),
        Assignee::Thread(thread) => thread,
    };
    let access = match &thread.access {
        None => "no Workspace access".to_owned(),
        Some(Access { role, area }) => {
            let area = area.as_ref().map_or_else(
                || "the whole Workspace".to_owned(),
                |area| ToldName::Area(area.clone()).later(),
            );
            let role = ToldName::Role(role.clone()).later();
            format!("Workspace access as {role} in {area}")
        }
    };
    let rows = match thread.together {
        true => ", one thread for the rows one change brings together",
        false => "",
    };
    let mode = thread.permissions.label();
    let mode = match thread.permissions {
        ThreadPermissions::FullAccess => mode.to_owned(),
        _ => format!("{mode} (cannot start until configured anew with Full Access)"),
    };
    format!(
        "in {} on {host} with {}, {mode}, {access}{rows}",
        told_name::quoted(&thread.project),
        told_name::quoted(&thread.model.model),
    )
}

pub(crate) fn agent_field(database: &Database) -> Option<FieldId> {
    let field = |field: &&crate::Field| field.kind == FieldKind::Agent;
    database
        .fields
        .iter()
        .find(field)
        .map(|field| field.id.clone())
}

pub(crate) fn agent_name<'a>(taken: impl Iterator<Item = &'a str>) -> String {
    let taken: Vec<&str> = taken.collect();
    let mut name = "Agent".to_owned();
    let mut next = 2;
    while taken.contains(&name.as_str()) {
        name = format!("Agent {next}");
        next += 1;
    }
    name
}

pub(crate) fn named(task: &str, database: &Database) -> String {
    fill(task, |id| {
        let known = database.fields.iter().find(|field| field.id.as_str() == id);
        let name = known.map_or("", |field| &field.name);
        let name = told_name::quoted(&on_one_line(name, MAX_FIELD_NAME));
        format!("the field {name}")
    })
}
