use super::{Outgoing, Shared, answer, missing::Missing, to};
use crate::database::Database;
use crate::host::scheduled_tasks;
use crate::requests::Begins;
use crate::routines;
use crate::store::Store;
use crate::t3::answer::each;
use crate::{Permissions, ScheduledTasks, TaskChange, Thread};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

pub(super) const FOREIGN: &str = "Liquid did not create this scheduled task on this host.";
pub(super) const UNSUPPORTED: &str = "This needs a new configuration with Full Access in Liquid.";

pub(crate) fn record(
    db: &rusqlite::Connection,
    task: &Value,
    requested: &Value,
) -> Result<(), String> {
    let (id, created) = crate::agents::routine_identity(task).ok_or(FOREIGN)?;
    if requested["id"] != id
        || task["runtimeMode"] != requested["runtimeMode"]
        || task["threadId"] != requested["threadId"]
    {
        return Err(FOREIGN.into());
    }
    routines::give_to_liquid(db, (id, created))
}

pub(super) fn require(store: &Store, task: &Value, active: bool) -> Result<(), String> {
    require_owned(store, task, active, FOREIGN)
}

pub(crate) fn allowed(
    store: &Store,
    liquid: bool,
    active: bool,
) -> impl Fn(&Value) -> Result<(), String> {
    move |task| match liquid {
        true => require(store, task, active),
        false => Ok(()),
    }
}

fn require_owned(store: &Store, task: &Value, active: bool, missing: &str) -> Result<(), String> {
    if !routines::is_liquids(&store.db(), task)? {
        return Err(missing.into());
    }
    if active { full_access(task) } else { Ok(()) }
}

pub(super) fn full_access(task: &Value) -> Result<(), String> {
    match task["runtimeMode"] == "full-access" {
        true => Ok(()),
        false => Err("The host operator must confirm Full Access for this task in T3 Code.".into()),
    }
}

pub(super) fn check_change(
    shared: &Shared,
    task: &Value,
    change: &TaskChange,
) -> Result<(), String> {
    require(
        &shared.store,
        task,
        !matches!(change, TaskChange::Enabled(false) | TaskChange::Delete),
    )?;
    if matches!(change, TaskChange::Edit(edit) if edit.permissions.is_some()) {
        return Err("Manage task permissions in T3 Code.".into());
    }
    Ok(())
}

pub(super) fn profile(shared: &Shared, thread: &str) -> Result<(), String> {
    let mode: Option<String> = shared.store.db().found(
        "SELECT permissions FROM agent_profile p JOIN agent_thread t ON p.id = t.agent
         WHERE t.thread = ?1",
        [thread],
        |row| row.get(0),
    )?;
    if mode.is_some_and(|mode| {
        serde_json::from_str::<Permissions>(&mode).ok() != Some(Permissions::FullAccess)
    }) {
        return Err(UNSUPPORTED.into());
    }
    Ok(())
}

pub(super) fn owned_list(shared: &Shared, list: &Value) -> Result<Value, String> {
    let tasks = each(&list["tasks"]).cloned().collect();
    Ok(json!({"tasks": owned(&shared.store, tasks)?}))
}

fn count_outside(
    shared: &Shared,
    list: &Value,
    waiting: &[crate::WaitingRoutine],
) -> Result<usize, String> {
    let db = shared.store.db();
    let mut outside = 0;
    for task in each(&list["tasks"]) {
        let mut waiting = waiting.iter().map(|waiting| &waiting.arrived.routine);
        if !waiting.any(|routine| task["id"] == routine.id) && !routines::ever_liquids(&db, task)? {
            outside += 1;
        }
    }
    Ok(outside)
}

pub(super) fn incomplete(shared: &Shared, owned: &Value) -> Result<Vec<crate::Agent>, String> {
    let db = shared.store.db();
    let shown: Vec<&Value> = each(&owned["tasks"]).collect();
    let mut incomplete = Vec::new();
    for agent in crate::agents::list(&db, &shared.home)? {
        let seen = crate::agents::seen(&db, &agent.id)?;
        let listed = shared.agents.listed(&agent.id);
        for (task, _) in crate::agents::last_state(&seen, listed.as_ref()) {
            let absent = shown.iter().all(|shown| shown["id"] != task["id"]);
            if absent && routines::is_or_was_liquids(&db, &task)? {
                incomplete.push(agent);
                break;
            }
        }
    }
    Ok(incomplete)
}

