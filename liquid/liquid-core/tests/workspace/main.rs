#![allow(clippy::unwrap_used)]

mod charts;
mod comments;
#[path = "../common/mod.rs"]
mod common;
mod conversations;
mod history;
mod joined;
mod joined_changes;
mod joined_copies;
mod markdown;
mod mentions;
mod moved_rows;
mod moved_values;
mod order;
mod pages;
mod purged_links;
mod replaced;
mod revert;
mod row_ids;
mod row_pages;
mod stays;
mod tables;
mod titles;
mod undo;
mod undo_areas;
mod undo_counts;
mod undo_steps;

use common::*;
use liquid_core::{BlockKind, Entry, EntryQuery, PageId};

fn kinds(workspace: &mut Workspace, page: &PageId) -> Vec<BlockKind> {
    workspace
        .views(page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|view| view.kind)
        .collect()
}

fn entries(workspace: &mut Workspace) -> Vec<Entry> {
    workspace
        .entries(&EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: 100,
        })
        .unwrap()
        .entries
}
