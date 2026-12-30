use serde_json::json;

use super::linked::{LINKED, hi, next, open, reaches};
use super::thread::event;
use crate::LinkedThreadFrame;
use crate::event::AgentEvent;

#[derive(Default)]
pub(super) struct Shown {
    pub title: String,
    requests: Vec<String>,
}

impl Shown {
    pub fn take(&mut self, frame: LinkedThreadFrame) {
        match frame {
            LinkedThreadFrame::View(view) => {
                self.title = view.title;
                self.requests = view.snapshot.requests.into_iter().map(|r| r.id.0).collect();
            }
            LinkedThreadFrame::Title(title) => self.title = title,
            LinkedThreadFrame::Event(change) => match change.event {
                AgentEvent::RequestOpened { request } => self.requests.push(request.id.0),
                AgentEvent::RequestResolved { request } => {
                    self.requests.retain(|open| *open != request.0);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

#[tokio::test]
async fn linked_views_agree_when_an_approval_opens_and_closes() {
    let (fake, thread) = hi().await;
    let mut frames = open(&thread, None);
    let mut shown = Shown::default();
    shown.take(next(&mut frames).await);
    let request = |at, status: &str| {
        event(
            at,
            "runtime-request.updated",
            json!({"id": "q", "status": status}),
        )
    };
    let item = json!({"id": "b", "threadId": "there", "runId": "r", "type": "approval_request",
        "requestId": "q", "requestKind": "command", "ordinal": 10, "status": "running"});
    fake.push(
        LINKED,
        vec![request(6, "pending"), event(7, "turn-item.updated", item)],
    );
    for (sequence, expected) in [(8, vec!["q"]), (10, vec![])] {
        if sequence == 10 {
            fake.push(LINKED, vec![request(9, "resolved")]);
        }
        reaches(&fake, &mut frames, &mut shown, sequence).await;
        let mut fresh = Shown::default();
        fresh.take(next(&mut open(&thread, None)).await);
        assert_eq!(shown.requests, expected);
        assert_eq!(shown.requests, fresh.requests);
    }
}
