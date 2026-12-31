mod charts;
mod comments;
mod conversations;
mod embeds;
mod history;
mod history_window;
mod joined;
mod joined_changes;
mod joined_copies;
mod library;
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
mod turns;
mod undo;
mod undo_areas;
mod undo_counts;
mod undo_steps;

use crate::common;
use common::*;
use liquid_core::{BlockKind, Entry, PageId};

fn kinds(workspace: &mut Workspace, page: &PageId) -> Vec<BlockKind> {
    workspace
        .views(page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|view| view.kind)
        .collect()
}

fn entries(workspace: &mut Workspace) -> Vec<Entry> {
    workspace.entries(&newest(100)).unwrap().entries
}
