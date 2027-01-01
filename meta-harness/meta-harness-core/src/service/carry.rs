use crate::t3::answer::each;
use crate::util::lock;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::watch;

use super::agents::Watchers;
use super::{Shared, agents, elsewhere, freed, liquid, rollback, sets};
use crate::CarriedTools;
use crate::agents::{Agent, AgentCarry, CarriedChange, Sent};
use crate::handoff::Handoff;
use crate::host::scheduled_tasks;
use crate::hosts;
use crate::remote;
use crate::routines;
use crate::thread::Thread;
use crate::unfinished_moves::{self, Departed, State, UnfinishedMove};
use crate::util::Pause;

#[derive(Clone, Copy, PartialEq)]
enum Tries {
    UntilArrived,
    Once,
}

impl Tries {
    fn after(state: State) -> Self {
        match state {
            State::Failed => Self::Once,
            State::Waits | State::Done => Self::UntilArrived,
        }
    }
}

pub(super) fn onward(shared: &Arc<Shared>, thread: &str) {
    let (own, thread) = (shared.clone(), thread.to_owned());
    detach(shared, async move {
        let mut stopping = own.stopping.clone();
        let goes_on = || std::future::ready(goes_on(&own, &thread));
        retry_until_resumed(&mut stopping, agents::RETRY, goes_on).await;
    });
}

fn goes_on(shared: &Arc<Shared>, thread: &str) -> Result<(), String> {
    let departed = {
        let db = shared.store.db();
        let Some(left) = unfinished_moves::noted(&db, thread)? else {
            return Ok(());
        };
        unfinished_moves::note(&db, &left.departed, State::Waits)?;
        left.departed
    };
    follow(shared, departed, Tries::UntilArrived, true);
    Ok(())
}

fn begins(agents: &Watchers, handoff: &str, again: bool) -> bool {
    let mut begins = false;
    agents.carrying.send_if_modified(|carrying| {
        if let Some(asked) = carrying.get_mut(handoff) {
            *asked |= again;
            return again;
        }
        carrying.insert(handoff.to_owned(), false);
        begins = true;
        false
    });
    begins
}

fn ends(agents: &Watchers, handoff: &str) -> bool {
    let mut again = false;
    agents.carrying.send_if_modified(|carrying| {
        again = carrying.get_mut(handoff).is_some_and(std::mem::take);
        if !again {
            carrying.remove(handoff);
        }
        false
    });
    !again
}

async fn asked_again(agents: &Watchers, handoff: &str) {
    let mut carrying = agents.carrying.subscribe();
    let asked = carrying.wait_for(|carrying| carrying.get(handoff) == Some(&true));
    let _ = asked.await.map(drop);
    agents.carrying.send_if_modified(|carrying| {
        carrying.insert(handoff.to_owned(), false);
        false
    });
}

fn follow(shared: &Arc<Shared>, departed: Departed, tries: Tries, again: bool) {
    if !begins(&shared.agents, &departed.handoff, again) {
        return;
    }
    let own = shared.clone();
    detach(shared, async move {
        if tries == Tries::Once {
            retry_move(&own, &departed.thread).await;
            agents::announce(&own);
        }
        loop {
            if let Err(error) = carry(&own, &departed, tries).await {
                eprintln!(
                    "meta: the agent or capability set of thread {} did not move with it: {error}",
                    departed.thread
                );
            }
            if ends(&own.agents, &departed.handoff) {
                break;
            }
        }
        lock(&own.agents.retrying).remove(&departed.thread);
        agents::announce(&own);
    });
}

pub(super) fn detach<T: Send + 'static>(
    shared: &Shared,
    task: impl Future<Output = T> + Send + 'static,
) -> tokio::task::JoinHandle<T> {
    let task = tokio::spawn(task);
    let mut detached = lock(&shared.detached);
    detached.retain(|task| !task.is_finished());
    detached.push(task.abort_handle());
    task
}

