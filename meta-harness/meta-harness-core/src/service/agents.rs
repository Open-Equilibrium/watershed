use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use tokio::task::JoinHandle;

use super::requested::Close;
use super::{Shared, arrived, elsewhere, liquid, requested, rollback, sets, to};
use crate::agents::{self, Agent, AgentChangeKind, Found, Sent, Snapshot};
use crate::api::{AgentsCall, ThreadCall};
use crate::database::Database;
use crate::handoff::Handoff;
use crate::host::scheduled_tasks::{self, Changed};
use crate::store::Store;
use crate::thread::TurnStatus;
use crate::{
    AgentEvent, NewTask, Permissions, SetChoice, StartThread, TaskChange, Thread, ThreadReference,
    Workspace, arrival, handoff, routines, thread_reference, thread_sets,
};

pub(super) const RETRY: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct Watchers {
    tasks: std::sync::Mutex<HashMap<String, JoinHandle<()>>>,
    followed: std::sync::Mutex<HashMap<String, Thread>>,
    listed: std::sync::Mutex<HashMap<String, Vec<Value>>>,
    heard: std::sync::Mutex<HashMap<String, Result<bool, String>>>,
    pub(super) retrying: std::sync::Mutex<HashSet<String>>,
    packed: std::sync::Mutex<HashMap<String, Vec<Value>>>,
    pub(super) prepared: std::sync::Mutex<HashMap<String, Instant>>,
    pub(super) left_behind: tokio::sync::Notify,
    pub(super) carrying: tokio::sync::watch::Sender<HashMap<String, bool>>,
    pub(super) serial: Arc<tokio::sync::Mutex<()>>,
}

impl Watchers {
    pub(super) fn start(&self, shared: &Arc<Shared>, id: &str) {
        let task = tokio::spawn(watch(shared.clone(), id.to_owned()));
        if let Some(old) = crate::util::lock(&self.tasks).insert(id.to_owned(), task) {
            old.abort();
        }
    }

    pub(super) fn watches(&self, id: &str) -> bool {
        crate::util::lock(&self.tasks).contains_key(id)
    }

    pub(super) fn stop(&self, id: &str) {
        if let Some(task) = crate::util::lock(&self.tasks).remove(id) {
            task.abort();
        }
        crate::util::lock(&self.followed).remove(id);
        crate::util::lock(&self.listed).remove(id);
    }

    fn followed(&self, agent: &str, thread: &str) -> Option<Thread> {
        crate::util::lock(&self.followed)
            .get(agent)
            .filter(|followed| followed.id() == thread)
            .cloned()
    }

    pub(super) fn heard(&self, job: &str) -> Option<Result<bool, String>> {
        crate::util::lock(&self.heard).get(job).cloned()
    }

    pub(super) fn hears(&self, job: &str, answer: Result<bool, String>) {
        crate::util::lock(&self.heard).insert(job.to_owned(), answer);
    }

    pub(super) fn pack(&self, thread: &str, routines: &[Value]) {
        crate::util::lock(&self.packed).insert(thread.to_owned(), routines.to_vec());
    }

    pub(super) fn unpack(&self, thread: &str) {
        crate::util::lock(&self.packed).remove(thread);
    }

    pub(super) fn packed(&self, wanted: impl Fn(&Value) -> bool) -> bool {
        let packed = crate::util::lock(&self.packed);
        packed.values().flatten().any(wanted)
    }

    pub(super) fn listed(&self, agent: &str) -> Option<Vec<Value>> {
        crate::util::lock(&self.listed).get(agent).cloned()
    }

    pub(super) fn stop_all(&self) {
        for (_, task) in crate::util::lock(&self.tasks).drain() {
            task.abort();
        }
    }
}

pub(super) fn start_all(shared: &Arc<Shared>) {
    let listed = agents::list(&shared.store.db(), &shared.home);
    match listed {
        Ok(listed) => {
            for agent in listed {
                shared.agents.start(shared, &agent.id);
            }
        }
        Err(error) => eprintln!("meta: the persistent agents are not read: {error}"),
    }
}

pub(super) async fn keep_listed(shared: Arc<Shared>) {
    let mut stopping = shared.stopping.clone();
    loop {
        let outcome = tokio::select! {
            outcome = list_routines(&shared) => outcome,
            _ = stopping.wait_for(|stop| *stop) => return,
        };
        crate::util::lock(&shared.agents.listed).clear();
        if let Err(error) = outcome {
            eprintln!("meta: the routines of the agents are not followed: {error}");
        }
        tokio::select! {
            () = tokio::time::sleep(RETRY) => {}
            _ = stopping.wait_for(|stop| *stop) => return,
        }
    }
}

async fn list_routines(shared: &Shared) -> Result<(), String> {
    let client = &shared.host.client;
    let mut lists = client.action("scheduledTasks.subscribe", json!({})).await?;
    while let Some(list) = lists.recv().await {
        scheduled_tasks::tasks(&list)?;
        let _serial = shared.agents.serial.lock().await;
        switched_on(shared, &list).await?;
        let agents = agents::list(&shared.store.db(), &shared.home)?;
        let mut changed = Vec::new();
        for agent in agents {
            if agent.previous.is_some() {
                crate::util::lock(&shared.agents.listed).remove(&agent.id);
                continue;
            }
            let routines = bound(&list, &agent.thread);
            let last = shared.agents.listed(&agent.id);
            if last.is_some_and(|last| last == routines) {
                continue;
            }
            changed.push((agent, routines));
        }
        let empty: Vec<_> = changed
            .iter()
            .filter(|(_, routines)| routines.is_empty())
            .map(|(agent, _)| agent.thread.as_str())
            .collect();
        let there = crate::host::existing_threads(client, &empty).await?;
        for (agent, routines) in changed {
            if !routines.is_empty() || there.contains(&agent.thread) {
                observe(shared, &agent, routines).await?;
            }
        }
    }
    Err("T3 closed the list of routines".to_owned())
}

async fn switched_on(shared: &Shared, listed: &Value) -> Result<(), String> {
    let on = |list: &Value| {
        let db = shared.store.db();
        let mut on = Vec::new();
        for task in crate::host::each(&list["tasks"]).filter(|task| task["enabled"] == true) {
            if routines::waits(&db, task)? {
                on.push(task.clone());
            }
        }
        Ok::<_, String>(on)
    };
    if on(listed)?.is_empty() {
        return Ok(());
    }
    for task in on(&shared.host.scheduled_tasks().await?)? {
        if let Some(identity) = agents::routine_identity(&task) {
            routines::decided(&shared.store.db(), identity)?;
            announce(shared);
        }
    }
    Ok(())
}

async fn observe(shared: &Shared, agent: &Agent, mut routines: Vec<Value>) -> Result<(), String> {
    let seen = agents::seen(&shared.store.db(), &agent.id)?;
    if seen.routines != routines
        && let Some(thread) = at_rest(&shared.store, &shared.agents, &agent.id, &agent.thread)?
    {
        let now = routines_of(&thread).await?;
        if thread.exists().await?
            && at_rest(&shared.store, &shared.agents, &agent.id, &agent.thread)?.is_some()
        {
            absorb(shared, agent, |seen| seen.routines.clone_from(&now))?;
            routines = now;
        }
    }
    crate::util::lock(&shared.agents.listed).insert(agent.id.clone(), routines);
    Ok(())
}

pub(super) fn last_known(
    shared: &Shared,
    db: &rusqlite::Connection,
    agent: &Agent,
) -> Result<Vec<Value>, String> {
    let mut known = agents::seen(db, &agent.id)?.routines;
    known.extend(shared.agents.listed(&agent.id).unwrap_or_default());
    Ok(known)
}

pub(super) async fn observe_missing(shared: &Shared, list: &Value, id: &str) -> Result<(), String> {
    let agents = agents::list(&shared.store.db(), &shared.home)?;
    for agent in agents.iter().filter(|agent| agent.previous.is_none()) {
        let known = last_known(shared, &shared.store.db(), agent)?;
        if known.iter().any(|task| task["id"] == id)
            && crate::host::thread_exists(&shared.host.client, &agent.thread).await?
        {
            observe(shared, agent, bound(list, &agent.thread)).await?;
        }
    }
    Ok(())
}

fn at_rest(
    store: &Store,
    watchers: &Watchers,
    agent: &str,
    thread: &str,
) -> Result<Option<Thread>, String> {
    let Some(followed) = watchers.followed(agent, thread) else {
        return Ok(None);
    };
    let noticed = agents::noticed(&store.db(), agent, thread)?;
    let rests = followed.idle() && noticed.is_some_and(|noticed| last_turn(&followed) <= noticed);
    Ok(rests.then_some(followed))
}

pub(super) async fn reviewed(shared: &Shared, agent: &Agent) -> Result<bool, String> {
    let pending = !agents::unreverted(&shared.store.db(), &agent.id)?.is_empty();
    if arrival::open(&shared.store.db(), &agent.id)? {
        return Ok(true);
    }
    let thread = match existing(shared, &agent.root, &agent.thread).await {
        Ok(Some(thread)) => thread,
        Ok(None) => return Ok(take_back_without_thread(shared, agent).is_ok()),
        Err(_) if pending => return Ok(false),
        Err(error) => return Err(error),
    };
    Ok(!pending && !unreviewed_run(shared, agent, &thread)?)
}

fn unreviewed_run(shared: &Shared, agent: &Agent, thread: &Thread) -> Result<bool, String> {
    let noticed = agents::noticed(&shared.store.db(), &agent.id, thread.id())?;
    let noticed = noticed.flatten().unwrap_or_default();
    let mut turns = thread.turns().into_iter();
    Ok(turns.any(|turn| turn.number > noticed && thread.started_by_routine(turn.number)))
}

