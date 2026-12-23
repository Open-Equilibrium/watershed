use std::collections::HashMap;

use serde_json::Value;
use tokio::time::Instant;

use super::activity::{activity, may_change};
use super::earlier::{Edge, ITEM, beyond, keep_unheld, news};
use super::record::{
    at, attached as attached_to, describe, duration, ended, status_of, text_of, turn_of, turns,
    usage_of,
};
use super::requests::pending;
use super::setup::stopped_setup;
use super::{ChatItem, Snapshot, State, ThreadEvent, Turn};
use crate::event::{AgentEvent, ItemDetail, ItemId, PendingRequest, RequestId, TurnId};
use crate::t3::{Change, Projection};
use crate::util::json_size;

pub(super) fn item_id(items: &mut HashMap<String, ItemId>, forgotten: u64, id: &Value) -> ItemId {
    let next = ItemId(forgotten + items.len() as u64 + 1);
    *items
        .entry(id.as_str().unwrap_or_default().to_owned())
        .or_insert(next)
}

pub(super) fn restore(state: &mut State, snapshot: &mut Value, records: Value) {
    state.edge = Edge::of(snapshot);
    state.reads.unheld.clear();
    let said = state.projection.prompts().into_iter();
    let said = said.map(|(id, text)| (id.to_owned(), text.to_owned()));
    let said: Vec<_> = said.collect();
    state.projection = Projection::from_snapshot(snapshot["projection"].take());
    state.projection.complete(records);
    state.projection.say(said);
    if state.edge.cursor.is_some() {
        state.projection.arrange();
    }
    state.sequence = snapshot["snapshotSequence"].as_u64().unwrap_or_default();
    state.clock = state.clock.max(state.sequence);
    state.subscribers.clear();
    state.told = None;
    state.metadata += 1;
    state.around.return_compaction();
    state.around.weigh(&state.projection);
}

pub(super) fn apply(state: &mut State, message: &mut Value) -> bool {
    let delta = message["kind"] == "text-delta";
    if !delta && message["kind"] != "event" {
        return true;
    }
    let sequence = message["sequence"].as_u64().unwrap_or_default();
    if sequence <= state.sequence {
        return true;
    }
    let names = ["id", "mirrorItemId"];
    if delta
        && names
            .iter()
            .any(|name| is_known(state, &message[*name], sequence))
    {
        advance(state, sequence);
        grow_message(state, message);
        return true;
    }
    if delta && let Some(change) = state.projection.append(message) {
        advance(state, sequence);
        changed(state, change);
        return true;
    }
    let events = if delta {
        match state.projection.written_out(message) {
            Some(events) => events,
            None if keep_unheld(state, message, sequence) => {
                advance(state, sequence);
                grow_message(state, message);
                return true;
            }
            None => return false,
        }
    } else {
        vec![message["event"].take()]
    };
    advance(state, sequence);
    for event in events {
        if let Some(events) = beyond(state, &event, sequence) {
            tell(state, events);
            continue;
        }
        let change = state.projection.apply(event);
        changed(state, change);
    }
    true
}

fn grow_message(state: &mut State, delta: &mut Value) {
    delta["mirrorItemId"].take();
    if delta["target"] == "message"
        && let Some(change) = state.projection.append(delta)
    {
        changed(state, change);
    }
}

pub(super) fn is_known(state: &mut State, item: &Value, sequence: u64) -> bool {
    state.projection.read_at(ITEM, item) >= Some(sequence)
}

fn advance(state: &mut State, sequence: u64) {
    state.sequence = sequence;
    state.clock = sequence.max(state.clock + 1);
    state.moved.notify_waiters();
}