pub(super) const LAST_RETRY: Duration = Duration::from_secs(300);

pub(super) async fn keep_unfinished(shared: Arc<Shared>) {
    let (mut stopping, mut restarted) = (shared.stopping.clone(), true);
    loop {
        let resume = || resume(&shared, restarted);
        retry_until_resumed(&mut stopping, agents::RETRY, resume).await;
        restarted = false;
        tokio::select! {
            () = shared.agents.left_behind.notified() => {}
            _ = stopping.wait_for(|stop| *stop) => return,
        }
    }
}

async fn resume(shared: &Arc<Shared>, restarted: bool) -> Result<(), String> {
    let mut left = unfinished_moves::all(&shared.store.db())?;
    left.retain(|left| restarted || left.state == State::Waits);
    let mut going = Vec::new();
    for left in left {
        let thread = &left.departed.thread;
        let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread)?;
        if agent.is_none() || crate::host::thread_exists(&shared.host.client, thread).await? {
            going.push(left);
        }
    }
    for left in going {
        follow(shared, left.departed, Tries::after(left.state), false);
    }
    Ok(())
}

pub(super) async fn keep_carried(shared: Arc<Shared>) {
    let waits = "the agents or capability sets of threads that moved away wait";
    freed::follow_departed(&shared.host.client, waits, |departed| {
        std::future::ready(carry_new(&shared, departed))
    })
    .await;
}

pub(super) async fn look(shared: &Arc<Shared>) -> Result<(), String> {
    let shell = crate::host::fresh_shell(&shared.host.client).await?;
    carry_new(shared, freed::departed_in(&shell))
}

fn carry_new(shared: &Arc<Shared>, departed: freed::Departed) -> Result<(), String> {
    for departed in new_among(shared, departed)? {
        follow(shared, departed, Tries::UntilArrived, false);
    }
    Ok(())
}

fn new_among(shared: &Shared, departed: freed::Departed) -> Result<Vec<Departed>, String> {
    let uses_sets = sets::offered(shared)?.sets.is_some();
    let mut db = shared.store.db();
    let tx = db.transaction().map_err(crate::database::failed)?;
    let mut new = Vec::new();
    let departed = departed.into_iter();
    for departed in departed.filter_map(|(thread, handoff)| Departed::of(&thread, handoff)) {
        let thread = &departed.thread;
        let noted = unfinished_moves::noted(&tx, thread)?.map(|left| left.state);
        let recorded = crate::thread_sets::earlier(&tx, thread)?.is_some()
            || crate::agents::of_thread(&tx, &shared.home, thread)?.is_some();
        let brings = recorded || uses_sets && noted.is_none();
        match noted {
            Some(State::Waits | State::Failed) => {}
            _ if brings => {
                if !recorded {
                    crate::thread_sets::assume(&tx, thread)?;
                }
                unfinished_moves::note(&tx, &departed, State::Waits)?;
                new.push(departed);
            }
            Some(State::Done) => {}
            None => unfinished_moves::note(&tx, &departed, State::Done)?,
        }
    }
    tx.commit().map_err(crate::database::failed)?;
    Ok(new)
}

pub(super) fn leave_behind(shared: &Shared, thread: &str) -> Result<(), String> {
    let unfinished = unfinished_moves::unfinished(&shared.store.db(), thread)?;
    if unfinished.is_none() || sets::carried(shared, thread)?.is_none() {
        return sets::forget(shared, thread);
    }
    unfinished_moves::tell(&shared.store.db(), thread, State::Waits, "")?;
    shared.agents.left_behind.notify_one();
    Ok(())
}