fn take_back_without_thread(shared: &Shared, agent: &Agent) -> Result<(), String> {
    let pending = agents::unreverted(&shared.store.db(), &agent.id)?;
    let unreviewed = match shared.agents.followed(&agent.id, &agent.thread) {
        Some(thread) => unreviewed_run(shared, agent, &thread)?,
        None => true,
    };
    if pending.is_empty() && !unreviewed {
        return Ok(());
    }
    let mut seen = agents::seen(&shared.store.db(), &agent.id)?;
    let listed = shared.agents.listed(&agent.id);
    let last = Snapshot {
        instructions: agents::instructions(agent)?,
        routines: rollback::last_known(&seen.routines, listed.as_deref(), &pending)?,
        fresh: false,
    };
    let mut review = rollback::review(agent, &seen, &last, &pending, unreviewed, None)?;
    rollback::cap(&mut review.held, &pending, agent.permissions)?;
    let held: Vec<Found> = review.held.iter().map(rollback::undoing).collect();
    if !held.is_empty() {
        let mut db = shared.store.db();
        let tx = db.transaction().map_err(crate::database::failed)?;
        rollback::keep_record(&tx, agent, &mut review.held)?;
        for change in review.beside {
            agents::record(&tx, &agent.id, &agent.thread, None, false, change)?;
        }
        let instructions = std::mem::take(&mut seen.instructions);
        seen = baseline(seen, &held);
        seen.instructions = instructions;
        agents::set_seen(&tx, &agent.id, &seen)?;
        agents::set_unreverted(&tx, &agent.id, &review.held)?;
        tx.commit().map_err(crate::database::failed)?;
    }
    if held
        .iter()
        .any(|(kind, ..)| *kind == AgentChangeKind::Instructions)
    {
        agents::write_instructions(agent, &seen.instructions)?;
    }
    if let Some(listed) = crate::util::lock(&shared.agents.listed).get_mut(&agent.id) {
        let last = Snapshot {
            routines: std::mem::take(listed),
            ..Default::default()
        };
        *listed = baseline(last, &held).routines;
    }
    agents::set_unreverted(&shared.store.db(), &agent.id, &[])?;
    announce(shared);
    Ok(())
}

pub(super) fn bound(list: &Value, thread: &str) -> Vec<Value> {
    crate::thread::details::bound(list, thread)
        .map(agents::remembered_routine)
        .collect()
}

async fn routines_of(thread: &Thread) -> Result<Vec<Value>, String> {
    Ok(bound(&thread.task_list().await?, thread.id()))
}

pub(super) async fn change_automation(
    shared: &Shared,
    thread: &Thread,
    call: &ThreadCall,
    (id, key, value): (String, &str, Value),
    liquid: bool,
) -> Result<Value, String> {
    let active = !matches!(
        call,
        ThreadCall::SetAutomationEnabled { enabled: false, .. }
    );
    let allowed = liquid::allowed(&shared.store, liquid, active);
    let forward = thread.change_automation(call, &allowed);
    let agent = || agents::of_thread(&shared.store.db(), &shared.home, thread.id());
    let Some(woken) = agent()? else {
        return forward.await;
    };
    let starts = matches!(call, ThreadCall::SetAutomationEnabled { enabled: true, .. });
    if starts {
        elsewhere::hear(shared, Some(&woken)).await?;
    }
    let _serial = shared.agents.serial.lock().await;
    if starts && let Some(agent) = agent()? {
        may_run(shared, &agent).await?;
    }
    let answer = forward.await?;
    if let ThreadCall::SetAutomationEnabled { id, created_at, .. } = call {
        routines::decided(&shared.store.db(), (id, created_at))?;
    }
    if let Some(agent) = agent()? {
        let fields = Map::from_iter([(key.to_owned(), value)]);
        absorb_task(shared, &agent, &id, &Changed::Fields(fields))?;
        announce(shared);
    }
    Ok(answer)
}

pub(super) async fn run_automation(
    shared: &Shared,
    thread: &Thread,
    created: (&str, &str),
    liquid: bool,
) -> Result<(), String> {
    let agent = agents::of_thread(&shared.store.db(), &shared.home, thread.id())?;
    elsewhere::hear(shared, agent.as_ref()).await?;
    let _serial = shared.agents.serial.lock().await;
    let list = shared.host.scheduled_tasks().await?;
    let allowed = liquid::allowed(&shared.store, liquid, true);
    let task = scheduled_tasks::created(&list, created, &json!(thread.id()), &allowed)?;
    if let Some(agent) = woken(shared, task)? {
        may_run(shared, &agent).await?;
    }
    sets::before_run(shared, task).await?;
    scheduled_tasks::run_now(&shared.host.client, task, &allowed).await
}

fn woken(shared: &Shared, task: &Value) -> Result<Option<Agent>, String> {
    match task["threadId"].as_str() {
        Some(thread) => agents::of_thread(&shared.store.db(), &shared.home, thread),
        None => Ok(None),
    }
}

fn set_on_agent(agent: &Agent) -> String {
    format!(
        "This task wakes the persistent agent {}, whose project, model, permissions and \
         workspace it uses. Change them on the agent.",
        agent.name
    )
}

pub(crate) async fn saved_earlier(
    client: &crate::t3::Client,
    id: Option<&str>,
) -> Result<Option<Value>, String> {
    let Some(id) = id else { return Ok(None) };
    let list = crate::thread::details::checked_task_list(client).await?;
    Ok(crate::host::each(&list["tasks"])
        .find(|task| task["id"] == id)
        .cloned())
}

pub(super) async fn add_task(
    shared: &Shared,
    task: &NewTask,
    liquid: bool,
) -> Result<Value, String> {
    let _serial = shared.agents.serial.lock().await;
    if liquid {
        liquid::check_new(shared, task.id.as_deref(), task.setup.permissions)?;
    }
    if let Some(earlier) = saved_earlier(&shared.host.client, task.id.as_deref()).await? {
        if liquid {
            liquid::require(&shared.store, &earlier, false)?;
        }
        if let Some(agent) = woken(shared, &earlier)? {
            return Err(set_on_agent(&agent));
        }
        scheduled_tasks::check_replay(&earlier, &task.to_t3())?;
        return to(shared.host.added_task(&earlier).await?);
    }
    if !liquid {
        return to(shared.host.add_task(task).await?);
    }
    let saved = scheduled_tasks::create(&shared.host.client, task.to_t3()).await?;
    liquid::record(
        &shared.store.db(),
        &saved,
        &json!({
            "id": task.id, "runtimeMode": task.setup.permissions.mode(), "threadId": null,
        }),
    )?;
    to(shared.host.added_task(&saved).await?)
}

pub(super) async fn change_task(
    shared: &Shared,
    identity: (&str, &str),
    change: TaskChange,
    liquid: bool,
) -> Result<Value, String> {
    let starts = matches!(change, TaskChange::Enabled(true) | TaskChange::RunNow);
    if starts {
        let list = shared.host.scheduled_tasks().await?;
        let agent = woken(shared, scheduled_tasks::same(&list, identity)?)?;
        elsewhere::hear(shared, agent.as_ref()).await?;
    }
    let _serial = shared.agents.serial.lock().await;
    let mut list = shared.host.scheduled_tasks().await?;
    let task = scheduled_tasks::same(&list, identity)?;
    let bound = task["threadId"].clone();
    let active = !matches!(change, TaskChange::Enabled(false) | TaskChange::Delete);
    let allowed = liquid::allowed(&shared.store, liquid, active);
    if liquid {
        liquid::check_change(shared, task, &change)?;
        if active && let Some(thread) = task["threadId"].as_str() {
            liquid::profile(shared, thread)?;
        }
    }
    let agent = woken(shared, task)?;
    if let Some(agent) = &agent {
        if change.sets_up() {
            return Err(set_on_agent(agent));
        }
        staying(shared, &agent.id).await?;
        if starts {
            may_run(shared, agent).await?;
        }
        list = shared.host.scheduled_tasks().await?;
    }
    let task = scheduled_tasks::created(&list, identity, &bound, &allowed)?;
    if matches!(change, TaskChange::RunNow) {
        sets::before_run(shared, task).await?;
    }
    let decided = matches!(change, TaskChange::Enabled(_));
    let (changed, webhook) = scheduled_tasks::change(&shared.host, task, change, &allowed).await?;
    if decided {
        routines::decided(&shared.store.db(), identity)?;
    }
    if let Some(agent) = agent {
        absorb_task(shared, &agent, identity.0, &changed)?;
        announce(shared);
    }
    to(webhook)
}

pub(super) fn absorb_enabled(
    shared: &Shared,
    agent: &Agent,
    id: &str,
    on: bool,
) -> Result<(), String> {
    let fields = Map::from_iter([("enabled".to_owned(), json!(on))]);
    absorb_task(shared, agent, id, &Changed::Fields(fields))
}

fn absorb_task(shared: &Shared, agent: &Agent, id: &str, changed: &Changed) -> Result<(), String> {
    absorb_routines(shared, agent, |routines| changed.absorb(id, routines))
}

fn left_here(shared: &Shared, call: &AgentsCall, liquid: bool) -> Result<Option<Value>, String> {
    let (AgentsCall::Changes(id) | AgentsCall::Undo { name: id, .. }) = call else {
        return Ok(None);
    };
    let db = shared.store.db();
    if !agents::has_left(&db, id)? {
        return Ok(None);
    }
    if let AgentsCall::Undo { change, .. } = call {
        let found = agents::change(&db, id, *change)?;
        if found.undone {
            return Err("This change is already undone.".to_owned());
        }
        if !found.held || (liquid && !liquid::outside(&db, &found)?) {
            return Err("The agent moved to another host; change it there.".to_owned());
        }
        close(&db, &found, liquid)?;
        announce(shared);
        return to(()).map(Some);
    }
    let mut changes = agents::changes(&db, id)?;
    if liquid {
        changes = liquid::shown(&db, changes)?;
        changes.retain(|change| change.outside_liquid);
    }
    to(changes).map(Some)
}