pub(super) async fn watch(
    shared: &Shared,
    thread: Option<String>,
    out: &Outgoing,
    id: u64,
) -> Result<(), String> {
    let announced = shared.announced.subscribe();
    let mut stream = shared
        .host
        .client
        .action("scheduledTasks.subscribe", json!({}))
        .await?;
    let serial = &shared.agents.serial;
    let read = |list: &Value, missing: &mut Missing| {
        scheduled_tasks::tasks(list)?;
        let every = list;
        let list = owned_list(shared, list)?;
        if let Some(thread) = &thread {
            return to(crate::thread::details::automations(&list, thread));
        }
        let tasks = each(&list["tasks"]);
        let waiting = super::arrived::waiting(shared, every)?;
        to(ScheduledTasks {
            time_zone: scheduled_tasks::task_zone(every),
            tasks: tasks.filter_map(scheduled_tasks::scheduled_task).collect(),
            may_miss: missing.routines(&list)?,
            outside: count_outside(shared, every, &waiting)?,
            waiting,
        })
    };
    let mut missing = Missing::new(shared);
    let all = thread.is_none();
    let list = if !all {
        let first = tokio::time::timeout(crate::t3::FIRST_WAIT, stream.recv()).await;
        first.map_err(|_| "T3 did not answer in time.")?
    } else {
        stream.recv().await
    };
    let list = list.ok_or("T3 ended the task list.")?;
    let recording = serial.try_lock().is_err();
    let first = read(&list, &mut missing)?;
    let state = (stream, announced, list, first.clone(), recording, missing);
    let items = futures_util::stream::unfold(state, |state| {
        let read = &read;
        async move {
            let (mut stream, mut announced, mut list, shown, mut recording, mut missing) = state;
            loop {
                recording = tokio::select! {
                    next = stream.recv() => {
                        list = next?;
                        missing.relist();
                        serial.try_lock().is_err()
                    }
                    announcement = announced.recv() => {
                        if matches!(announcement, Err(RecvError::Closed)) {
                            return None;
                        }
                        serial.try_lock().is_err()
                    }
                    _ = serial.lock(), if recording => false,
                    () = missing.answered() => recording,
                };
                let mut now = read(&list, &mut missing);
                if let (true, Ok(now)) = (recording && all, &mut now) {
                    now["outside"] = shown["outside"].clone();
                }
                if now.as_ref() != Ok(&shown) {
                    let next = now.clone().unwrap_or(shown);
                    return Some((now, (stream, announced, list, next, recording, missing)));
                }
            }
        }
    });
    answer(out, id, first, items).await;
    Ok(())
}

pub(crate) fn automation<'a>(
    store: &Store,
    list: &'a Value,
    thread: &str,
    identity: (&str, &str),
    active: bool,
) -> Result<&'a Value, String> {
    let owned =
        |task: &Value| require_owned(store, task, active, scheduled_tasks::TASK_UNAVAILABLE);
    scheduled_tasks::created(list, identity, &json!(thread), &owned)
}

pub(super) async fn check_automation(
    shared: &Shared,
    thread: &Thread,
    call: &crate::api::ThreadCall,
) -> Result<(), String> {
    use crate::api::ThreadCall::*;
    let (id, created, active) = match call {
        SetAutomationEnabled {
            id,
            created_at,
            enabled,
        } => (id, created_at, *enabled),
        SetAutomationDelivery { id, created_at, .. } | RunAutomationNow { id, created_at } => {
            (id, created_at, true)
        }
        _ => return Ok(()),
    };
    let list = shared.host.scheduled_tasks().await?;
    automation(&shared.store, &list, thread.id(), (id, created), active).map(drop)
}

pub(super) async fn may_begin(shared: &Shared, begins: Begins<'_>) -> Result<(), String> {
    match begins {
        Begins::Nothing | Begins::Checked => Ok(()),
        Begins::New(Permissions::FullAccess) => Ok(()),
        Begins::New(_) => Err(UNSUPPORTED.into()),
        Begins::Turn(thread) | Begins::Answer(thread) | Begins::Later(thread) => {
            goes_on(shared, thread).await
        }
        Begins::Workflow(run) => {
            let threads = crate::host::workflows::threads(&shared.host.client, run).await?;
            for thread in threads.keys() {
                goes_on(shared, thread).await?;
            }
            Ok(())
        }
    }
}