pub(super) async fn start(
    shared: &Shared,
    thread: &Thread,
    environment: &str,
    project: Option<&str>,
    request: Option<&str>,
    liquid: bool,
) -> Result<Handoff, String> {
    may_move(shared, thread, environment, liquid).await?;
    let agent = || crate::agents::of_thread(&shared.store.db(), &shared.home, thread.id());
    elsewhere::hear(shared, agent()?.as_ref()).await?;
    let _serial = shared.agents.serial.lock().await;
    if let Some(agent) = agent()? {
        elsewhere::not_elsewhere(shared, &agent)?;
        let paused = pause(shared, &agent, thread.id(), liquid).await;
        agents::announce(shared);
        paused?;
    }
    if !liquid {
        return thread.handoff_start(environment, project, request).await;
    }
    let scope = |handoff| unfinished_moves::scope_move(&shared.store.db(), thread.id(), handoff);
    let earlier = unfinished_moves::scope(&shared.store.db(), thread.id())?;
    scope(Some(None))?;
    let started = thread.handoff_start(environment, project, request).await;
    match &started {
        Ok(handoff) => scope(Some(Some(handoff.handoff_id())))?,
        Err(error) if remote::answer_lost(error) => {}
        Err(_) => scope(earlier.as_ref().map(Option::as_deref))?,
    }
    started
}

pub(super) fn finish(shared: &Arc<Shared>, thread: &str, liquid: bool) -> Result<(), String> {
    let noted = unfinished_moves::noted(&shared.store.db(), thread)?;
    let left = noted.ok_or("This thread is not on another agent host.")?;
    if left.state != State::Done {
        if liquid {
            unfinished_moves::scope_move(
                &shared.store.db(),
                thread,
                Some(Some(&left.departed.handoff)),
            )?;
        }
        follow(shared, left.departed, Tries::after(left.state), true);
    }
    Ok(())
}

pub(super) fn unfinished(shared: &Shared) -> Result<Vec<UnfinishedMove>, String> {
    let mut left = unfinished_moves::all(&shared.store.db())?;
    left.retain(|left| !left.reason.is_empty());
    let mut unfinished = Vec::new();
    for left in left {
        let Departed {
            thread,
            environment,
            label,
            arrived_as,
            ..
        } = left.departed;
        let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, &thread)?;
        let limited = sets::carried(shared, &thread)?.is_some();
        if agent.is_none() && !limited {
            continue;
        }
        let retries = lock(&shared.agents.retrying).contains(&thread);
        unfinished.push(UnfinishedMove {
            thread,
            environment,
            label,
            arrived_as,
            agent: agent.map(|agent| agent.title.into()),
            limited,
            reason: left.reason.into(),
            trying: left.state == State::Waits || retries,
        });
    }
    Ok(unfinished)
}

pub(crate) async fn retry_until_resumed<F, Fut>(
    stopping: &mut watch::Receiver<bool>,
    every: Duration,
    mut attempt: F,
) where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<(), String>>,
{
    loop {
        match attempt().await {
            Ok(()) => return,
            Err(error) => eprintln!(
                "meta: the moves of agents and capability sets wait to be resumed: {error}"
            ),
        }
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            _ = stopping.wait_for(|stop| *stop) => return,
        }
    }
}

pub(super) fn moving(handoff: Option<&Handoff>, failed: Option<String>) -> Option<&str> {
    let handoff = handoff?;
    if failed.as_deref() == Some(handoff.handoff_id()) {
        return None;
    }
    match handoff {
        Handoff::Pending { label, .. }
        | Handoff::Departing { label, .. }
        | Handoff::Departed { label, .. } => Some(label),
        Handoff::Failed { .. } => None,
    }
}

enum Failure {
    Passing(String),
    Lasting(String),
}

fn answered(error: String) -> Failure {
    if remote::may_pass(&error)
        || [crate::arrival::transfer::PENDING, elsewhere::SLOW].contains(&&*error)
    {
        Failure::Passing(error)
    } else {
        Failure::Lasting(error)
    }
}

fn unpacked(error: String) -> Failure {
    if remote::may_pass(&error)
        || [UNREVIEWED, STILL_ON, scheduled_tasks::TASK_CHANGED].contains(&&*error)
    {
        Failure::Passing(error)
    } else {
        Failure::Lasting(error)
    }
}

