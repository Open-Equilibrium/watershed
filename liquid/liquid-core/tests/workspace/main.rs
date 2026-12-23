#![allow(clippy::unwrap_used)]

#[path = "../common/mod.rs"]
mod common;
mod conversations;
mod history;
mod markdown;
mod pages;
mod revert;
mod tables;
mod titles;
mod undo;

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

fn texts(workspace: &mut Workspace, page: &PageId) -> Vec<Vec<String>> {
    workspace
        .views(page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|view| match view.kind {
            BlockKind::Section => paragraphs(workspace, page, &view.block).unwrap(),
            kind => vec![format!("{kind:?}")],
        })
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