fn changed(state: &mut State, change: Change) {
    if matches!(change, Change::Thread) {
        state.metadata += 1;
    }
    if matches!(change, Change::Run(_) | Change::Thread | Change::Other) {
        state.lineage.send_replace(());
    }
    let recheck = match &change {
        Change::Run(_)
        | Change::Thread
        | Change::Other
        | Change::ProviderTurn(_)
        | Change::RuntimeRequest(_) => true,
        Change::TurnItem(update) => may_change(
            update.before.as_ref(),
            &state.projection.turn_items[update.index],
        ),
        Change::Message(_) | Change::Grown { .. } => state.around.holds_setup(),
        Change::Checkpoint => false,
    };
    let turns = match &change {
        Change::Run(_) | Change::Thread | Change::Message(true) => changed_turns(state, false),
        Change::Checkpoint => changed_turns(state, true),
        Change::TurnItem(update) if stopped_setup(&state.projection.turn_items[update.index]) => {
            changed_turns(state, false)
        }
        _ => None,
    };
    let mut events: Vec<_> = turns.into_iter().collect();
    events.extend(translate(state, change));
    if recheck {
        events.extend(reconsider(state));
    }
    tell(state, events);
}

fn changed_turns(state: &mut State, always: bool) -> Option<AgentEvent> {
    if !followed(state, Instant::now()) {
        return None;
    }
    let now = turns(&state.projection);
    let told = &mut state.told.as_mut()?.turns;
    let known: HashMap<u64, &Turn> = told.iter().map(|turn| (turn.number, turn)).collect();
    let changed: Vec<_> = now
        .iter()
        .filter(|turn| known.get(&turn.number) != Some(turn))
        .cloned()
        .collect();
    let added = changed
        .iter()
        .map(|turn| turn.number)
        .filter(|number| !known.contains_key(number));
    let order = (!told
        .iter()
        .map(|turn| turn.number)
        .chain(added)
        .eq(now.iter().map(|turn| turn.number)))
    .then(|| now.iter().map(|turn| turn.number).collect());
    let tells = always || order.is_some() || !changed.is_empty();
    *told = now;
    tells.then_some(AgentEvent::TurnsChanged {
        turns: changed,
        order,
    })
}

pub(super) fn followed(state: &mut State, now: Instant) -> bool {
    state
        .subscribers
        .retain(|subscriber| !subscriber.is_closed());
    if state.subscribers.is_empty() && !state.watch.needed(now) {
        state.told = None;
    }
    state.told.is_some()
}

pub(super) fn refresh(state: &mut State) {
    let events = reconsider(state).into_iter().collect();
    tell_now(state, events);
}

fn reconsider(state: &mut State) -> Option<AgentEvent> {
    state.around.weigh(&state.projection);
    if !followed(state, Instant::now()) {
        return None;
    }
    activity_news(state)
}

fn activity_news(state: &mut State) -> Option<AgentEvent> {
    update_activity(state).then(|| AgentEvent::ActivityChanged {
        activity: Box::new(state.activity.clone()),
    })
}

fn update_activity(state: &mut State) -> bool {
    let State {
        projection,
        items,
        forgotten,
        around,
        ..
    } = &mut *state;
    let now = activity(projection, around, |id| item_id(items, *forgotten, id));
    let changed = state.activity != now;
    state.activity = now;
    changed
}

pub(super) fn tell_now(state: &mut State, events: Vec<AgentEvent>) {
    if !events.is_empty() {
        state.clock += 1;
        tell(state, events);
    }
}

fn tell(state: &mut State, events: Vec<AgentEvent>) {
    if events.is_empty() || !followed(state, Instant::now()) {
        return;
    }
    let sequence = state.clock;
    let events = events.into_iter().map(|event| {
        let event = ThreadEvent { sequence, event };
        let bytes = json_size(&event);
        (event, bytes)
    });
    let events: Vec<_> = events.collect();
    state.subscribers.retain(|subscriber| {
        let keeps_up = subscriber.send_all(&events);
        if !keeps_up {
            subscriber.clear();
        }
        keeps_up
    });
    if let Some(told) = &mut state.told {
        events
            .into_iter()
            .for_each(|(event, bytes)| told.record(event, bytes));
    }
}