async fn carry(shared: &Arc<Shared>, departed: &Departed, mut tries: Tries) -> Result<(), String> {
    let mut stopping = shared.stopping.clone();
    let mut pause = Pause::up_to(LAST_RETRY);
    loop {
        match deliver(shared, departed, tries).await {
            Ok(delivered) => {
                let left = AtomicBool::new(true);
                retry_until_resumed(&mut stopping, agents::RETRY, || async {
                    let gone = moved_away(shared, departed, &delivered).await?;
                    left.store(gone, Ordering::SeqCst);
                    Ok(())
                })
                .await;
                if left.load(Ordering::SeqCst) {
                    return Ok(());
                }
                continue;
            }
            Err(Failure::Lasting(error)) => {
                return match tell(shared, departed, State::Failed, &error).await {
                    Ok(()) => Err(error),
                    Err(kept) => Err(format!("{error}; {kept}")),
                };
            }
            Err(Failure::Passing(error)) => {
                tries = Tries::UntilArrived;
                let told = tell(shared, departed, State::Waits, &error).await;
                agents::announce(shared);
                eprintln!(
                    "meta: the agent or capability set of thread {} waits to move: {error}{}",
                    departed.thread,
                    told.err().map(|why| format!("; {why}")).unwrap_or_default()
                );
            }
        }
        tokio::select! {
            () = pause.wait() => {}
            () = asked_again(&shared.agents, &departed.handoff) => {}
            _ = stopping.wait_for(|stop| *stop) => return Ok(()),
        }
    }
}

#[derive(Default, PartialEq)]
struct Delivered {
    agent: Option<String>,
    tools: Option<CarriedTools>,
}

async fn deliver(
    shared: &Arc<Shared>,
    departed: &Departed,
    tries: Tries,
) -> Result<Delivered, Failure> {
    let thread = &departed.thread;
    let _packing = Packing(&shared.agents, thread);
    let liquid =
        unfinished_moves::liquid(&shared.store.db(), departed).map_err(Failure::Lasting)?;
    let agent = pack_agent(shared, thread, liquid, true)
        .await
        .map_err(unpacked)?;
    let tools = sets::carried(shared, thread).map_err(Failure::Lasting)?;
    let delivered = Delivered {
        agent: agent.as_ref().map(|agent| agent.id.clone()),
        tools: tools.clone(),
    };
    if delivered == Delivered::default() {
        return Ok(delivered);
    }
    let linked = hosts::linked_environment(&shared.store.db(), &departed.environment)
        .map_err(|error| match tries {
            Tries::Once => Failure::Lasting(error),
            Tries::UntilArrived => Failure::Passing(error),
        })?
        .ok_or_else(|| {
            Failure::Lasting("The host the thread moved to is not linked here.".to_owned())
        })?;
    let other = remote::Host::connect_to(&linked.address, &linked.token, &shared.name)
        .await
        .map_err(|error| match tries {
            Tries::Once => Failure::Lasting(error),
            Tries::UntilArrived => answered(error),
        })?;
    if tools.is_some() && !other.holds_limits().await.map_err(answered)? {
        let why = no_limits(&linked.name);
        return Err(Failure::Lasting(format!("{why}, then try again.")));
    }
    let sent = match (agent, tools) {
        (Some(Packed { id, carry, waiting }), set) => {
            let agent = AgentCarry {
                handoff: departed.handoff.clone(),
                set,
                ..carry
            };
            let fingerprint = hosts::digest(
                &serde_json::to_string(&agent)
                    .map_err(|error| Failure::Lasting(error.to_string()))?,
            );
            let previous = crate::agents::sent(&shared.store.db(), &id);
            if let Some(sent) = previous.map_err(Failure::Lasting)? {
                if sent.handoff == departed.handoff && sent.fingerprint == fingerprint {
                    use crate::AutomationTransferStatus as Status;
                    match other
                        .submit_agent(&sent.departed_as, &sent.job, &agent)
                        .await
                        .map_err(answered)?
                    {
                        Status::Succeeded => return Ok(delivered),
                        Status::Pending => {
                            return Err(Failure::Passing(crate::arrival::transfer::PENDING.into()));
                        }
                        Status::Failed | Status::Unconfirmed => {}
                    }
                }
                if elsewhere::ask(shared, &sent).await.map_err(answered)? {
                    return Ok(delivered);
                }
                crate::agents::forget_sent(&shared.store.db(), &id).map_err(Failure::Lasting)?;
            }
            let job = crate::t3::fresh_id("transfer");
            let sent = Sent {
                job: job.clone(),
                fingerprint,
                handoff: departed.handoff.clone(),
                carried: agent
                    .routines
                    .iter()
                    .map(|task| json!({"id": task["id"], "createdAt": task["createdAt"]}))
                    .collect(),
                thread: thread.clone(),
                environment: departed.environment.clone(),
                departed_as: departed.arrived_as.clone(),
                label: departed.label.clone(),
                waiting,
            };
            crate::agents::note_sent(&shared.store.db(), &id, &sent).map_err(Failure::Lasting)?;
            let transferred = other
                .transfer_agent(&departed.arrived_as, &job, &agent)
                .await
                .map_err(answered);
            if let Err(Failure::Lasting(refused)) = &transferred
                && elsewhere::ask(shared, &sent).await == Ok(false)
            {
                crate::agents::forget_sent(&shared.store.db(), &id)
                    .map_err(|kept| Failure::Lasting(format!("{refused}; {kept}")))?;
            }
            transferred
        }
        (None, Some(tools)) => {
            let carried = other.carry_tools(&departed.arrived_as, tools).await;
            carried.map_err(answered)
        }
        (None, None) => Ok(()),
    };
    sent.map(|()| delivered)
}

