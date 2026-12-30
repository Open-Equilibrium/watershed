use liquid_core::{Actor, Comment, KnownAgents, LinkKind, LinkSource};

use super::{Mirror, mirrors, same_fields, same_kinds};
use crate::api::comment::{
    BridgeComment, BridgeComments, BridgeKnownAgents, BridgeLinkKind, BridgeLinkSource,
};

mirrors! {
    (source: LinkSource) -> BridgeLinkSource {
        id, title, kind, context, icon, sentence, start, end, block, offset, author, count, rows,
    }
    (comment: Comment) -> BridgeComment {
        host: thread(&comment.author).map(|(host, _)| host.to_owned()),
        thread: thread(&comment.author).map(|(_, thread)| thread.to_owned()),
        author: comment.author.mirror(),
        asked: Vec::new(),
        quote: comment.quote.filter(|q| !q.runs.is_empty()).map(|q| (q.view, q.mark, q.runs)), id, at, text, edited, answers, resolved,
    }
}

same_kinds! {
    BridgeLinkKind = LinkKind { Field, Page, Row, Comment }
}

same_fields! {
    BridgeKnownAgents = KnownAgents { host, host_name, agents }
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