fn translate(state: &mut State, change: Change) -> Vec<AgentEvent> {
    match change {
        Change::Run(update) => {
            let payload = &state.projection.runs[update.index];
            let turn = TurnId(payload["ordinal"].as_u64().unwrap_or_default());
            let was = update
                .before
                .as_ref()
                .and_then(|run| run["status"].as_str());
            let status = payload["status"].as_str();
            if was == status {
                return Vec::new();
            }
            match status {
                Some("starting" | "running")
                    if !matches!(was, Some("starting" | "running" | "waiting")) =>
                {
                    vec![AgentEvent::TurnStarted { turn }]
                }
                Some("completed") => vec![AgentEvent::TurnCompleted {
                    turn,
                    checkpoint: Some(turn.0.to_string()),
                }],
                Some("interrupted" | "failed" | "cancelled") => vec![AgentEvent::TurnAborted {
                    turn,
                    checkpoint: Some(turn.0.to_string()),
                }],
                Some("rolled_back") => vec![AgentEvent::RolledBack],
                _ => Vec::new(),
            }
        }
        Change::TurnItem(update) => {
            let payload = &state.projection.turn_items[update.index];
            let before = update.before;
            if !state.projection.visible(payload) {
                return Vec::new();
            }
            let was = before
                .as_ref()
                .filter(|item| state.projection.visible(item))
                .and_then(|item| pending(&state.projection, item));
            let request = match (was, pending(&state.projection, payload)) {
                (None, Some(request)) => Some(AgentEvent::RequestOpened { request }),
                (Some(was), None) => Some(AgentEvent::RequestResolved { request: was.id }),
                _ => None,
            };
            let Some((kind, detail)) = describe(payload) else {
                let left = before.as_ref().and_then(describe).is_some();
                return left
                    .then_some(AgentEvent::RolledBack)
                    .into_iter()
                    .chain(request)
                    .collect();
            };
            let turn = turn_of(&state.projection, payload);
            let item = item_id(&mut state.items, state.forgotten, &payload["id"]);
            let mut events = Vec::new();
            let ends = ended(payload) && !before.as_ref().is_some_and(ended);
            let attached = attached_to(payload);
            match before.as_ref().and_then(describe) {
                None => events.push(AgentEvent::ItemStarted {
                    turn,
                    item,
                    place: place_of(payload),
                    kind,
                    detail,
                    at_ms: at(payload),
                    attached: attached.clone(),
                }),
                Some((_, old))
                    if (old != detail
                        && matches!(
                            detail,
                            ItemDetail::Tasks { .. }
                                | ItemDetail::HtmlRender(_)
                                | ItemDetail::Sent { .. }
                                | ItemDetail::Steer { .. }
                                | ItemDetail::Request { .. }
                                | ItemDetail::Tool { .. }
                                | ItemDetail::Event(_)
                        ))
                        || (!ends
                            && before.as_ref().is_some_and(|b| attached_to(b) != attached)) =>
                {
                    events.push(AgentEvent::ItemUpdated {
                        item,
                        detail,
                        attached: attached.clone(),
                    });
                }
                Some(_) => {}
            }
            let old = before.as_ref().map(text_of).unwrap_or_default();
            let new = text_of(payload);
            if let Some(delta) = new.strip_prefix(&*old).filter(|d| !d.is_empty()) {
                events.push(AgentEvent::ContentDelta {
                    item,
                    delta: delta.to_owned(),
                });
            }
            if ends {
                events.push(AgentEvent::ItemCompleted {
                    turn,
                    item,
                    kind,
                    text: new.into_owned(),
                    status: status_of(payload),
                    duration_ms: duration(payload),
                    at_ms: at(payload),
                    attached,
                });
            }
            events.extend(request);
            events
        }
        Change::Grown {
            item: Some(index),
            text,
        } if !text.is_empty() => {
            let payload = &state.projection.turn_items[index];
            if !state.projection.visible(payload) || describe(payload).is_none() {
                return Vec::new();
            }
            let item = item_id(&mut state.items, state.forgotten, &payload["id"]);
            vec![AgentEvent::ContentDelta { item, delta: text }]
        }
        Change::ProviderTurn(index) => {
            let payload = &state.projection.provider_turns[index];
            match usage_of(payload) {
                Some(usage) if payload["status"] == "completed" => {
                    vec![AgentEvent::ModelRequestCompleted {
                        turn: turn_of(&state.projection, payload),
                        usage,
                    }]
                }
                _ => Vec::new(),
            }
        }
        Change::RuntimeRequest(update) => {
            let payload = &state.projection.runtime_requests[update.index];
            let before = update.before;
            let was_pending = before.is_some_and(|r| r["status"] == "pending");
            let request = RequestId(payload["id"].as_str().unwrap_or_default().to_owned());
            if was_pending && payload["status"] != "pending" {
                vec![AgentEvent::RequestResolved { request }]
            } else if !was_pending && payload["status"] == "pending" {
                state
                    .projection
                    .turn_items
                    .iter()
                    .filter(|item| {
                        item["requestId"] == payload["id"] && state.projection.visible(item)
                    })
                    .filter_map(|item| pending(&state.projection, item))
                    .map(|request| AgentEvent::RequestOpened { request })
                    .collect()
            } else {
                Vec::new()
            }
        }
        Change::Thread => vec![AgentEvent::ThreadChanged],
        Change::Checkpoint | Change::Message(_) | Change::Grown { .. } | Change::Other => {
            Vec::new()
        }
    }
}