const STILL_ON: &str = "T3 has not paused every Automation of this agent yet.";
const UNREVIEWED: &str = "The agent's last scheduled run is still being checked.";

struct Packed {
    id: String,
    carry: AgentCarry,
    waiting: Vec<i64>,
}

struct Packing<'a>(&'a Watchers, &'a str);

impl Drop for Packing<'_> {
    fn drop(&mut self) {
        self.0.unpack(self.1);
    }
}

async fn going(
    shared: &Shared,
    agent: &Agent,
    thread: &str,
    liquid: bool,
    list: &Value,
) -> Result<(Vec<Value>, bool), String> {
    let scoped = liquid || liquid::managed(&shared.store, &agent.id)?;
    let along = |tasks| liquid::along(&shared.store, agent, scoped, tasks);
    let listed = crate::host::thread_exists(&shared.host.client, thread).await?;
    let mut going = agents::bound(list, thread);
    if scoped {
        going = along(going)?;
    }
    if !listed {
        let seen = crate::agents::seen(&shared.store.db(), &agent.id)?;
        let left = agents::left_behind(&shared.store, &shared.agents, agent, thread, going, &seen)?;
        going = left.into_iter().map(|(task, _)| task).collect();
        if scoped {
            going.retain(|task| {
                !each(&list["tasks"])
                    .any(|live| live["id"] == task["id"] && live["createdAt"] != task["createdAt"])
            });
        }
    }
    going = along(going)?;
    let db = shared.store.db();
    let before = going.iter().map(|task| routines::before_move(&db, task));
    Ok((before.collect::<Result<_, _>>()?, listed))
}

async fn pause(shared: &Shared, agent: &Agent, thread: &str, liquid: bool) -> Result<(), String> {
    let list = shared.host.scheduled_tasks().await?;
    let (going, listed) = going(shared, agent, thread, liquid, &list).await?;
    for task in going.iter().filter(|task| task["enabled"] == true) {
        routines::pause(&shared.store.db(), task)?;
        if listed {
            switch_off(shared, task).await?;
        }
        absorb_off(shared, agent, task)?;
    }
    Ok(())
}