pub(super) async fn call(
    shared: &Arc<Shared>,
    call: AgentsCall,
    liquid: bool,
) -> Result<Value, String> {
    if let AgentsCall::Mentions(thread) = call {
        return mentions(shared, &thread).await;
    }
    if let AgentsCall::StartRoutines { name, .. }
    | AgentsCall::GoOnWithout { name, .. }
    | AgentsCall::Undo { name, .. }
    | AgentsCall::Apply { name, .. } = &call
    {
        let agent = agents::get(&shared.store.db(), &shared.home, name)?;
        elsewhere::hear(shared, agent.as_ref()).await?;
    }
    let _serial = shared.agents.serial.lock().await;
    if let Some(answer) = left_here(shared, &call, liquid)? {
        return Ok(answer);
    }
    if liquid {
        match &call {
            AgentsCall::Create(new) if new.permissions != Permissions::FullAccess => {
                return Err(liquid::UNSUPPORTED.into());
            }
            AgentsCall::Update {
                permissions: Some(_),
                ..
            } => return Err(liquid::UNSUPPORTED.into()),
            AgentsCall::AddRoutine { name, .. }
            | AgentsCall::Mention { name, .. }
            | AgentsCall::Apply { name, .. }
            | AgentsCall::Undo { name, .. }
            | AgentsCall::Update { name, .. } => {
                let agent = named(shared, name)?;
                let closes = match &call {
                    AgentsCall::Undo { change, .. } => {
                        agents::change(&shared.store.db(), &agent.id, *change)?.held
                    }
                    _ => false,
                };
                if !closes {
                    liquid::profile(shared, &agent.thread)?;
                }
                if let AgentsCall::Update { model: Some(_), .. } = &call {
                    let scoped = liquid::managed(&shared.store, &agent.id)?;
                    let tasks = shared.host.scheduled_tasks().await?;
                    for thread in [Some(&agent.thread), agent.previous.as_ref()]
                        .into_iter()
                        .flatten()
                    {
                        for task in crate::thread::details::bound(&tasks, thread) {
                            if !scoped || routines::is_liquids(&shared.store.db(), task)? {
                                liquid::require(&shared.store, task, true)?;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    match call {
        AgentsCall::List => {
            let mut listed = agents::list(&shared.store.db(), &shared.home)?;
            let mut tasks = shared.host.scheduled_tasks().await?;
            if liquid {
                tasks = liquid::owned_list(shared, &tasks)?;
            }
            for agent in &mut listed {
                agent.threads = agents::threads(&shared.store.db(), &agent.id)?;
                agent.elsewhere = elsewhere::standing(shared, agent)?;
                agent.next_run_ms = crate::thread::details::automations(&tasks, &agent.thread)
                    .iter()
                    .filter(|routine| routine.enabled)
                    .filter_map(|routine| routine.next_run_ms)
                    .min();
            }
            to(listed)
        }
        AgentsCall::Create(new) => {
            configured(shared, &new.model).await?;
            let project = shared.host.project(Path::new(&new.root)).await?;
            let (_starting, thread, left) =
                sets::placed(shared, &project, new.thread.as_deref(), None).await?;
            let earlier = sets::earlier(shared, &thread, left.as_ref()).await?;
            let mut agent = {
                let mut db = shared.store.db();
                let tx = db.transaction().map_err(crate::database::failed)?;
                let agent = agents::create(&tx, &shared.home, &new, &thread)?;
                if liquid {
                    tx.run("INSERT INTO liquid_agent (agent) VALUES (?1)", [&agent.id])?;
                }
                tx.commit().map_err(crate::database::failed)?;
                agent
            };
            let mut tried = None;
            let opened = match assign(shared, &agent, &new.set) {
                Ok(binding) => {
                    tried = binding;
                    open_agent(shared, &project, &agent, left).await.map(|_| ())
                }
                Err(error) => Err(error),
            };
            if let Err(error) = opened {
                let _ = agents::remove(&shared.store.db(), &agent.id);
                sets::unlaunched(shared, &project, &agent.thread, tried.as_ref(), earlier).await;
                if let Some(folder) = agent.memory.parent() {
                    let _ = std::fs::remove_dir_all(folder);
                }
                return Err(error);
            }
            shared.agents.start(shared, &agent.id);
            announce(shared);
            agent.set = named(shared, &agent.id)?.set;
            to(agent)
        }
        AgentsCall::Remove(name) => remove_agent(shared, &name, liquid).await,
        AgentsCall::Routines(name) => {
            let agent = named(shared, &name)?;
            if liquid {
                let tasks = liquid::owned_list(shared, &shared.host.scheduled_tasks().await?)?;
                return to(crate::thread::details::automations(&tasks, &agent.thread));
            }
            match existing(shared, &agent.root, &agent.thread).await? {
                Some(thread) => to(thread.automations().await?.current()),
                None => to(Vec::<crate::Automation>::new()),
            }
        }
        AgentsCall::AddRoutine { name, routine } => {
            let agent = staying(shared, &name).await?;
            let thread = current(shared, &agent).await?;
            let request = thread.new_routine(&agent, &routine);
            if liquid {
                liquid::check_new(shared, routine.id.as_deref(), agent.permissions)?;
            }
            if let Some(earlier) = saved_earlier(&shared.host.client, routine.id.as_deref()).await?
            {
                if liquid {
                    liquid::require(&shared.store, &earlier, false)?;
                }
                if earlier["threadId"] != thread.id() {
                    return Err("Another scheduled task has this id.".to_owned());
                }
                scheduled_tasks::check_replay(&earlier, &request)?;
                return to(shared.host.added_task(&earlier).await?);
            }
            agent.permissions.check_existing(thread.permissions())?;
            let saved = scheduled_tasks::create(&thread.client, request.clone()).await?;
            if liquid {
                liquid::record(&shared.store.db(), &saved, &request)?;
            }
            announce(shared);
            routines::made(&shared.store.db(), &saved)?;
            let added = shared.host.added_task(&saved).await?;
            let task = routines_of(&thread)
                .await?
                .into_iter()
                .find(|task| task["id"] == added.id.as_str());
            absorb_routines(shared, &agent, |routines| {
                routines.retain(|routine| routine["id"] != added.id.as_str());
                routines.extend(task.clone());
            })?;
            announce(shared);
            to(added)
        }
        AgentsCall::PrepareRoutine(_)
        | AgentsCall::RequestRoutine { .. }
        | AgentsCall::RoutineStanding(_)
        | AgentsCall::WithdrawRoutine(_)
        | AgentsCall::LeaveRoutine(_)
            if !liquid =>
        {
            Err("Only Liquid asks for routines this way.".to_owned())
        }
        AgentsCall::PrepareRoutine(id) => to(requested::prepare(shared, &id).await?),
        AgentsCall::RequestRoutine { thread, routine } => {
            to(request_routine(shared, &thread, &routine).await?)
        }
        AgentsCall::RoutineStanding(id) => to(requested::standing(shared, &id, Close::No).await?),
        AgentsCall::WithdrawRoutine(id) => {
            to(requested::standing(shared, &id, Close::IfAbsent).await?)
        }
        AgentsCall::LeaveRoutine(id) => to(requested::standing(shared, &id, Close::AsItIs).await?),
        AgentsCall::RemoveRoutine {
            name,
            id,
            created_at,
        } => {
            let identity = (id.as_str(), created_at.as_str());
            if liquid {
                let list = shared.host.scheduled_tasks().await?;
                liquid::require(
                    &shared.store,
                    scheduled_tasks::same(&list, identity)?,
                    false,
                )?;
            }
            let agent = staying(shared, &name).await?;
            let thread = existing(shared, &agent.root, &agent.thread)
                .await?
                .ok_or(scheduled_tasks::TASK_CHANGED)?;
            remove_routine(&thread, identity, liquid.then_some(&shared.store)).await?;
            absorb_task(shared, &agent, &id, &Changed::Removed)?;
            announce(shared);
            to(())
        }
        AgentsCall::Update {
            name,
            rename,
            icon,
            model,
            permissions,
            set,
        } => {
            update_agent(
                shared,
                &name,
                rename,
                icon,
                (model, permissions),
                set,
                liquid,
            )
            .await
        }
        AgentsCall::Instructions(name) => to(agents::instructions(&named(shared, &name)?)?),
        AgentsCall::SetInstructions { name, text } => {
            let agent = staying(shared, &name).await?;
            set_instructions(shared, &agent, &text).await?;
            to(())
        }
        AgentsCall::Changes(name) => {
            let agent = named(shared, &name)?;
            let changes = placed_changes(shared, &agent, liquid).await?;
            to(if liquid {
                liquid::shown(&shared.store.db(), changes)?
            } else {
                changes
            })
        }
        AgentsCall::Undo { name, change } => {
            let agent = staying(shared, &name).await?;
            let undone = undo(shared, &agent, change, liquid).await;
            announce(shared);
            undone?;
            to(())
        }
        AgentsCall::Apply { name, change } => {
            let agent = staying(shared, &name).await?;
            let applied = apply(shared, &agent, change, liquid).await;
            announce(shared);
            applied?;
            to(())
        }
        AgentsCall::ArrivedRoutines { name, outside } => {
            to(arrived::routines(shared, &named(shared, &name)?, outside, liquid).await?)
        }
        AgentsCall::StartRoutines { name, routines } => {
            let agent = staying(shared, &name).await?;
            may_run(shared, &agent).await?;
            if liquid {
                liquid::profile(shared, &agent.thread)?;
            }
            let started = arrived::start(shared, &agent, &routines, liquid).await;
            announce(shared);
            started?;
            to(())
        }
        AgentsCall::GoOnWithout { name, job } => {
            if !liquid {
                return Err("Only a person in Liquid says that a host is gone.".to_owned());
            }
            let agent = staying(shared, &name).await?;
            let settled = elsewhere::go_on_without(shared, &agent, &job);
            announce(shared);
            settled?;
            to(())
        }
        AgentsCall::ConfirmRoutines {
            name,
            routines,
            outside,
        } => {
            if !liquid {
                return Err("Only Liquid confirms what it manages.".to_owned());
            }
            let agent = staying(shared, &name).await?;
            arrived::confirm(shared, &agent, &routines, outside).await?;
            announce(shared);
            to(())
        }
        AgentsCall::Mention {
            name,
            root,
            thread,
            text,
        } => send_mention(shared, &name, &root, &thread, &text).await,
        AgentsCall::Mentions(thread) => mentions(shared, &thread).await,
    }
}

async fn request_routine(
    shared: &Shared,
    asking: &str,
    routine: &crate::NewRoutine,
) -> Result<crate::RoutineStanding, String> {
    let id = routine.id.as_deref().ok_or(liquid::FOREIGN)?;
    let prepared = crate::util::lock(&shared.agents.prepared).remove(id);
    if routine.schedule.kind == crate::ScheduleKind::Webhook {
        return Err("A requested routine runs at set times. It cannot have a webhook.".into());
    }
    let elsewhere = "This thread is not the current thread of a persistent agent.";
    let agents = agents::list(&shared.store.db(), &shared.home)?;
    let agent = agents.iter().find(|agent| agent.thread == asking);
    let agent = staying(shared, &agent.ok_or(elsewhere)?.id).await?;
    let thread = existing(shared, &agent.root, asking)
        .await?
        .ok_or(elsewhere)?;
    liquid::check_new(shared, Some(id), agent.permissions)?;
    agent.permissions.check_existing(thread.permissions())?;
    let request = thread.new_routine(&agent, routine);
    requested::begin(shared, id, &agent.id, asking, prepared).await?;
    let saved = scheduled_tasks::create(&thread.client, request.clone()).await?;
    requested::created(&shared.store.db(), id, &saved, &request)?;
    announce(shared);
    let task = routines_of(&thread)
        .await?
        .into_iter()
        .find(|task| task["id"] == id);
    absorb_routines(shared, &agent, |routines| {
        routines.retain(|routine| routine["id"] != id);
        routines.extend(task.clone());
    })?;
    announce(shared);
    requested::standing(shared, id, Close::No).await
}

pub(crate) async fn remove_routine(
    thread: &Thread,
    identity: (&str, &str),
    liquid: Option<&Store>,
) -> Result<(), String> {
    let list = thread.task_list().await?;
    let allowed = |task: &Value| match liquid {
        Some(store) => liquid::require(store, task, false),
        None => Ok(()),
    };
    scheduled_tasks::created(&list, identity, &json!(thread.id()), &allowed)?;
    thread.remove_routine(identity.0).await
}

pub(crate) async fn remove_routines(
    store: &Store,
    agent: &Agent,
    thread: &Thread,
    liquid: bool,
) -> Result<(), String> {
    let list = thread.task_list().await?;
    let tasks = crate::host::each(&list["tasks"]).cloned().collect();
    let tasks = if liquid {
        liquid::owned(store, tasks)?
    } else {
        liquid::carried(store, agent, tasks)?
    };
    for routine in crate::thread::details::automations(&json!({"tasks": tasks}), thread.id()) {
        remove_routine(thread, (&routine.id, &routine.created_at), None).await?;
    }
    Ok(())
}

async fn remove_agent(shared: &Shared, name: &str, liquid: bool) -> Result<Value, String> {
    let agent = staying(shared, name).await?;
    for id in [Some(&agent.thread), agent.previous.as_ref()]
        .into_iter()
        .flatten()
    {
        if let Some(thread) = existing(shared, &agent.root, id).await? {
            remove_routines(&shared.store, &agent, &thread, liquid).await?;
        }
    }
    agents::remove(&shared.store.db(), &agent.id)?;
    shared.agents.stop(&agent.id);
    announce(shared);
    to(agent.memory)
}

async fn update_agent(
    shared: &Shared,
    name: &str,
    rename: Option<String>,
    icon: Option<String>,
    (model, permissions): (Option<crate::ModelChoice>, Option<crate::Permissions>),
    set: Option<SetChoice>,
    liquid: bool,
) -> Result<Value, String> {
    let agent = staying(shared, name).await?;
    if let Some(rename) = &rename {
        agents::check_title(rename)?;
    }
    if let Some(icon) = &icon {
        agents::check_icon(icon)?;
    }
    if let Some(model) = &model {
        configured(shared, model).await?;
    }
    if let Some(set) = &set {
        reassign(shared, &agent, set).await?;
    }
    let changed = rename.is_some() || icon.is_some() || model.is_some() || permissions.is_some();
    if let Some(rename) = rename {
        rename_to(shared, &agent, &rename).await?;
    }
    if let Some(icon) = icon {
        agents::set_icon(&shared.store.db(), &agent.id, &icon)?;
    }
    if model.is_some() || permissions.is_some() {
        let model = model.unwrap_or_else(|| agent.model.clone());
        let mut threads = Vec::new();
        for id in [Some(&agent.thread), agent.previous.as_ref()]
            .into_iter()
            .flatten()
        {
            threads.extend(existing(shared, &agent.root, id).await?);
        }
        retune(&shared.store, &agent, &threads, &model, permissions, liquid).await?;
        absorb_routines(shared, &agent, |routines| {
            for task in routines {
                if let Ok(Some(tuned)) = tuned(&shared.store, &agent, task, &model, permissions) {
                    *task = tuned;
                }
            }
        })?;
    }
    if changed {
        announce(shared);
    }
    to(named(shared, &agent.id)?)
}

fn assign(
    shared: &Shared,
    agent: &Agent,
    choice: &SetChoice,
) -> Result<Option<thread_sets::Binding>, String> {
    let nothing = Default::default();
    let binding = shared.store.rebind(&agent.thread, |offered, earlier| {
        Ok(offered.switched(earlier, choice, Default::default(), &nothing))
    })?;
    let set = binding.as_ref().and_then(|bound| bound.set.as_deref());
    agents::set_tools(&shared.store.db(), &agent.id, set)?;
    shared.thread_sets.wake();
    Ok(binding)
}

async fn reassign(shared: &Shared, agent: &Agent, choice: &SetChoice) -> Result<(), String> {
    if let Some(thread) = existing(shared, &agent.root, &agent.thread).await? {
        let nothing = Default::default();
        sets::switch(shared, &thread, choice, nothing, &Default::default()).await?;
    }
    assign(shared, agent, choice).map(|_| ())
}

pub(crate) async fn retune(
    store: &crate::store::Store,
    agent: &Agent,
    threads: &[Thread],
    model: &crate::ModelChoice,
    mode: Option<Permissions>,
    liquid: bool,
) -> Result<(), String> {
    let before = agent.permissions;
    let permissions = mode.unwrap_or(before);
    agents::set_model(
        &store.db(),
        &agent.id,
        &agent.model,
        before.max(permissions),
    )?;
    for thread in threads {
        if mode.is_some() && thread.permissions() != mode {
            thread.set_permissions(permissions).await.map_err(|error| {
                format!(
                    "{}'s thread {} keeps {}: {error}",
                    agent.title,
                    thread.id(),
                    before.mode()
                )
            })?;
        }
        thread.set_model(model).await.map_err(|error| {
            if mode.is_none() {
                return format!(
                    "{}'s thread {} keeps its model: {error}",
                    agent.title,
                    thread.id()
                );
            }
            format!(
                "{}'s thread {} runs {}, but keeps its model: {error}",
                agent.title,
                thread.id(),
                permissions.mode()
            )
        })?;
        retune_routines(store, agent, thread, model, mode, liquid)
            .await
            .map_err(|error| {
                if mode.is_none() {
                    return format!(
                        "{}'s routines may keep their previous model: {error}",
                        agent.title
                    );
                }
                format!(
                    "{}'s thread {} runs {}, but its routines may keep {}: {error}",
                    agent.title,
                    thread.id(),
                    permissions.mode(),
                    before.mode()
                )
            })?;
    }
    agents::set_model(&store.db(), &agent.id, model, permissions)
}

async fn retune_routines(
    store: &crate::store::Store,
    agent: &Agent,
    thread: &Thread,
    model: &crate::ModelChoice,
    permissions: Option<Permissions>,
    liquid: bool,
) -> Result<(), String> {
    let list = thread.task_list().await?;
    if liquid {
        for task in liquid::routines(store, agent, &list, thread.id())? {
            liquid::require(store, &task, true)?;
        }
    }
    let mut changed = Vec::new();
    for task in bound(&list, thread.id()) {
        if tuned(store, agent, &task, model, permissions)?.is_some() {
            changed.push(task);
        }
    }
    for task in &changed {
        let tune = |live: Value| {
            if liquid {
                liquid::require(store, &live, true)?;
            }
            tuned(store, agent, &live, model, permissions)
        };
        thread.save_routine(task, thread.id(), tune).await?;
    }
    Ok(())
}

fn tuned(
    store: &Store,
    agent: &Agent,
    task: &Value,
    model: &crate::ModelChoice,
    permissions: Option<Permissions>,
) -> Result<Option<Value>, String> {
    let mut tuned = task.clone();
    if !liquid::carried(store, agent, vec![task.clone()])?.is_empty() {
        tuned["modelSelection"] = model.to_t3();
        if let Some(mode) = permissions {
            tuned["runtimeMode"] = json!(mode.mode());
        }
        return Ok(Some(tuned));
    }
    match permissions {
        Some(mode) if mode < agent.permissions && routine_mode(task)? > mode => {
            tuned["runtimeMode"] = json!(mode.mode());
            Ok(Some(tuned))
        }
        _ => Ok(None),
    }
}

async fn send_mention(
    shared: &Shared,
    name: &str,
    root: &str,
    thread: &str,
    text: &str,
) -> Result<Value, String> {
    let agent = named(shared, name)?;
    let target = current(shared, &agent).await?;
    let source = shared
        .host
        .project(Path::new(root))
        .await?
        .open(thread)
        .await?;
    let message = crate::t3::fresh_id("msg");
    let (reference, record) = thread_reference::entry(&ThreadReference {
        environment: shared.host.environment_id().await?,
        thread: thread.to_owned(),
        title: source.title(),
    });
    let context = json!({"version": 1, "records": [record]});
    let sent = format!("Mentioned in {reference}: {text}");
    sets::before_turn(shared, target.id()).await?;
    target.post_with_context(&message, &sent, context).await?;
    let agent = named(shared, &agent.id)?;
    agents::add_mention(&shared.store.db(), &agent, thread, &message, text)?;
    to(message)
}

async fn mentions(shared: &Shared, source: &str) -> Result<Value, String> {
    let mut mentions = agents::mentions(&shared.store.db(), source)?;
    let mut threads: HashMap<String, Option<Thread>> = HashMap::new();
    for mention in &mut mentions {
        if !threads.contains_key(&mention.thread) {
            let opened = match shared.agents.followed(&mention.agent, &mention.thread) {
                Some(thread) => Some(thread),
                None => existing(shared, &mention.root, &mention.thread).await?,
            };
            threads.insert(mention.thread.clone(), opened);
        }
        if let Some(Some(agent)) = threads.get(&mention.thread)
            && let Some((ended, text)) = agent.reply_to(&mention.message)
        {
            mention.answered = ended;
            mention.answer = text;
        }
    }
    to(mentions)
}

fn named(shared: &Shared, name: &str) -> Result<Agent, String> {
    agents::get(&shared.store.db(), &shared.home, name)?
        .ok_or_else(|| format!("No agent is named {name}."))
}

async fn staying(shared: &Shared, name: &str) -> Result<Agent, String> {
    let agent = named(shared, name)?;
    match existing(shared, &agent.root, &agent.thread).await? {
        Some(thread) => stays(shared, &agent, thread.snapshot().handoff.as_ref())?,
        None => settled_here(shared, &agent)?,
    }
    Ok(agent)
}

fn settled_here(shared: &Shared, agent: &Agent) -> Result<(), String> {
    not_leaving(shared, agent)?;
    match sent_from(shared, agent)? {
        Some(sent) if matches!(shared.agents.heard(&sent.job), None | Some(Ok(true))) => {
            Err(unheard(agent))
        }
        _ => Ok(()),
    }
}

pub(super) fn unheard(agent: &Agent) -> String {
    format!(
        "{} waits to hear whether its move to another host arrived.",
        agent.title
    )
}

fn not_leaving(shared: &Shared, agent: &Agent) -> Result<(), String> {
    match shared.agents.followed(&agent.id, &agent.thread) {
        Some(deleted) => match deleted.snapshot().handoff {
            Some(departed @ Handoff::Departed { .. }) => stays(shared, agent, Some(&departed)),
            _ => Ok(()),
        },
        None if crate::util::lock(&shared.agents.retrying).contains(&agent.thread) => {
            Err(format!("{} is moving to another host.", agent.title))
        }
        None => Ok(()),
    }
}

fn sent_from(shared: &Shared, agent: &Agent) -> Result<Option<Sent>, String> {
    let sent = agents::sent(&shared.store.db(), &agent.id)?;
    Ok(sent.filter(|sent| sent.thread == agent.thread))
}

async fn may_run(shared: &Shared, agent: &Agent) -> Result<(), String> {
    let thread = existing(shared, &agent.root, &agent.thread).await?;
    not_moving(agent, thread.and_then(|thread| thread.snapshot().handoff))?;
    elsewhere::not_elsewhere(shared, agent)
}

pub(super) fn not_moving(agent: &Agent, handoff: Option<Handoff>) -> Result<(), String> {
    match handoff {
        Some(Handoff::Departed { label, .. }) => Err(format!(
            "The thread of {} is on {label} now, so its routines cannot run here.",
            agent.title
        )),
        Some(Handoff::Pending { label, .. } | Handoff::Departing { label, .. }) => Err(format!(
            "{} is moving to {label}, so its routines cannot run here.",
            agent.title
        )),
        Some(Handoff::Failed { .. }) | None => Ok(()),
    }
}

async fn arrived_unheard(shared: &Shared, id: &str) -> Result<bool, String> {
    let get = || agents::get(&shared.store.db(), &shared.home, id);
    let Some(agent) = get()? else {
        return Ok(false);
    };
    let Some(sent) = sent_from(shared, &agent)? else {
        return Ok(false);
    };
    if not_leaving(shared, &agent).is_err()
        || crate::host::thread_exists(&shared.host.client, &agent.thread).await?
    {
        return Ok(false);
    }
    let answer = elsewhere::ask(shared, &sent).await;
    let _serial = shared.agents.serial.lock().await;
    let same = |now: &Agent| now.thread == agent.thread;
    if !get()?.as_ref().is_some_and(same) || sent_from(shared, &agent)?.as_ref() != Some(&sent) {
        return Ok(false);
    }
    match answer {
        Ok(true) => left(shared, &agent).await.map(|()| true),
        Ok(false) => {
            agents::set_mark(&shared.store.db(), id, agents::Mark::Sent, None).map(|()| false)
        }
        Err(error) => {
            eprintln!(
                "meta: whether the agent {} arrived on the other host is not known, so what was \
                 sent there returns paused: {error}",
                agent.name
            );
            shared.agents.hears(&sent.job, Err(error));
            Ok(false)
        }
    }
}

pub(super) async fn left(shared: &Shared, agent: &Agent) -> Result<(), String> {
    let mut threads = agents::threads(&shared.store.db(), &agent.id)?;
    let ids: Vec<_> = threads.iter().map(String::as_str).collect();
    let there = crate::host::existing_threads(&shared.host.client, &ids).await?;
    threads.retain(|thread| !there.contains(thread));
    {
        let db = shared.store.db();
        let mut notices = Vec::new();
        for change in agents::changes(&db, &agent.id)? {
            if liquid::outside(&db, &change)? {
                notices.push(change.id);
            }
        }
        agents::leave(&db, agent, &notices, &threads)?;
    }
    shared.agents.stop(&agent.id);
    announce(shared);
    sets::forget(shared, &agent.thread)
}

fn stays(shared: &Shared, agent: &Agent, handoff: Option<&Handoff>) -> Result<(), String> {
    let failed = if crate::util::lock(&shared.agents.retrying).contains(&agent.thread) {
        None
    } else {
        crate::unfinished_moves::failed_move(&shared.store.db(), &agent.thread)?
    };
    match super::carry::moving(handoff, failed) {
        Some(host) => Err(format!(
            "{} is moving to {host}; change it there once the move is done.",
            agent.title
        )),
        None => Ok(()),
    }
}

async fn configured(shared: &Shared, model: &crate::ModelChoice) -> Result<(), String> {
    let known = shared.host.providers().await?.iter().any(|provider| {
        provider.instance == model.instance
            && provider.models.iter().any(|known| known.id == model.model)
    });
    if known {
        Ok(())
    } else {
        Err(format!(
            "The host does not configure the model {} of {}.",
            model.model, model.instance
        ))
    }
}

fn absorb(
    shared: &Shared,
    agent: &Agent,
    change: impl FnOnce(&mut Snapshot),
) -> Result<(), String> {
    let mut seen = agents::seen(&shared.store.db(), &agent.id)?;
    if seen.fresh {
        return Ok(());
    }
    change(&mut seen);
    agents::set_seen(&shared.store.db(), &agent.id, &seen)
}

fn absorb_routines(
    shared: &Shared,
    agent: &Agent,
    change: impl Fn(&mut Vec<Value>),
) -> Result<(), String> {
    absorb(shared, agent, |seen| change(&mut seen.routines))?;
    if let Some(listed) = crate::util::lock(&shared.agents.listed).get_mut(&agent.id) {
        change(listed);
    }
    Ok(())
}

async fn rename_to(shared: &Shared, agent: &Agent, name: &str) -> Result<(), String> {
    agents::rename(&shared.store.db(), &agent.id, name)?;
    let text = agents::with_heading(&agents::instructions(agent)?, name);
    agents::write_instructions(agent, &text)?;
    absorb(shared, agent, |seen| {
        seen.instructions = agents::with_heading(&seen.instructions, name);
    })?;
    if let Some(thread) = existing(shared, &agent.root, &agent.thread).await? {
        thread.set_title(name).await?;
    }
    Ok(())
}

async fn set_instructions(shared: &Shared, agent: &Agent, text: &str) -> Result<(), String> {
    if let Some(name) = agents::heading(text)
        && name != agent.title
    {
        agents::rename(&shared.store.db(), &agent.id, name)?;
        if let Some(thread) = existing(shared, &agent.root, &agent.thread).await? {
            thread.set_title(name).await?;
        }
    }
    agents::write_instructions(agent, text)?;
    absorb(shared, agent, |seen| seen.instructions = text.to_owned())?;
    announce(shared);
    Ok(())
}

async fn placed_changes(
    shared: &Shared,
    agent: &Agent,
    liquid: bool,
) -> Result<Vec<crate::AgentChange>, String> {
    let mut changes = agents::changes(&shared.store.db(), &agent.id)?;
    let mut earlier: Vec<_> = changes
        .iter()
        .filter(|change| change.held && change.thread != agent.thread)
        .map(|change| change.thread.clone())
        .collect();
    earlier.sort();
    earlier.dedup();
    let ids: Vec<_> = earlier.iter().map(String::as_str).collect();
    let there = crate::host::existing_threads(&shared.host.client, &ids).await?;
    let seen = agents::seen(&shared.store.db(), &agent.id)?;
    let pending = agents::unreverted(&shared.store.db(), &agent.id)?;
    let allowed = !liquid || liquid::profile(shared, &agent.thread).is_ok();
    for change in changes.iter_mut().filter(|change| change.held) {
        if change.thread != agent.thread && !there.contains(&change.thread) {
            change.shown_in.clone_from(&agent.thread);
        }
        change.applies = allowed
            && !change.undone
            && blocked(agent, &pending, change)?.is_none()
            && still_applies(shared, agent, &seen, change)?
            && (!liquid || liquid::check_edit(shared, change).is_ok());
    }
    Ok(changes)
}

fn blocked(
    agent: &Agent,
    pending: &[agents::Unreverted],
    change: &crate::AgentChange,
) -> Result<Option<&'static str>, String> {
    if pending.iter().any(|undo| undo.recorded == Some(change.id)) {
        return Ok(Some("This change is still being undone."));
    }
    let after = routine_text(change.kind, &change.after)?;
    let mode = after.as_ref().map(routine_mode).transpose()?;
    Ok(mode
        .is_some_and(|mode| mode > agent.permissions)
        .then_some(BEYOND))
}

fn still_applies(
    shared: &Shared,
    agent: &Agent,
    seen: &Snapshot,
    change: &crate::AgentChange,
) -> Result<bool, String> {
    let before = routine_text(change.kind, &change.before)?;
    let after = routine_text(change.kind, &change.after)?;
    Ok(match (before, after) {
        (None, None) => still(agent, change)?,
        (None, Some(after)) => {
            agents::routine_identity(&after).is_some()
                && !seen.routines.iter().any(|task| task["id"] == after["id"])
                && (change.thread == agent.thread
                    || !liquid::carried(&shared.store, agent, vec![after])?.is_empty())
        }
        (Some(before), after) => {
            let before = routines::before_move(&shared.store.db(), &before)?;
            agents::routine_identity(&before).is_some()
                && after.is_none_or(|after| replaces(&before, &after))
                && seen
                    .routines
                    .iter()
                    .map(|task| routines::before_move(&shared.store.db(), task))
                    .collect::<Result<Vec<_>, _>>()?
                    .iter()
                    .any(|task| agents::same_routine(&before, task))
        }
    })
}

fn replaces(live: &Value, target: &Value) -> bool {
    agents::routine_identity(target) == agents::routine_identity(live)
        && target["gateScript"] == live["gateScript"]
}

async fn undo(shared: &Shared, agent: &Agent, id: i64, liquid: bool) -> Result<(), String> {
    let mut change = agents::change(&shared.store.db(), &agent.id, id)?;
    if change.undone {
        return Err("This change is already undone.".to_owned());
    }
    if !change.held {
        if liquid {
            liquid::check_edit(shared, &change)?;
        }
        if change.kind == AgentChangeKind::Name && change.before.is_none() {
            return Err("An agent's first name changes with Rename.".to_owned());
        }
        restore(
            shared,
            agent,
            None,
            id,
            change.kind,
            &change.after,
            &mut change.before,
        )
        .await?;
    }
    close(&shared.store.db(), &change, liquid)
}

fn close(
    db: &rusqlite::Connection,
    change: &crate::AgentChange,
    liquid: bool,
) -> Result<(), String> {
    use crate::AgentChangeOutcome::{Discarded, Dismissed};
    let outcome = match change.held {
        false => None,
        true if liquid && liquid::outside(db, change)? => Some(Dismissed),
        true => Some(Discarded),
    };
    agents::mark_undone(db, change.id, outcome)
}

async fn apply(shared: &Shared, agent: &Agent, id: i64, liquid: bool) -> Result<(), String> {
    let mut change = agents::change(&shared.store.db(), &agent.id, id)?;
    if !change.held || change.undone {
        return Err("This change does not wait for approval.".to_owned());
    }
    if liquid {
        liquid::check_edit(shared, &change)?;
    }
    let pending = agents::unreverted(&shared.store.db(), &agent.id)?;
    if let Some(reason) = blocked(agent, &pending, &change)? {
        return Err(reason.to_owned());
    }
    if !still(agent, &change)? {
        return Err(
            "The agent's configuration changed since this change was held; it was not applied. \
             Discard it, or ask the agent for it again."
                .to_owned(),
        );
    }
    restore(
        shared,
        agent,
        None,
        id,
        change.kind,
        &change.before,
        &mut change.after,
    )
    .await?;
    agents::mark_applied(&shared.store.db(), id)
}

fn still(agent: &Agent, change: &crate::AgentChange) -> Result<bool, String> {
    Ok(match change.kind {
        AgentChangeKind::Name => {
            let instructions = agents::instructions(agent)?;
            let current = agents::heading(&instructions);
            change.before.as_deref() == current || change.after.as_deref() == current
        }
        AgentChangeKind::Instructions => {
            agents::instructions(agent)? == change.before.clone().unwrap_or_default()
        }
        AgentChangeKind::RoutineAdded
        | AgentChangeKind::RoutineRemoved
        | AgentChangeKind::RoutineChanged => true,
    })
}

pub(super) fn routine_mode(task: &Value) -> Result<Permissions, String> {
    task["runtimeMode"]
        .as_str()
        .and_then(Permissions::from_mode)
        .ok_or_else(|| "Unknown routine permissions.".into())
}

const ELSEWHERE: &str = "This task belongs to an earlier thread and is not made again in another.";
const BEYOND: &str = "Restoring this routine would exceed its current access.";
const STALE_ROUTINE: &str = "The routine changed since this change was recorded.";
const DELETED: &str = "The thread was deleted before this change was taken back.";

async fn restore_routine(
    shared: &Shared,
    agent: &Agent,
    reviewed: Option<&Thread>,
    change: i64,
    from: Option<&Value>,
    to: Option<&Value>,
) -> Result<Option<Value>, String> {
    let original = from.or(to).ok_or("Missing routine.")?;
    let (id, _) = agents::routine_identity(original).ok_or(STALE_ROUTINE)?;
    let thread = match reviewed {
        Some(thread) if thread.exists().await? => thread.clone(),
        Some(_) => return Err(DELETED.into()),
        None => current(shared, agent).await?,
    };
    let live = saved_earlier(&shared.host.client, Some(id)).await?;
    let owned = routines::is_liquids(&shared.store.db(), original)?;
    let before = match &live {
        Some(task) => routines::before_move(&shared.store.db(), task)?,
        None => Value::Null,
    };
    let waits = live
        .as_ref()
        .is_some_and(|task| task["enabled"] != before["enabled"]);
    let ran = from.is_some_and(|from| from["enabled"] == true);
    let from = match from {
        Some(from) => Some(routines::before_move(&shared.store.db(), from)?),
        None => None,
    };
    match (&from, &live) {
        (Some(expected), Some(task))
            if task["threadId"] == thread.id()
                && agents::same_routine(expected, &before)
                && to.is_none_or(|target| replaces(task, target)) => {}
        (None, None) => {
            let recorded = agents::change(&shared.store.db(), &agent.id, change)?;
            let ended_with_its_thread = recorded.turn.is_none() && !recorded.held;
            if (recorded.thread != thread.id() || ended_with_its_thread)
                && liquid::carried(&shared.store, agent, vec![original.clone()])?.is_empty()
            {
                return Err(ELSEWHERE.into());
            }
        }
        _ => return Err(STALE_ROUTINE.into()),
    }
    let Some(to) = to else {
        thread.remove_routine(id).await?;
        return Ok(None);
    };
    let requested = routine_mode(to)?;
    let held = thread.permissions().ok_or("Unknown thread permissions.")?;
    if requested > agent.permissions
        || requested > held
        || live
            .as_ref()
            .map(routine_mode)
            .transpose()?
            .is_some_and(|held| requested > held)
    {
        return Err(BEYOND.into());
    }
    let mut to = to.clone();
    if waits {
        if ran && to["enabled"] != true {
            routines::decided(
                &shared.store.db(),
                (id, original["createdAt"].as_str().unwrap_or_default()),
            )?;
        }
        to["enabled"] = json!(false);
    } else if reviewed.is_none()
        && to["enabled"] == true
        && live.as_ref().is_none_or(|live| live["enabled"] != true)
    {
        may_run(shared, agent).await?;
    }
    save_restored(
        &shared.store,
        &thread,
        &to,
        live.as_ref(),
        owned,
        |db, saved| {
            if from.is_none() {
                agents::recreated(db, &agent.id, change, saved)?;
            }
            Ok(())
        },
    )
    .await
    .map(Some)
}

async fn save_restored(
    store: &Store,
    thread: &Thread,
    target: &Value,
    live: Option<&Value>,
    owned: bool,
    publish: impl FnOnce(&rusqlite::Connection, &Value) -> Result<(), String>,
) -> Result<Value, String> {
    let existing = live.is_some();
    let request = match live {
        Some(live) => thread.bind_existing(target, live),
        None => thread.bind_recreated(target),
    };
    let saved = thread.store_routine(&request).await?;
    let (id, _) = agents::routine_identity(&saved).ok_or(STALE_ROUTINE)?;
    let created = match existing {
        true => &target["createdAt"],
        false => &saved["updatedAt"],
    };
    if target["id"] != id || saved["createdAt"] != *created {
        return Err(STALE_ROUTINE.into());
    }
    if owned && existing && !routines::is_liquids(&store.db(), &saved)? {
        return Err(liquid::FOREIGN.into());
    }
    let copy = agents::remembered_routine(&saved);
    let mut db = store.db();
    let tx = db.transaction().map_err(crate::database::failed)?;
    if !existing {
        routines::replaced(&tx, target, &saved)?;
        if owned {
            liquid::record(&tx, &saved, &request)?;
        }
    }
    publish(&tx, &copy)?;
    tx.commit().map_err(crate::database::failed)?;
    Ok(copy)
}

async fn restore(
    shared: &Shared,
    agent: &Agent,
    reviewed: Option<&Thread>,
    change: i64,
    kind: AgentChangeKind,
    from: &Option<String>,
    to: &mut Option<String>,
) -> Result<(), String> {
    match kind {
        AgentChangeKind::Name => {
            if let Some(name) = to {
                rename_to(shared, agent, name).await?;
            }
        }
        AgentChangeKind::Instructions => {
            set_instructions(shared, agent, to.as_deref().unwrap_or_default()).await?;
        }
        AgentChangeKind::RoutineAdded
        | AgentChangeKind::RoutineRemoved
        | AgentChangeKind::RoutineChanged => {
            let (from, target) = (routine_json(from)?, routine_json(to)?);
            let saved = restore_routine(
                shared,
                agent,
                reviewed,
                change,
                from.as_ref(),
                target.as_ref(),
            )
            .await?;
            if from.is_none()
                && let Some(task) = &saved
            {
                *to = Some(task.to_string());
            }
            let gone = from.as_ref().map(|task| task["id"].clone());
            let replaced = target.as_ref().map(|task| task["id"].clone());
            absorb_routines(shared, agent, |routines| {
                routines.retain(|task| {
                    Some(&task["id"]) != gone.as_ref()
                        && Some(&task["id"]) != replaced.as_ref()
                        && saved.as_ref().is_none_or(|saved| task["id"] != saved["id"])
                });
                routines.extend(saved.clone());
            })?;
        }
    }
    Ok(())
}

pub(super) fn announce(shared: &Shared) {
    let _ = shared.announced.send(());
}

async fn existing(shared: &Shared, root: &str, id: &str) -> Result<Option<Thread>, String> {
    let project = shared.host.project(Path::new(root)).await?;
    if project.is_listed(id).await? {
        Ok(Some(project.open(id).await?))
    } else {
        Ok(None)
    }
}

async fn current(shared: &Shared, agent: &Agent) -> Result<Thread, String> {
    let agent = &named(shared, &agent.id)?;
    let project = shared.host.project(Path::new(&agent.root)).await?;
    let left = match existing(shared, &agent.root, &agent.thread).await? {
        Some(thread) if !thread.unused() => {
            return settled(shared, &project, agent, thread).await;
        }
        left => left,
    };
    let (agent, started) = match open_agent(shared, &project, agent, left).await {
        Err(error) if crate::t3::thread_id_taken(&error, &agent.thread) => {
            let next = after_deletion(shared, &project, agent, error).await?;
            let started = open_agent(shared, &project, &next, None).await?;
            (next, started)
        }
        started => (agent.clone(), started?),
    };
    let thread = started
        .ok_or_else(|| format!("{}'s thread started and is followed later.", agent.title))?;
    settled(shared, &project, &agent, thread).await
}

async fn after_deletion(
    shared: &Shared,
    project: &crate::Project,
    agent: &Agent,
    taken: String,
) -> Result<Agent, String> {
    if crate::host::thread_exists(&shared.host.client, &agent.thread).await? {
        return Err(taken);
    }
    settled_here(shared, agent)?;
    take_back_without_thread(shared, agent)?;
    let previous = match &agent.previous {
        Some(previous) if project.is_listed(previous).await? => previous,
        _ => &agent.thread,
    };
    advance(shared, &agent.id, &agent.thread, previous)?;
    super::carry::leave_behind(shared, &agent.thread)?;
    named(shared, &agent.id)
}

fn advance(shared: &Shared, agent: &str, thread: &str, previous: &str) -> Result<(), String> {
    let next = crate::t3::fresh_id("thread");
    thread_sets::copy(&shared.store.db(), thread, &next)?;
    agents::advance(&shared.store.db(), agent, &next, previous)?;
    announce(shared);
    Ok(())
}

async fn settled(
    shared: &Shared,
    project: &crate::Project,
    agent: &Agent,
    thread: Thread,
) -> Result<Thread, String> {
    if let Some(previous) = &agent.previous {
        let replaced = agents::replaced(&shared.store.db(), agent)?;
        if project.is_listed(previous).await? {
            let old = project.open(previous).await?;
            let mut staying = routines_of(&old).await?;
            let moving = liquid::carried(&shared.store, agent, staying.clone())?;
            for task in &moving {
                let as_it_is = |live| Ok(Some(live));
                thread.save_routine(task, previous, as_it_is).await?;
            }
            staying.retain(|task| !moving.contains(task));
            absorb(shared, agent, |seen| {
                seen.routines
                    .retain(|task| !staying.iter().any(|there| there["id"] == task["id"]));
            })?;
        }
        if let Some(replaced) = &replaced
            && !project.is_listed(replaced).await?
        {
            return_routines(&shared.store, &shared.agents, agent, replaced, &thread).await?;
            announce(shared);
            let left = crate::host::delete_without_project(&shared.host.client, replaced).await;
            if let Err(error) = left {
                eprintln!("meta: T3 keeps thread {replaced} of a deleted project: {error}");
            }
        }
        agents::settle(&shared.store.db(), &agent.id)?;
        announce(shared);
    }
    if arrival::open(&shared.store.db(), &agent.id)? {
        introduce(shared, agent, &thread).await?;
    }
    Ok(thread)
}

pub(crate) async fn return_routines(
    store: &Store,
    watchers: &Watchers,
    agent: &Agent,
    deleted: &str,
    thread: &Thread,
) -> Result<(), String> {
    let list = thread.task_list().await?;
    let live = |task: &Value| crate::host::each(&list["tasks"]).find(|t| t["id"] == task["id"]);
    let place = |task: &Value| live(task).and_then(|there| there["threadId"].as_str());
    let state = |task: &Value| (task["threadId"].clone(), agents::observed_routine(task));
    let mut seen = agents::seen(&store.db(), &agent.id)?;
    let unlike = |task: &Value| {
        agents::routine_identity(task) != live(task).and_then(agents::routine_identity)
    };
    let unknown = seen
        .routines
        .iter()
        .filter(|task| place(task) == Some(thread.id()) && unlike(task));
    if let Some(task) = liquid::carried(store, agent, unknown.cloned().collect())?.first() {
        return Err(format!(
            "T3 did not confirm the routine {} in the new thread of {}. Check that task in T3 Code \
             before you delete it; then the routine returns as recorded.",
            task["title"], agent.title
        ));
    }
    let earlier = agents::threads(&store.db(), &agent.id)?;
    let there = liquid::routines(store, agent, &list, deleted)?;
    let mut left = left_behind(store, watchers, agent, deleted, there, &seen)?;
    let tasks = left.iter().map(|(task, _)| task.clone()).collect();
    let carried = liquid::carried(store, agent, tasks)?;
    left.retain(|(task, _)| carried.contains(task));
    let returning: Vec<_> = left
        .into_iter()
        .filter(|(task, _)| match place(task) {
            Some(at) => at != thread.id() && earlier.iter().any(|earlier| earlier == at),
            None => agents::can_return(task, crate::store::now_ms()),
        })
        .collect();
    for (task, paused) in &returning {
        let current = live(task);
        let identity = agents::routine_identity(task).ok_or(STALE_ROUTINE)?;
        if current.is_some_and(|live| agents::routine_identity(live) != Some(identity)) {
            return Err(STALE_ROUTINE.into());
        }
        let now = thread.task_list().await?;
        let now = crate::host::each(&now["tasks"]).find(|t| t["id"] == task["id"]);
        if now.map(state) != current.map(state) {
            return Err(STALE_ROUTINE.into());
        }
        let owned = routines::is_liquids(&store.db(), task)?;
        save_restored(store, thread, task, now, owned, |db, saved| {
            let prior = seen.routines.iter_mut().find(|t| t["id"] == saved["id"]);
            let change = match prior {
                Some(prior) => {
                    if agents::routine_identity(prior) == Some(identity) {
                        prior["createdAt"] = saved["createdAt"].clone();
                    } else if *paused {
                        prior.clone_from(saved);
                        prior["enabled"] = json!(true);
                    }
                    let change = agents::routine_change(Some(prior), saved);
                    prior.clone_from(saved);
                    change
                }
                None => {
                    seen.routines.push(saved.clone());
                    agents::routine_change(None, saved)
                }
            };
            if let Some(change) = change {
                agents::record(db, &agent.id, thread.id(), None, false, change)?;
            }
            agents::set_seen(db, &agent.id, &seen)
        })
        .await?;
    }
    let mut next = seen.clone();
    next.routines.retain(|task| {
        place(task) == Some(thread.id()) || returning.iter().any(|(t, _)| t["id"] == task["id"])
    });
    if next.routines != seen.routines {
        let mut db = store.db();
        let tx = db.transaction().map_err(crate::database::failed)?;
        for change in agents::differences(&seen, &next) {
            agents::record(&tx, &agent.id, thread.id(), None, false, change)?;
        }
        agents::set_seen(&tx, &agent.id, &next)?;
        tx.commit().map_err(crate::database::failed)?;
    }
    Ok(())
}

pub(super) fn left_behind(
    store: &Store,
    watchers: &Watchers,
    agent: &Agent,
    deleted: &str,
    there: Vec<Value>,
    seen: &Snapshot,
) -> Result<Vec<(Value, bool)>, String> {
    Ok(if there.is_empty() {
        agents::last_state(seen, watchers.listed(&agent.id).as_ref())
    } else if at_rest(store, watchers, &agent.id, deleted)?.is_some() {
        there.into_iter().map(|task| (task, false)).collect()
    } else {
        agents::last_state(seen, Some(&there))
    })
}

pub(crate) async fn apply_arrival_ceiling(
    thread: &Thread,
    ceiling: Permissions,
) -> Result<(), String> {
    let held = thread.permissions();
    ceiling.check_existing(held)?;
    if held.is_none_or(|held| held < ceiling) {
        return Err("The receiving thread does not allow this agent's permissions.".into());
    }
    if held != Some(ceiling) {
        thread.set_permissions(ceiling).await?;
    }
    Ok(())
}

async fn introduce(shared: &Shared, agent: &Agent, thread: &Thread) -> Result<(), String> {
    apply_arrival_ceiling(thread, agent.permissions).await?;
    let message = agents::message_id(&agent.id, agent.generation);
    let opening = agents::opening(agent, &agents::instructions(agent)?, None);
    sets::before_turn(shared, thread.id()).await?;
    thread.send_once(&message, &opening, false).await?;
    arrival::end(&shared.store.db(), &agent.id)
}

async fn open_agent(
    shared: &Shared,
    project: &crate::Project,
    agent: &Agent,
    left: Option<Thread>,
) -> Result<Option<Thread>, String> {
    if agent.permissions != Permissions::FullAccess && liquid::managed(&shared.store, &agent.id)? {
        return Err(liquid::UNSUPPORTED.into());
    }
    let handoff = match &agent.previous {
        Some(previous) if project.is_listed(previous).await? => {
            let old = project.open(previous).await?;
            agent.permissions.check_existing(old.permissions())?;
            let whole = old.snapshot_through(&crate::Reach::Start).await?;
            Some(handoff::render(&old.branch(), &whole.transcript))
        }
        _ => None,
    };
    let start = StartThread {
        text: agents::opening(agent, &agents::instructions(agent)?, handoff.as_deref()),
        model: agent.model.clone(),
        workspace: Workspace::Checkout,
        permissions: agent.permissions,
        message_id: Some(agents::message_id(&agent.id, agent.generation)),
        thread: None,
        device_calls: false,
        title: Some(agent.title.clone()),
        set: SetChoice::Default,
        changes: Default::default(),
        outgoing: Default::default(),
    };
    let using = project.client.using(&start.model.instance).await?;
    let (threads, store) = (&shared.thread_sets, &shared.store);
    threads
        .begin(store, project, using, &agent.thread, left, start)
        .await?;
    match project.open_started(&agent.thread).await {
        Ok(thread) => {
            sets::note_begun(shared, &thread, &agent.thread).await;
            Ok(Some(thread))
        }
        Err(error) => {
            eprintln!("meta: {error}");
            Ok(None)
        }
    }
}

async fn notice(
    shared: &Shared,
    agent: &Agent,
    thread: &Thread,
    turn: Option<u64>,
) -> Result<(), String> {
    let now = snapshot(agent, thread).await?;
    if !thread.exists().await? {
        return Ok(());
    }
    let mut seen = agents::seen(&shared.store.db(), &agent.id)?;
    if seen.fresh {
        agents::set_seen(&shared.store.db(), &agent.id, &now)?;
        return agents::note(&shared.store.db(), &agent.id, thread.id(), turn);
    }
    if at_rest(&shared.store, &shared.agents, &agent.id, thread.id())?.is_some() {
        seen.routines.clone_from(&now.routines);
    } else {
        seen.routines.retain(|task| {
            !agents::expired(task, crate::store::now_ms())
                || now.routines.iter().any(|now| now["id"] == task["id"])
        });
    }
    let pending = agents::unreverted(&shared.store.db(), &agent.id)?;
    let routine = turn.is_none_or(|turn| thread.started_by_routine(turn));
    let mut review = rollback::review(agent, &seen, &now, &pending, routine, turn)?;
    let ceiling = thread
        .permissions()
        .map(|held| held.min(agent.permissions))
        .ok_or("Unknown thread permissions.");
    let mut failures = Vec::new();
    let mut held = Vec::new();
    if !review.held.is_empty() {
        rollback::cap(&mut review.held, &pending, ceiling?)?;
        let taken = rollback::persist(shared, agent, &mut review.held);
        if let Err(error) = taken {
            announce(shared);
            return Err(error);
        }
        let mut order: Vec<_> = review.held.iter().rev().collect();
        order.sort_by_key(|pending| pending.change.0 != AgentChangeKind::Instructions);
        for pending in order {
            let (kind, mut target, after) = rollback::undoing(pending);
            let id = pending.recorded.ok_or("Missing record.")?;
            if kind != AgentChangeKind::Name
                && let Err(error) =
                    restore(shared, agent, Some(thread), id, kind, &after, &mut target).await
            {
                failures.push(format!("Change {id}: {error}"));
            }
            held.push((kind, target, after));
        }
    }
    if !failures.is_empty() {
        announce(shared);
        return Err(failures.join(" "));
    }
    let kept: Vec<_> = review.kept.into_iter().chain(review.beside).collect();
    let changed = !held.is_empty() || !kept.is_empty();
    for change in kept {
        if let (AgentChangeKind::Name, Some(name)) = (change.0, &change.2) {
            if agents::rename(&shared.store.db(), &agent.id, name).is_err() {
                continue;
            }
            thread.set_title(name).await?;
        }
        agents::record(
            &shared.store.db(),
            &agent.id,
            thread.id(),
            turn,
            false,
            change,
        )?;
    }
    if changed {
        announce(shared);
    }
    let mut db = shared.store.db();
    let tx = db.transaction().map_err(crate::database::failed)?;
    agents::set_seen(&tx, &agent.id, &baseline(now, &held))?;
    agents::note(&tx, &agent.id, thread.id(), turn)?;
    agents::set_unreverted(&tx, &agent.id, &[])?;
    tx.commit().map_err(crate::database::failed)
}

fn baseline(mut now: Snapshot, held: &[Found]) -> Snapshot {
    let task = |text: &Option<String>| routine_json(text).ok().flatten();
    for (kind, before, after) in held {
        match kind {
            AgentChangeKind::Name => {}
            AgentChangeKind::Instructions => {
                now.instructions = before.clone().unwrap_or_default();
            }
            AgentChangeKind::RoutineAdded
            | AgentChangeKind::RoutineRemoved
            | AgentChangeKind::RoutineChanged => {
                let (before, after) = (task(before), task(after));
                now.routines.retain(|task| {
                    after.as_ref().is_none_or(|after| task["id"] != after["id"])
                        && before
                            .as_ref()
                            .is_none_or(|before| task["id"] != before["id"])
                });
                now.routines.extend(before);
            }
        }
    }
    now
}

pub(crate) fn routine_text(
    kind: AgentChangeKind,
    text: &Option<String>,
) -> Result<Option<Value>, String> {
    match kind {
        AgentChangeKind::Name | AgentChangeKind::Instructions => Ok(None),
        _ => routine_json(text),
    }
}

pub(super) fn routine_json(text: &Option<String>) -> Result<Option<Value>, String> {
    text.as_deref()
        .map(|text| serde_json::from_str(text).map_err(|e| e.to_string()))
        .transpose()
}

async fn snapshot(agent: &Agent, thread: &Thread) -> Result<Snapshot, String> {
    Ok(Snapshot {
        instructions: agents::instructions(agent)?,
        routines: routines_of(thread).await?,
        fresh: false,
    })
}

async fn watch(shared: Arc<Shared>, id: String) {
    let mut stopping = shared.stopping.clone();
    loop {
        let outcome = tokio::select! {
            outcome = follow(&shared, &id) => outcome,
            _ = stopping.wait_for(|stop| *stop) => return,
        };
        match outcome {
            Ok(()) => return,
            Err(error) => eprintln!("meta: agent {id} waits to go on: {error}"),
        }
        tokio::select! {
            () = tokio::time::sleep(RETRY) => {}
            _ = stopping.wait_for(|stop| *stop) => return,
        }
    }
}

pub(crate) struct Over {
    pub(crate) ended: Option<u64>,
    full: bool,
    lost: bool,
}

pub(crate) async fn until_over(
    thread: &Thread,
    mut events: crate::backlog::Receiver<crate::ThreadEvent>,
) -> Over {
    let mut over = Over {
        ended: None,
        full: filled(thread),
        lost: false,
    };
    let gone = thread.gone();
    tokio::pin!(gone);
    while !over.full && over.ended.is_none() && !thread.deleted() {
        let event = tokio::select! {
            event = events.recv() => event,
            () = &mut gone => {
                over.lost = true;
                break;
            }
        };
        let Some(event) = event else {
            break;
        };
        match event.event {
            AgentEvent::TurnCompleted { turn, .. } | AgentEvent::TurnAborted { turn, .. } => {
                over.ended = Some(turn.0);
            }
            AgentEvent::ModelRequestCompleted { .. } => over.full = filled(thread),
            _ => {}
        }
    }
    over
}

async fn follow(shared: &Shared, id: &str) -> Result<(), String> {
    loop {
        if arrived_unheard(shared, id).await? {
            return Ok(());
        }
        let thread = {
            let _serial = shared.agents.serial.lock().await;
            let Some(agent) = agents::get(&shared.store.db(), &shared.home, id)? else {
                return Ok(());
            };
            current(shared, &agent).await?
        };
        crate::util::lock(&shared.agents.followed).insert(id.to_owned(), thread.clone());
        let (_, events) = thread.subscribe();
        if thread.idle() {
            let _serial = shared.agents.serial.lock().await;
            let agent = agents::get(&shared.store.db(), &shared.home, id)?;
            if let Some(agent) = agent.filter(|agent| agent.thread == thread.id()) {
                notice(shared, &agent, &thread, last_turn(&thread)).await?;
            }
        }
        let Over {
            ended,
            mut full,
            lost,
        } = until_over(&thread, events).await;
        if lost || thread.deleted() {
            continue;
        }
        if let Some(turn) = ended {
            let _serial = shared.agents.serial.lock().await;
            let agent = agents::get(&shared.store.db(), &shared.home, id)?;
            if let Some(agent) = agent.filter(|agent| agent.thread == thread.id()) {
                notice(shared, &agent, &thread, Some(turn)).await?;
            }
            full = filled(&thread);
        }
        if full {
            let _serial = shared.agents.serial.lock().await;
            let agent = agents::get(&shared.store.db(), &shared.home, id)?;
            if let Some(agent) = agent.filter(|agent| agent.thread == thread.id()) {
                if ended.is_none() {
                    notice(shared, &agent, &thread, last_turn(&thread)).await?;
                }
                agent.permissions.check_existing(thread.permissions())?;
                advance(shared, id, thread.id(), thread.id())?;
            }
        } else if ended.is_none() && thread.ended() {
            return Err("its thread stopped updating".to_owned());
        }
    }
}

fn last_turn(thread: &Thread) -> Option<u64> {
    thread
        .turns()
        .iter()
        .filter(|turn| !matches!(turn.status, TurnStatus::Queued | TurnStatus::Running))
        .map(|turn| turn.number)
        .max()
}

fn filled(thread: &Thread) -> bool {
    thread.idle() && agents::full(thread.context())
}

pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| format!("The agent's memory could not be moved: {error}"))?
}