pub(super) fn requests(projection: &Projection) -> Vec<PendingRequest> {
    projection
        .turn_items
        .iter()
        .filter_map(|item| pending(projection, item))
        .collect()
}

pub(super) fn snapshot(state: &mut State) -> Snapshot {
    let news = activity_news(state).into_iter().collect();
    tell_now(state, news);
    let sequence = state.clock;
    let State {
        projection,
        items,
        forgotten,
        edge,
        ..
    } = state;
    let own = projection.turn_items.iter();
    let own = own.filter(|item| !edge.is_above(item) && projection.visible(item));
    let transcript = projection
        .inherited
        .iter()
        .chain(own)
        .filter_map(|item| chat_item(projection, items, *forgotten, item))
        .collect();
    Snapshot {
        sequence,
        turns: turns(projection),
        transcript,
        requests: requests(projection),
        handoff: serde_json::from_value(projection.thread["handoff"].clone()).ok(),
        tools: None,
        instructions: Vec::new(),
        activity: state.activity.clone(),
        point: None,
        earlier: edge.cursor.clone(),
        start: edge.start(),
    }
}

pub(super) fn place_of(item: &Value) -> u64 {
    item["ordinal"].as_u64().unwrap_or_default()
}

pub(super) fn chat_item(
    projection: &Projection,
    items: &mut HashMap<String, ItemId>,
    forgotten: u64,
    item: &Value,
) -> Option<ChatItem> {
    let (kind, detail) = describe(item)?;
    Some(ChatItem {
        id: item_id(items, forgotten, &item["id"]),
        turn: turn_of(projection, item),
        kind,
        detail,
        text: text_of(item).into_owned(),
        status: ended(item).then(|| status_of(item)),
        duration_ms: duration(item),
        at_ms: at(item),
        attached: attached_to(item),
        place: (item["inherited"] != true).then(|| place_of(item)),
    })
}

pub(super) fn remembered(state: &mut State, open: Vec<Value>, read_at: Option<u64>) {
    let mut events: Vec<_> = open.iter().flat_map(|item| news(state, item)).collect();
    let asked = open.iter();
    let asked = asked.filter_map(|item| pending(&state.projection, item));
    events.extend(asked.map(|request| AgentEvent::RequestOpened { request }));
    for item in open {
        state.projection.hold(item, read_at);
    }
    state.projection.arrange();
    events.extend(changed_turns(state, false));
    events.extend(reconsider(state));
    tell_now(state, events);
}