fn absorb_off(shared: &Shared, agent: &Agent, task: &Value) -> Result<(), String> {
    agents::absorb_enabled(
        shared,
        agent,
        task["id"].as_str().unwrap_or_default(),
        false,
    )
}

pub(super) async fn switch_off(shared: &Shared, task: &Value) -> Result<(), String> {
    let list = shared.host.scheduled_tasks().await?;
    let identity = crate::agents::routine_identity(task).ok_or(scheduled_tasks::TASK_CHANGED)?;
    let live = scheduled_tasks::same(&list, identity)?;
    let off = scheduled_tasks::set_enabled(&shared.host.client, live, false).await;
    off.map_err(|error| {
        eprintln!("meta: {} is not paused yet: {error}", task["title"]);
        STILL_ON.to_owned()
    })
}

pub(super) async fn pause_again(
    shared: &Shared,
    agent: &str,
    carried: &[Value],
) -> Result<(), String> {
    let Some(agent) = crate::agents::get(&shared.store.db(), &shared.home, agent)? else {
        return Ok(());
    };
    let list = shared.host.scheduled_tasks().await?;
    let mut tasks = agents::bound(&list, &agent.thread);
    if let Some(previous) = &agent.previous {
        tasks.extend(agents::bound(&list, previous));
    }
    tasks.retain(|task| {
        task["enabled"] == true && carried.iter().any(|sent| sent["id"] == task["id"])
    });
    for task in &tasks {
        if routines::is_here(&shared.store.db(), task)? {
            routines::pause(&shared.store.db(), task)?;
        }
        switch_off(shared, task).await?;
        absorb_off(shared, &agent, task)?;
    }
    Ok(())
}

async fn pack_agent(
    shared: &Shared,
    thread: &str,
    liquid: bool,
    leaving: bool,
) -> Result<Option<Packed>, String> {
    let _serial = shared.agents.serial.lock().await;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread)?;
    let Some(agent) = agent else {
        return Ok(None);
    };
    let id = agent.id.clone();
    if leaving {
        if !rollback::reviewed(shared, &agent).await? {
            return Err(UNREVIEWED.to_owned());
        }
        pause(shared, &agent, thread, liquid).await?;
    }
    let list = shared.host.scheduled_tasks().await?;
    let (routines, _) = going(shared, &agent, thread, liquid, &list).await?;
    let reviews = liquid::waiting(&shared.store, &id)?;
    let sent = reviews.iter().map(|change| change.id).collect();
    let waiting = reviews
        .into_iter()
        .map(|change| carried_change(&shared.store.db(), change, &routines, &list))
        .collect::<Result<_, _>>()?;
    if leaving {
        shared.agents.pack(thread, &routines);
    }
    let carry = agents::blocking(move || crate::agents::pack(&agent, routines)).await?;
    Ok(Some(Packed {
        id,
        waiting: sent,
        carry: AgentCarry { waiting, ..carry },
    }))
}

pub(crate) fn carried_change(
    db: &rusqlite::Connection,
    change: crate::AgentChange,
    routines: &[Value],
    list: &Value,
) -> Result<CarriedChange, String> {
    let before = agents::routine_text(change.kind, &change.before)?;
    let after = agents::routine_text(change.kind, &change.after)?;
    let applies = match (&before, &after) {
        (None, None) => true,
        (None, Some(after)) => !each(&list["tasks"]).any(|live| live["id"] == after["id"]),
        (Some(before), after) => {
            let before = &routines::before_move(db, before)?;
            let identity = |task| crate::agents::routine_identity(task);
            after.as_ref().is_none_or(|after| {
                identity(after) == identity(before) && after["gateScript"] == before["gateScript"]
            }) && routines
                .iter()
                .any(|task| crate::agents::same_routine(before, task))
        }
    };
    Ok(CarriedChange {
        kind: change.kind,
        before: change.before,
        after: change.after,
        created_ms: change.created_ms,
        applies,
    })
}