pub(super) async fn goes_on(shared: &Shared, thread: &str) -> Result<(), String> {
    profile(shared, thread)?;
    crate::host::may_go_on(&shared.host.client, thread).await
}

pub(super) async fn runs_in(shared: &Shared, task: &Value) -> Result<(), String> {
    match task["threadId"].as_str() {
        Some(thread) => goes_on(shared, thread).await,
        None => Ok(()),
    }
}

pub(super) fn check_id(id: Option<&str>) -> Result<(), String> {
    id.filter(|id| !id.is_empty() && id.trim() == *id)
        .map(drop)
        .ok_or_else(|| FOREIGN.into())
}

pub(super) fn managed(store: &Store, agent: &str) -> Result<bool, String> {
    store.db().one(
        "SELECT EXISTS(SELECT 1 FROM liquid_agent WHERE agent=?1)",
        [agent],
        |row| row.get(0),
    )
}

pub(super) fn routines(
    store: &Store,
    agent: &crate::Agent,
    list: &Value,
    thread: &str,
) -> Result<Vec<Value>, String> {
    let copies = super::agents::bound(list, thread);
    match managed(store, &agent.id)? {
        true => owned(store, copies),
        false => Ok(copies),
    }
}

pub(crate) fn carried(
    store: &Store,
    agent: &crate::Agent,
    tasks: Vec<Value>,
) -> Result<Vec<Value>, String> {
    along(store, agent, managed(store, &agent.id)?, tasks)
}

pub(super) fn along(
    store: &Store,
    agent: &crate::Agent,
    scoped: bool,
    tasks: Vec<Value>,
) -> Result<Vec<Value>, String> {
    let db = store.db();
    kept(tasks, |task| {
        routines::goes_along(&db, &agent.id, task, scoped)
    })
}

pub(super) fn owned(store: &Store, tasks: Vec<Value>) -> Result<Vec<Value>, String> {
    let db = store.db();
    kept(tasks, |task| routines::is_liquids(&db, task))
}

fn kept<T>(list: Vec<T>, keeps: impl Fn(&T) -> Result<bool, String>) -> Result<Vec<T>, String> {
    let kept = list.into_iter().filter_map(|one| match keeps(&one) {
        Ok(keeps) => keeps.then_some(Ok(one)),
        Err(error) => Some(Err(error)),
    });
    kept.collect()
}

pub(super) fn check_edit(shared: &Shared, change: &crate::AgentChange) -> Result<(), String> {
    if of_routine(change) {
        let rewrites = change.before.is_some() && change.after.is_some();
        for (text, existing) in [(&change.before, change.held), (&change.after, !change.held)] {
            let Some(text) = text else { continue };
            let copy: Value = serde_json::from_str(text).map_err(|_| FOREIGN)?;
            require(&shared.store, &copy, rewrites && existing)?;
        }
    }
    Ok(())
}

pub(super) fn waiting(store: &Store, agent: &str) -> Result<Vec<crate::AgentChange>, String> {
    let db = store.db();
    kept(crate::agents::changes(&db, agent)?, |change| {
        Ok(change.held && !change.undone && !outside(&db, change)?)
    })
}

pub(super) fn outside(
    db: &rusqlite::Connection,
    change: &crate::AgentChange,
) -> Result<bool, String> {
    Ok(of_routine(change) && !made_here(db, change)?)
}

fn of_routine(change: &crate::AgentChange) -> bool {
    use crate::AgentChangeKind::*;
    matches!(change.kind, RoutineAdded | RoutineRemoved | RoutineChanged)
}

pub(crate) fn shown(
    db: &rusqlite::Connection,
    mut changes: Vec<crate::AgentChange>,
) -> Result<Vec<crate::AgentChange>, String> {
    for change in &mut changes {
        if outside(db, change)? {
            change.kind = crate::AgentChangeKind::RoutineChanged;
            (change.before, change.after, change.routine) = (None, None, None);
            change.outside_liquid = true;
            change.applies = false;
        }
    }
    Ok(changes)
}

fn made_here(db: &rusqlite::Connection, change: &crate::AgentChange) -> Result<bool, String> {
    let mut texts = change.before.iter().chain(&change.after).peekable();
    if texts.peek().is_none() {
        return Ok(false);
    }
    for text in texts {
        let copy: Value = serde_json::from_str(text).unwrap_or_default();
        if !routines::is_or_was_liquids(db, &copy)? {
            return Ok(false);
        }
    }
    Ok(true)
}
