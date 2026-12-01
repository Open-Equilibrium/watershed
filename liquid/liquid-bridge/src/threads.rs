use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

use liquid_channel::MAX_REMEMBERED_THREADS;
use liquid_core::AgentProfileId;

pub(crate) const PROJECT_PROFILE: &str = "project";

#[derive(Default)]
struct Started {
    profiles: HashMap<String, String>,
    order: VecDeque<String>,
}

fn started() -> &'static Mutex<Started> {
    static STARTED: OnceLock<Mutex<Started>> = OnceLock::new();
    STARTED.get_or_init(Mutex::default)
}

pub(crate) fn remember(thread: &str, profile: &str) {
    let Ok(mut started) = started().lock() else {
        return;
    };
    if started
        .profiles
        .insert(thread.to_owned(), profile.to_owned())
        .is_some()
    {
        return;
    }
    started.order.push_back(thread.to_owned());
    while started.order.len() > MAX_REMEMBERED_THREADS {
        if let Some(oldest) = started.order.pop_front() {
            started.profiles.remove(&oldest);
        }
    }
}

pub(crate) fn profile_of(thread: &str) -> Option<AgentProfileId> {
    let started = started().lock().ok()?;
    started
        .profiles
        .get(thread)
        .map(|profile| AgentProfileId::new(profile.as_str()))
}