async fn tell(
    shared: &Shared,
    departed: &Departed,
    state: State,
    reason: &str,
) -> Result<(), String> {
    let _serial = shared.agents.serial.lock().await;
    unfinished_moves::tell(&shared.store.db(), &departed.thread, state, reason)
}

fn no_limits(host: &str) -> String {
    format!(
        "{host} uses no capability sets, so the limits of this thread would not hold there. \
         Connect {host} under Agent hosts in Liquid's Settings, so that it follows your Workspace"
    )
}

async fn may_move(
    shared: &Shared,
    thread: &Thread,
    environment: &str,
    liquid: bool,
) -> Result<(), String> {
    let agent = pack_agent(shared, thread.id(), liquid, false).await?;
    let limited = sets::carried(shared, thread.id())?.is_some();
    let calls = shared.device_calls_of(thread.id()).await;
    if agent.is_none() && !limited && calls.is_ok_and(|calls| calls.stay_here()) {
        return Ok(());
    }
    let linked = hosts::linked_environment(&shared.store.db(), environment)?.ok_or_else(|| {
        "This host is not linked to the other one, so the version of Meta-Harness there could \
         not be read. Link the other host here, then move the thread again."
            .to_owned()
    })?;
    let name = &linked.name;
    let there = remote::Host::connect_to(&linked.address, &linked.token, &shared.name).await;
    let there = there.map_err(|error| match remote::older_side(&error) {
        Some(remote::OlderSide::Client) => format!(
            "{name} has a newer Meta-Harness. Update Meta-Harness on this host, then move the \
             thread again."
        ),
        Some(remote::OlderSide::Host) => format!(
            "{name} has an older Meta-Harness. Update Meta-Harness on {name}, then move the \
             thread again."
        ),
        None => format!(
            "Meta-Harness on {name} did not answer. Check that it runs and is still linked, then \
             move the thread again. {error}"
        ),
    })?;
    if linked.access == hosts::Access::ReadOnly && (agent.is_some() || limited) {
        return Err(format!(
            "{name} lets this host only read, so the agent or the limits of this thread could \
             not go along. Link {name} again with more access, then move the thread again."
        ));
    }
    if agent.is_some() {
        thread.permissions().ok_or(agents::UNKNOWN_MODE)?;
    }
    if limited && !there.holds_limits().await? {
        return Err(format!("{}, then move the thread again.", no_limits(name)));
    }
    Ok(())
}

async fn retry_move(shared: &Shared, thread: &str) {
    let _serial = shared.agents.serial.lock().await;
    lock(&shared.agents.retrying).insert(thread.to_owned());
}

