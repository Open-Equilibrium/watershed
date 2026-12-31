use crate::database::failed;
use serde_json::Value;

use super::agents::{routine_mode, routine_text};
use super::{Shared, liquid};
use crate::agents::{self, Agent, AgentChangeKind, ArrivedChoice, ArrivedRoutine};
use crate::host::scheduled_tasks;
use crate::t3::answer::{Answer, each};
use crate::{WaitingRoutine, routines};

const GONE: &str = "This Automation is no longer available.";
const CHANGED: &str = "This Automation changed. Check it again.";

pub(super) async fn routines(
    shared: &Shared,
    agent: &Agent,
    outside: bool,
    liquid: bool,
) -> Result<Vec<ArrivedRoutine>, String> {
    let list = shared.host.scheduled_tasks().await?;
    let arrived = read(shared, agent, &list, outside, liquid)?.into_iter();
    let offered = arrived.filter(|(arrived, managed)| arrived.starts || !managed);
    Ok(offered.map(|(arrived, _)| arrived).collect())
}

pub(super) fn waiting(shared: &Shared, list: &Value) -> Result<Vec<WaitingRoutine>, String> {
    let agents = agents::list(&shared.store.db(), &shared.home)?;
    let mut waiting = Vec::new();
    for agent in agents {
        for (arrived, managed) in read(shared, &agent, list, false, true)? {
            let off = !arrived.proposed && !arrived.routine.enabled;
            if off && (arrived.starts || !managed) {
                let agent = agent.id.clone();
                waiting.push(WaitingRoutine { agent, arrived });
            }
        }
    }
    Ok(waiting)
}

type Managed = bool;

fn read(
    shared: &Shared,
    agent: &Agent,
    list: &Value,
    outside: bool,
    liquid: bool,
) -> Result<Vec<(ArrivedRoutine, Managed)>, String> {
    let db = shared.store.db();
    let mut arrived = Vec::new();
    for task in super::agents::bound(list, &agent.thread) {
        let came = routines::has_arrived(&db, &agent.id, &task)?;
        let managed = routines::is_liquids(&db, &task)?;
        let starts = task["enabled"] == false && routines::waits(&db, &task)?;
        let offered = match outside {
            true => !came && !managed,
            false => came || starts && (!liquid || managed),
        };
        if offered && agents::routine_identity(&task).is_some() {
            let shown = shown(&task, &agent.thread, (came, starts, false))?;
            arrived.extend(shown.map(|shown| (shown, managed)));
        }
    }
    if outside {
        return Ok(arrived);
    }
    for change in agents::changes(&db, &agent.id)? {
        if change.kind != AgentChangeKind::RoutineAdded || !change.held || change.undone {
            continue;
        }
        let Some(proposed) = routine_text(change.kind, &change.after)? else {
            continue;
        };
        let made = each(&list["tasks"]).any(|task| task["id"] == proposed["id"]);
        if !made && routines::has_arrived(&db, &agent.id, &proposed)? {
            let managed = routines::is_liquids(&db, &proposed)?;
            let shown = shown(&proposed, &agent.thread, (true, false, true))?;
            arrived.extend(shown.map(|shown| (shown, managed)));
        }
    }
    Ok(arrived)
}

fn shown(
    task: &Value,
    thread: &str,
    (came, starts, proposed): (bool, bool, bool),
) -> Result<Option<ArrivedRoutine>, String> {
    let Some(routine) = crate::thread::routine(task) else {
        return Ok(None);
    };
    let details = agents::remembered_routine(task);
    Ok(Some(ArrivedRoutine {
        routine,
        prompt: task["prompt"].as_str().unwrap_or_default().to_owned(),
        model: Answer::of(&task["modelSelection"]),
        permissions: routine_mode(task)?,
        came,
        starts,
        proposed,
        version: crate::hosts::digest(&format!("{proposed}{thread}{details}")),
    }))
}

fn chosen(
    arrived: &[(ArrivedRoutine, Managed)],
    choice: &ArrivedChoice,
) -> Result<ArrivedRoutine, String> {
    let (id, created) = (&choice.id, &choice.created_at);
    let same = |routine: &crate::Automation| routine.id == *id && routine.created_at == *created;
    let mut arrived = arrived.iter().map(|(arrived, _)| arrived);
    let found = arrived.find(|arrived| same(&arrived.routine));
    match found.ok_or(GONE)? {
        found if found.version == choice.version => Ok(found.clone()),
        _ => Err(CHANGED.to_owned()),
    }
}

pub(super) async fn confirm(
    shared: &Shared,
    agent: &Agent,
    choices: &[ArrivedChoice],
    outside: bool,
) -> Result<(), String> {
    let list = shared.host.scheduled_tasks().await?;
    let arrived = read(shared, agent, &list, outside, true)?;
    let mut db = shared.store.db();
    let tx = db.transaction().map_err(failed)?;
    for choice in choices {
        chosen(&arrived, choice)?;
        let identity = (&*choice.id, &*choice.created_at);
        routines::give_to_liquid(&tx, identity)?;
        if !outside {
            routines::decided(&tx, identity)?;
        }
    }
    tx.commit().map_err(failed)
}

pub(super) async fn start(
    shared: &Shared,
    agent: &Agent,
    choices: &[ArrivedChoice],
    liquid: bool,
) -> Result<(), String> {
    checked(shared, agent, choices, liquid).await?;
    for choice in choices {
        let (title, task) = checked(shared, agent, std::slice::from_ref(choice), liquid)
            .await?
            .remove(0);
        let identity = (&*choice.id, &*choice.created_at);
        if liquid {
            routines::give_to_liquid(&shared.store.db(), identity)?;
        }
        if let Err(error) = scheduled_tasks::set_enabled(&shared.host.client, &task, true).await {
            let list = shared.host.scheduled_tasks().await.map_err(|_| {
                format!("Whether {title} was started is not known, because T3 does not answer.")
            })?;
            if scheduled_tasks::same(&list, identity).map(|task| &task["enabled"])
                != Ok(&Value::Bool(true))
            {
                return Err(format!("{title} was not started: {error}"));
            }
        }
        routines::decided(&shared.store.db(), identity)?;
        super::agents::absorb_enabled(shared, agent, identity.0, true)?;
    }
    Ok(())
}

async fn checked(
    shared: &Shared,
    agent: &Agent,
    choices: &[ArrivedChoice],
    liquid: bool,
) -> Result<Vec<(String, Value)>, String> {
    let list = shared.host.scheduled_tasks().await?;
    let arrived = read(shared, agent, &list, false, liquid)?;
    let mut checked = Vec::new();
    for choice in choices {
        let found = chosen(&arrived, choice)?;
        let task = scheduled_tasks::same(&list, (&choice.id, &choice.created_at))?;
        if liquid {
            liquid::full_access(task)?;
        }
        checked.push((found.routine.title, task.clone()));
    }
    Ok(checked)
}
