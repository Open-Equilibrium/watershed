use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::task::JoinHandle;

use super::{Shared, sets, to};
use crate::agents::{self, Agent, AgentChangeKind, Sent, Snapshot};
use crate::api::{AgentsCall, ThreadCall};
use crate::handoff::Handoff;
use crate::host::scheduled_tasks::{self, Changed};
use crate::thread::TurnStatus;
use crate::{
    AgentEvent, NewTask, Permissions, SetChoice, StartThread, TaskChange, Thread, ThreadReference,
    Workspace, arrival, handoff, thread_reference, thread_sets,
};

pub(super) const RETRY: Duration = Duration::from_secs(10);

type Found = (AgentChangeKind, Option<String>, Option<String>);

#[derive(Default)]
pub(super) struct Watchers {
    tasks: std::sync::Mutex<HashMap<String, JoinHandle<()>>>,
    unreverted: std::sync::Mutex<HashMap<String, Vec<Found>>>,
    followed: std::sync::Mutex<HashMap<String, Thread>>,
    listed: std::sync::Mutex<HashMap<String, Vec<Value>>>,
    unreachable: std::sync::Mutex<HashSet<String>>,
    pub(super) retrying: std::sync::Mutex<HashSet<String>>,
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

    fn listed(&self, agent: &str) -> Option<Vec<Value>> {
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
        let known = agents::list(&shared.store.db(), &shared.home)?;
        let empty: Vec<&str> = known
            .iter()
            .filter(|agent| {
                let last = shared.agents.listed(&agent.id);
                bound(&list, &agent.thread).is_empty() && last.is_none_or(|last| !last.is_empty())
            })
            .map(|agent| agent.thread.as_str())
            .collect();
        let there = crate::host::existing_threads(client, &empty).await?;
        let _serial = shared.agents.serial.lock().await;
        let agents = agents::list(&shared.store.db(), &shared.home)?;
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
            if !routines.is_empty() || there.contains(&agent.thread) {
                observe(shared, &agent, routines).await?;
            }
        }
    }
    Err("T3 closed the list of routines".to_owned())
}

async fn observe(shared: &Shared, agent: &Agent, mut routines: Vec<Value>) -> Result<(), String> {
    let seen = agents::seen(&shared.store.db(), &agent.id)?;
    if seen.routines != routines
        && let Some(thread) = at_rest(shared, &agent.id, &agent.thread)?
    {
        let now = thread.routine_tasks().await?;
        if thread.exists().await? && at_rest(shared, &agent.id, &agent.thread)?.is_some() {
            absorb(shared, agent, |seen| seen.routines.clone_from(&now))?;
            routines = now;
        }
    }
    crate::util::lock(&shared.agents.listed).insert(agent.id.clone(), routines);
    Ok(())
}

fn at_rest(shared: &Shared, agent: &str, thread: &str) -> Result<Option<Thread>, String> {
    let Some(followed) = shared.agents.followed(agent, thread) else {
        return Ok(None);
    };
    let noticed = agents::noticed(&shared.store.db(), agent, thread)?;
    let rests = followed.idle() && noticed.is_some_and(|noticed| last_turn(&followed) <= noticed);
    Ok(rests.then_some(followed))
}

pub(super) fn bound(list: &Value, thread: &str) -> Vec<Value> {
    crate::thread::details::bound(list, thread)
        .map(agents::routine_copy)
        .collect()
}

