use std::collections::{HashMap, HashSet};

use super::wander::Wander;
use super::*;
use crate::revision::Known;
use crate::revision::together;
use crate::{EntryQuery, Operation, ReviewState};

type Told = (Vec<ActionId>, String, bool, Option<ReviewState>);

fn computed(w: &mut Workspace<Flaky>, listed: &[ActionId]) -> Vec<Told> {
    let all = w.store.inner.history(None, usize::MAX).unwrap();
    let mut undone: HashSet<&ActionId> = HashSet::new();
    let mut kept: HashMap<&ActionId, &Actor> = HashMap::new();
    for action in &all {
        match &action.operation {
            Operation::Revert { reverted, .. } if !undone.contains(&action.id) => {
                undone.extend(reverted);
            }
            Operation::Keep { kept: ids } => kept.extend(ids.iter().map(|id| (id, &action.actor))),
            _ => {}
        }
    }
    let known: HashMap<ActionId, Action> = all
        .iter()
        .map(|action| (action.id.clone(), action.clone()))
        .collect();
    let titles = w.page_titles().unwrap();
    let pending = w.store.review_ids().unwrap();
    let mut told: Vec<Told> = Vec::new();
    let mut newer: Option<&Action> = None;
    for action in all.iter().filter(|action| listed.contains(&action.id)) {
        let id = &action.id;
        let waits = pending.contains(id).then_some(ReviewState::ToReview);
        let joins = newer.is_some_and(|newer| {
            together(newer, action) && undone.contains(&newer.id) == undone.contains(id)
        });
        newer = Some(action);
        if joins && let Some(entry) = told.last_mut() {
            entry.0.push(id.clone());
            entry.3 = waits.or(entry.3.take());
            continue;
        }
        let review = waits.or_else(|| kept.get(id).map(|by| ReviewState::Kept((*by).clone())));
        told.push((
            vec![id.clone()],
            w.title(&action.operation, &titles, &mut Known::of(&known)),
            undone.contains(id),
            review,
        ));
    }
    told
}

#[test]
fn the_history_tells_what_reading_all_of_it_tells() {
    let mut wandered = 0;
    let (mut undone, mut kept) = (0, 0);
    for seed in 100..110 {
        let mut wander = Wander::new(seed);
        for _ in 0..120 {
            wander.step();
            let all = wander.here.store.inner.history(None, usize::MAX).unwrap();
            let query = EntryQuery {
                page: wander.dice.one_of(&wander.known.pages).cloned(),
                actor: None,
                origin: None,
                before: wander.dice.one_of(&all).map(|action| action.id.clone()),
                block: None,
                agents: wander.dice.below(4) == 0,
                to_review: wander.dice.below(4) == 0,
                limit: [1, 3, 50][wander.dice.below(3)],
            };
            let query = match wander.dice.below(3) {
                0 => query,
                1 => EntryQuery {
                    page: None,
                    ..query
                },
                _ => EntryQuery {
                    before: None,
                    ..query
                },
            };
            let Ok(found) = wander.here.entries(&query) else {
                continue;
            };
            let listed: Vec<ActionId> = found
                .entries
                .iter()
                .flat_map(|entry| entry.actions.clone())
                .collect();
            let told: Vec<Told> = found
                .entries
                .into_iter()
                .map(|entry| (entry.actions, entry.title, entry.undone, entry.review))
                .collect();
            undone += told.iter().filter(|entry| entry.2).count();
            kept += told
                .iter()
                .filter(|entry| matches!(entry.3, Some(ReviewState::Kept(_))))
                .count();
            assert_eq!(told, computed(&mut wander.here, &listed), "seed {seed}");
        }
        wandered += usize::from(wander.went_everywhere());
    }
    assert!(
        wandered > 4 && undone > 100 && kept > 20,
        "{wandered} {undone} {kept}"
    );
}

#[test]
fn who_edited_an_old_page_last_is_told_without_the_changes_since() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (_, other) = new_page(&mut workspace);
    let rename = |page: &PageId, title: String| Mutation::RenamePage {
        page: page.clone(),
        title,
    };
    let add = Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: "Five days".into(),
    };
    let last = apply(&mut workspace, add).unwrap();
    for number in 0..300 {
        apply(&mut workspace, rename(&other, format!("Trip {number}"))).unwrap();
    }
    workspace.store.actions_read = 0;
    let query = EntryQuery {
        page: Some(page.clone()),
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 1,
    };
    let entries = workspace.entries(&query).unwrap().entries;
    assert_eq!(entries[0].actions, [last.action]);
    assert!(workspace.store.actions_read < 10);
}
