use liquid_core::{Actor, Comment, Mentioned};

use super::{Mirror, mirrors, same_fields};
use crate::api::comment::{BridgeComment, BridgeComments, BridgeMentioned};

mirrors! {
    (comment: Comment) -> BridgeComment {
        host: thread(&comment.author).map(|(host, _)| host.to_owned()),
        thread: thread(&comment.author).map(|(_, thread)| thread.to_owned()),
        author: comment.author.mirror(),
        asked: Vec::new(),
        id, at, text, edited, answers, resolved,
    }
}

same_fields! {
    BridgeMentioned = Mentioned { host, host_name, agent }
}

fn thread(author: &Actor) -> Option<(&str, &str)> {
    match author {
        Actor::Agent { host, thread, .. } => Some((host, thread)),
        _ => None,
    }
}

impl BridgeComments {
    pub(crate) fn of(all: Vec<Comment>, shown: impl FnOnce(Vec<Comment>) -> Vec<Comment>) -> Self {
        let open = all.iter().filter(|comment| !comment.resolved).count();
        let settled = |comment: &&Comment| comment.resolved && comment.answers.is_none();
        let resolved = all.iter().filter(settled).count();
        Self {
            open: open.mirror(),
            resolved: resolved.mirror(),
            comments: shown(all).mirror(),
        }
    }
}