pub(super) async fn change_automation(
    shared: &Shared,
    thread: &Thread,
    call: &ThreadCall,
    (id, key, value): (String, &str, Value),
) -> Result<Value, String> {
    let agent = || agents::of_thread(&shared.store.db(), &shared.home, thread.id());
    if agent()?.is_none() {
        return thread.forward(call).await;
    }
    let _serial = shared.agents.serial.lock().await;
    let answer = thread.forward(call).await?;
    if let Some(agent) = agent()? {
        let fields = Map::from_iter([(key.to_owned(), value)]);
        absorb_task(shared, &agent, &id, &Changed::Fields(fields))?;
    }
    Ok(answer)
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

async fn saved_earlier(shared: &Shared, id: Option<&str>) -> Result<Option<Value>, String> {
    let Some(id) = id else { return Ok(None) };
    Ok(scheduled_tasks::find(&shared.host.scheduled_tasks().await?, id).ok())
}

pub(super) async fn add_task(shared: &Shared, task: &NewTask) -> Result<Value, String> {
    let _serial = shared.agents.serial.lock().await;
    if let Some(earlier) = saved_earlier(shared, task.id.as_deref()).await?
        && let Some(agent) = woken(shared, &earlier)?
    {
        return Err(set_on_agent(&agent));
    }
    to(shared.host.add_task(task).await?)
}

pub(super) async fn change_task(
    shared: &Shared,
    id: &str,
    change: TaskChange,
) -> Result<Value, String> {
    let _serial = shared.agents.serial.lock().await;
    let task = scheduled_tasks::find(&shared.host.scheduled_tasks().await?, id)?;
    let agent = woken(shared, &task)?;
    if let Some(agent) = &agent {
        if change.sets_up() {
            return Err(set_on_agent(agent));
        }
        staying(shared, &agent.id).await?;
    }
    if matches!(change, TaskChange::RunNow) {
        sets::before_run(shared, &task).await?;
    }
    let (changed, webhook) = scheduled_tasks::change(&shared.host, &task, change).await?;
    if let Some(agent) = agent {
        absorb_task(shared, &agent, id, &changed)?;
        announce(shared);
    }
    to(webhook)
}

fn absorb_task(shared: &Shared, agent: &Agent, id: &str, changed: &Changed) -> Result<(), String> {
    absorb_routines(shared, agent, |routines| changed.absorb(id, routines))
}

pub(super) async fn call(shared: &Arc<Shared>, call: AgentsCall) -> Result<Value, String> {
    if let AgentsCall::Mentions(thread) = call {
        return mentions(shared, &thread).await;
    }
    let _serial = shared.agents.serial.lock().await;
    match call {
        AgentsCall::List => {
            let mut listed = agents::list(&shared.store.db(), &shared.home)?;
            let tasks = shared.host.scheduled_tasks().await?;
            for agent in &mut listed {
                agent.threads = agents::threads(&shared.store.db(), &agent.id)?;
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
            let mut agent = agents::create(&shared.store.db(), &shared.home, &new, &thread)?;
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
        AgentsCall::Remove(name) => remove_agent(shared, &name).await,
        AgentsCall::Routines(name) => {
            let agent = named(shared, &name)?;
            match existing(shared, &agent.root, &agent.thread).await? {
                Some(thread) => to(thread.automations().await?.current()),
                None => to(Vec::<crate::Automation>::new()),
            }
        }
        AgentsCall::AddRoutine { name, routine } => {
            let agent = staying(shared, &name).await?;
            let thread = current(shared, &agent).await?;
            if let Some(earlier) = saved_earlier(shared, routine.id.as_deref()).await?
                && earlier["threadId"] != thread.id()
            {
                return Err("Another scheduled task has this id.".to_owned());
            }
            let saved = thread.add_routine(&agent, &routine).await?;
            let added = shared.host.added_task(&saved).await?;
            let task = thread
                .routine_tasks()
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
        AgentsCall::RemoveRoutine { name, id } => {
            let agent = staying(shared, &name).await?;
            let thread = existing(shared, &agent.root, &agent.thread)
                .await?
                .ok_or_else(|| format!("Agent {name} has no routine {id}."))?;
            if !thread
                .automations()
                .await?
                .current()
                .iter()
                .any(|routine| routine.id == id)
            {
                return Err(format!("Agent {name} has no routine {id}."));
            }
            thread.remove_routine(&id).await?;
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
        } => update_agent(shared, &name, rename, icon, model, permissions, set).await,
        AgentsCall::Instructions(name) => to(agents::instructions(&named(shared, &name)?)?),
        AgentsCall::SetInstructions { name, text } => {
            let agent = staying(shared, &name).await?;
            set_instructions(shared, &agent, &text).await?;
            to(())
        }
        AgentsCall::Changes(name) => {
            let agent = named(shared, &name)?;
            to(agents::changes(&shared.store.db(), &agent.id)?)
        }
        AgentsCall::Undo { name, change } => {
            let agent = staying(shared, &name).await?;
            undo(shared, &agent, change).await?;
            announce(shared);
            to(())
        }
        AgentsCall::Apply { name, change } => {
            let agent = staying(shared, &name).await?;
            apply(shared, &agent, change).await?;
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

async fn remove_agent(shared: &Shared, name: &str) -> Result<Value, String> {
    let agent = staying(shared, name).await?;
    for id in [Some(&agent.thread), agent.previous.as_ref()]
        .into_iter()
        .flatten()
    {
        if let Some(thread) = existing(shared, &agent.root, id).await? {
            for routine in thread.automations().await?.current() {
                thread.remove_routine(&routine.id).await?;
            }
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
    model: Option<crate::ModelChoice>,
    permissions: Option<crate::Permissions>,
    set: Option<SetChoice>,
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
        let permissions = permissions.unwrap_or(agent.permissions);
        let mut threads = Vec::new();
        for id in [Some(&agent.thread), agent.previous.as_ref()]
            .into_iter()
            .flatten()
        {
            threads.extend(existing(shared, &agent.root, id).await?);
        }
        retune(&shared.store, &agent, &threads, &model, permissions).await?;
        absorb_routines(shared, &agent, |routines| {
            for task in routines {
                task["modelSelection"] = model.to_t3();
                task["runtimeMode"] = json!(permissions.mode());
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
    permissions: Permissions,
) -> Result<(), String> {
    let before = agent.permissions;
    agents::set_model(
        &store.db(),
        &agent.id,
        &agent.model,
        before.max(permissions),
    )?;
    for thread in threads {
        if thread.permissions() != Some(permissions) {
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
            format!(
                "{}'s thread {} runs {}, but keeps its model: {error}",
                agent.title,
                thread.id(),
                permissions.mode()
            )
        })?;
        thread
            .retune_routines(model, permissions)
            .await
            .map_err(|error| {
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
    let asked = crate::util::lock(&shared.agents.unreachable).contains(&agent.thread);
    if !asked && sent_from(shared, agent)?.is_some() {
        return Err(format!(
            "{} waits to hear whether its move to another host arrived.",
            agent.title
        ));
    }
    Ok(())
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
    let answer = tokio::time::timeout(RETRY, super::carry::adopted(shared, &sent)).await;
    let answer = answer.unwrap_or_else(|_| Err("it did not answer in time".to_owned()));
    let _serial = shared.agents.serial.lock().await;
    let same = |now: &Agent| now.thread == agent.thread;
    if !get()?.as_ref().is_some_and(same) || sent_from(shared, &agent)?.as_ref() != Some(&sent) {
        return Ok(false);
    }
    match answer {
        Ok(true) => left(shared, &agent).map(|()| true),
        Ok(false) => {
            agents::set_mark(&shared.store.db(), id, agents::Mark::Sent, None).map(|()| false)
        }
        Err(error) => {
            eprintln!(
                "meta: whether the agent {} arrived on the other host is not known, so what was \
                 sent there returns paused: {error}",
                agent.name
            );
            crate::util::lock(&shared.agents.unreachable).insert(agent.thread);
            Ok(false)
        }
    }
}

pub(super) fn left(shared: &Shared, agent: &Agent) -> Result<(), String> {
    agents::remove(&shared.store.db(), &agent.id)?;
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

async fn undo(shared: &Shared, agent: &Agent, id: i64) -> Result<(), String> {
    let change = agents::change(&shared.store.db(), &agent.id, id)?;
    if change.undone {
        return Err("This change is already undone.".to_owned());
    }
    if !change.held {
        if change.kind == AgentChangeKind::Name && change.before.is_none() {
            return Err("An agent's first name changes with Rename.".to_owned());
        }
        restore(shared, agent, change.kind, &change.after, &change.before).await?;
    }
    agents::mark_undone(&shared.store.db(), id)
}

async fn apply(shared: &Shared, agent: &Agent, id: i64) -> Result<(), String> {
    let change = agents::change(&shared.store.db(), &agent.id, id)?;
    if !change.held || change.undone {
        return Err("This change does not wait for approval.".to_owned());
    }
    if !still(shared, agent, &change).await? {
        return Err(
            "The agent's configuration changed since this change was held; it was not applied. \
             Discard it, or ask the agent for it again."
                .to_owned(),
        );
    }
    restore(shared, agent, change.kind, &change.before, &change.after).await?;
    agents::mark_applied(&shared.store.db(), id)
}

async fn still(
    shared: &Shared,
    agent: &Agent,
    change: &crate::AgentChange,
) -> Result<bool, String> {
    let task = |text: &Option<String>| routine_json(text).ok().flatten();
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
        | AgentChangeKind::RoutineChanged => {
            let tasks = current(shared, agent).await?.routine_tasks().await?;
            match (task(&change.before), task(&change.after)) {
                (Some(before), _) => tasks
                    .iter()
                    .any(|task| task["id"] == before["id"] && agents::same_routine(task, &before)),
                (None, Some(after)) => !tasks.iter().any(|task| task["id"] == after["id"]),
                (None, None) => false,
            }
        }
    })
}

async fn restore(
    shared: &Shared,
    agent: &Agent,
    kind: AgentChangeKind,
    from: &Option<String>,
    to: &Option<String>,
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
            let (from, to) = (routine_json(from)?, routine_json(to)?);
            let thread = current(shared, agent).await?;
            let gone = from.as_ref().map(|task| task["id"].clone());
            let replaced = to.as_ref().map(|task| task["id"].clone());
            let saved = match &to {
                Some(to) => {
                    let exists = thread
                        .routine_tasks()
                        .await?
                        .iter()
                        .any(|task| task["id"] == to["id"]);
                    Some(thread.save_routine(to, exists).await?)
                }
                None => {
                    if let Some(id) = gone.as_ref().and_then(Value::as_str)
                        && thread
                            .routine_tasks()
                            .await?
                            .iter()
                            .any(|task| task["id"] == id)
                    {
                        thread.remove_routine(id).await?;
                    }
                    None
                }
            };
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
        if project.is_listed(previous).await? {
            project
                .open(previous)
                .await?
                .rebind_routines(&thread)
                .await?;
        }
        let replaced = agents::threads(&shared.store.db(), &agent.id)?;
        if let Some(replaced) = replaced.get(1)
            && !project.is_listed(replaced).await?
        {
            return_routines(shared, agent, replaced, &thread).await?;
            let left = crate::host::delete_without_project(&shared.host.client, replaced).await;
            if let Err(error) = left {
                eprintln!("meta: T3 keeps thread {replaced} of a deleted project: {error}");
            }
        }
        agents::settle(&shared.store.db(), &agent.id)?;
    }
    if arrival::open(&shared.store.db(), &agent.id)? {
        introduce(shared, agent, &thread).await?;
    }
    Ok(thread)
}

async fn return_routines(
    shared: &Shared,
    agent: &Agent,
    deleted: &str,
    thread: &Thread,
) -> Result<(), String> {
    let list = shared.host.scheduled_tasks().await?;
    let place = |task: &Value| {
        crate::host::each(&list["tasks"])
            .find(|there| there["id"] == task["id"])
            .and_then(|there| there["threadId"].as_str())
    };
    let mut seen = agents::seen(&shared.store.db(), &agent.id)?;
    let (mut settled, left) = std::mem::take(&mut seen.routines)
        .into_iter()
        .partition::<Vec<_>, _>(|task| place(task) == Some(thread.id()));
    seen.routines = left;
    let earlier = agents::threads(&shared.store.db(), &agent.id)?;
    let sent = agents::sent(&shared.store.db(), &agent.id)?;
    let elsewhere = sent.filter(|sent| sent.thread == deleted);
    let elsewhere = elsewhere.map(|sent| sent.ids).unwrap_or_default();
    let returning: Vec<Value> = left_behind(shared, agent, deleted, &list, &seen)?
        .into_iter()
        .map(|(mut task, _)| {
            if elsewhere.contains(&task["id"]) {
                task["enabled"] = json!(false);
            }
            task
        })
        .filter(|task| match place(task) {
            Some(at) => at != thread.id() && earlier.iter().any(|earlier| earlier == at),
            None => agents::can_return(task, crate::store::now_ms()),
        })
        .collect();
    let now = Snapshot {
        routines: returning.clone(),
        ..seen.clone()
    };
    let changes = agents::differences(&seen, &now);
    settled.extend(now.routines);
    seen.routines = settled;
    let changed = !changes.is_empty();
    {
        let mut db = shared.store.db();
        let tx = db.transaction().map_err(crate::database::failed)?;
        for change in changes {
            agents::record(&tx, &agent.id, thread.id(), None, false, change)?;
        }
        agents::set_seen(&tx, &agent.id, &seen)?;
        tx.commit().map_err(crate::database::failed)?;
    }
    if changed {
        announce(shared);
    }
    for task in &returning {
        let webhook = task["schedule"]["type"] == "webhook";
        thread.save_routine(task, webhook).await?;
    }
    Ok(())
}

pub(super) fn left_behind(
    shared: &Shared,
    agent: &Agent,
    deleted: &str,
    list: &Value,
    seen: &Snapshot,
) -> Result<Vec<(Value, bool)>, String> {
    let there = bound(list, deleted);
    Ok(if there.is_empty() {
        agents::last_state(seen, shared.agents.listed(&agent.id).as_ref())
    } else if at_rest(shared, &agent.id, deleted)?.is_some() {
        there.into_iter().map(|task| (task, false)).collect()
    } else {
        agents::last_state(seen, Some(&there))
    })
}

async fn introduce(shared: &Shared, agent: &Agent, thread: &Thread) -> Result<(), String> {
    let held = thread.permissions();
    if held.is_none_or(|held| held > agent.permissions) {
        thread.set_permissions(agent.permissions).await?;
    }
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
    let handoff = match &agent.previous {
        Some(previous) if project.is_listed(previous).await? => {
            let old = project.open(previous).await?;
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
    if at_rest(shared, &agent.id, thread.id())?.is_some() {
        seen.routines.clone_from(&now.routines);
    } else {
        seen.routines.retain(|task| {
            !agents::expired(task, crate::store::now_ms())
                || now.routines.iter().any(|now| now["id"] == task["id"])
        });
    }
    let routine = turn.is_none_or(|turn| thread.started_by_routine(turn));
    let pending: Vec<_> = agents::changes(&shared.store.db(), &agent.id)?
        .into_iter()
        .filter(|change| change.held && !change.undone)
        .map(|change| (change.kind, change.before, change.after))
        .collect();
    let (held, kept): (Vec<_>, Vec<_>) = agents::differences(&seen, &now)
        .into_iter()
        .filter(|(kind, _, after)| {
            *kind != AgentChangeKind::Name || after.as_deref() != Some(agent.title.as_str())
        })
        .partition(|change| {
            routine
                || crate::util::lock(&shared.agents.unreverted)
                    .get(&agent.id)
                    .is_some_and(|stuck| stuck.contains(change))
        });
    for change in &held {
        if !pending.contains(change) {
            agents::record(
                &shared.store.db(),
                &agent.id,
                thread.id(),
                turn,
                true,
                change.clone(),
            )?;
        }
    }
    let changed = !held.is_empty() || !kept.is_empty();
    crate::util::lock(&shared.agents.unreverted).insert(agent.id.clone(), held.clone());
    for (kind, before, after) in held.iter().rev() {
        if *kind != AgentChangeKind::Name {
            restore(shared, agent, *kind, after, before).await?;
        }
    }
    crate::util::lock(&shared.agents.unreverted).remove(&agent.id);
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
    agents::set_seen(&shared.store.db(), &agent.id, &baseline(now, &held))?;
    agents::note(&shared.store.db(), &agent.id, thread.id(), turn)
}

fn baseline(
    mut now: Snapshot,
    held: &[(AgentChangeKind, Option<String>, Option<String>)],
) -> Snapshot {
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

fn routine_json(text: &Option<String>) -> Result<Option<Value>, String> {
    text.as_deref()
        .map(|text| serde_json::from_str(text).map_err(|e| e.to_string()))
        .transpose()
}

async fn snapshot(agent: &Agent, thread: &Thread) -> Result<Snapshot, String> {
    Ok(Snapshot {
        instructions: agents::instructions(agent)?,
        routines: thread.routine_tasks().await?,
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
            if agents::get(&shared.store.db(), &shared.home, id)?
                .is_some_and(|agent| agent.thread == thread.id())
            {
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