async fn moved_away(
    shared: &Shared,
    departed: &Departed,
    delivered: &Delivered,
) -> Result<bool, String> {
    let _serial = shared.agents.serial.lock().await;
    let thread = &departed.thread;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread)?;
    let here = Delivered {
        agent: agent.as_ref().map(|agent| agent.id.clone()),
        tools: sets::carried(shared, thread)?,
    };
    if here != *delivered {
        return Ok(false);
    }
    let Some(agent) = agent else {
        return sets::forget(shared, thread).map(|()| true);
    };
    agents::left(shared, &agent).await.map(|()| true)
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::*;
    use crate::harness::fake_t3::{Fake, chunk, ok};
    use crate::service::{dispatch_tests::session, managed_tests::feeds};
    use crate::tests::{Dir, agents::new_agent};

    #[tokio::test(flavor = "multi_thread")]
    async fn a_move_goes_on_when_t3_deletes_its_thread_while_the_automations_are_paused() {
        let deleted = AtomicBool::new(false);
        let fake = Fake::start(move |tag, _, id| match tag {
            "scheduledTasks.subscribe" => {
                let left = (!deleted.load(Ordering::SeqCst)).then(feeds);
                let tasks: Vec<_> = left.into_iter().collect();
                vec![chunk(id, vec![json!({"tasks": tasks})])]
            }
            "orchestration.getThreadLinkMetadata" => {
                let gone = deleted.swap(true, Ordering::SeqCst);
                let there = json!({"thread-1": {"projectId": null}});
                vec![ok(id, if gone { json!({}) } else { there })]
            }
            "orchestration.subscribeShell" => {
                let shell = json!({"snapshot": {"projects": [], "threads": []}});
                vec![chunk(id, vec![shell])]
            }
            _ => vec![ok(id, json!({}))],
        })
        .await;
        let home = Dir::new();
        let shared = session(&home, &fake).await.shared.clone();
        {
            let db = shared.store.db();
            let agent = new_agent(crate::Permissions::FullAccess);
            let agent = crate::agents::create(&db, &home, &agent, "thread-1").unwrap();
            let arrival = "INSERT INTO agent_arrival (agent, thread) VALUES (?1, 'thread-1')";
            db.execute(arrival, [&agent.id]).unwrap();
            routines::made(&db, &feeds()).unwrap();
            let seen = crate::agents::Snapshot {
                routines: vec![crate::agents::observed_routine(&feeds())],
                ..Default::default()
            };
            crate::agents::set_seen(&db, &agent.id, &seen).unwrap();
        }
        let departed = Departed::of("thread-1", handoff("departed", "mine")).unwrap();
        let tried = deliver(&shared, &departed, Tries::UntilArrived).await;
        assert!(matches!(tried, Err(Failure::Passing(_))));
        let packed = pack_agent(&shared, "thread-1", false, true).await.unwrap();
        let along = packed.unwrap().carry.routines;
        assert_eq!(along.len(), 1);
        assert_eq!(
            (&along[0]["id"], &along[0]["enabled"]),
            (&json!("feeds"), &json!(true))
        );
        for classify in [unpacked, answered] {
            let restarting = classify("T3 is reconnecting; try again".to_owned());
            assert!(matches!(restarting, Failure::Passing(_)));
        }
    }

    fn handoff(state: &str, id: &str) -> Handoff {
        serde_json::from_value(serde_json::json!({"state": state, "handoffId": id,
            "environmentId": "env-b", "label": "B", "threadId": "thread:import:1",
            "lastError": "refused"}))
        .unwrap()
    }

    #[tokio::test]
    async fn a_carry_is_asked_once_more_by_each_request_while_it_runs() {
        let agents = Watchers::default();
        assert!(begins(&agents, "mine", true));
        let mut asked = std::pin::pin!(asked_again(&agents, "mine"));
        assert!(asked.as_mut().now_or_never().is_none());
        assert!(!begins(&agents, "mine", false));
        assert!(asked.as_mut().now_or_never().is_none());
        assert!(!begins(&agents, "mine", true));
        asked.await;
        assert!(!begins(&agents, "mine", true));
        assert!(!ends(&agents, "mine"), "asked since its last try");
        assert!(ends(&agents, "mine"));
        assert!(begins(&agents, "mine", false));
    }

    #[test]
    fn an_agent_is_moving_while_its_move_is_pending_departing_or_departed_and_its_carry_not_failed()
    {
        for state in ["pending", "departing", "departed"] {
            assert_eq!(
                moving(Some(&handoff(state, "mine")), None),
                Some("B"),
                "{state}"
            );
        }
        let departed = handoff("departed", "mine");
        assert_eq!(moving(Some(&departed), Some("other".to_owned())), Some("B"));
        assert_eq!(moving(Some(&departed), Some("mine".to_owned())), None);
        assert_eq!(moving(Some(&handoff("failed", "mine")), None), None);
        assert_eq!(moving(None, None), None);
    }
}
