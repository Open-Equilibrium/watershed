use meta_harness_core::remote::Stream;
use meta_harness_core::{ItemId, LinkedThreadFrame, json_size};

use crate::api::command_output::{BridgeCommandOutput, Output};
use crate::api::events::BridgeEvent;
use crate::api::session::{AgentSession, RUNTIME, run};
use crate::api::thread::{BridgeSnapshot, BridgeTurn};
use crate::convert;
use crate::frb_generated::StreamSink;
use crate::mirror::Mirror;
use crate::state::locked;
use crate::stream::{Acknowledged, Items, Unread, attach_results, follow_items};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeEarlierTurns {
    None,
    More,
    Loading,
    Failed,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeLinkedThreadProblem {
    Disabled,
    UnknownLink,
    Expired,
    Rejected,
    Unreachable,
    ThreadNotFound,
    Incompatible,
    TooLarge,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLinkedThreadFailure {
    pub problem: BridgeLinkedThreadProblem,
    pub label: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLinkedThreadView {
    pub title: String,
    pub snapshot: BridgeSnapshot,
    pub earlier: BridgeEarlierTurns,
    pub oldest: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeLinkedThreadFrame {
    pub view: Option<BridgeLinkedThreadView>,
    pub title: Option<String>,
    pub turns: Option<Vec<BridgeTurn>>,
    pub event: Option<BridgeEvent>,
    pub earlier: Option<BridgeEarlierTurns>,
    pub failure: Option<BridgeLinkedThreadFailure>,
}

pub(crate) fn linked_frame(frame: LinkedThreadFrame) -> BridgeLinkedThreadFrame {
    let nothing = BridgeLinkedThreadFrame::default();
    match frame {
        LinkedThreadFrame::View(view) => BridgeLinkedThreadFrame {
            view: Some(BridgeLinkedThreadView {
                title: convert::thread_title(view.title),
                snapshot: convert::snapshot(view.snapshot),
                earlier: view.earlier.mirror(),
                oldest: view.oldest,
            }),
            ..nothing
        },
        LinkedThreadFrame::Title(title) => BridgeLinkedThreadFrame {
            title: Some(convert::thread_title(title)),
            ..nothing
        },
        LinkedThreadFrame::Turns(turns) => BridgeLinkedThreadFrame {
            turns: Some(turns.into_iter().map(convert::turn).collect()),
            ..nothing
        },
        LinkedThreadFrame::Event(event) => BridgeLinkedThreadFrame {
            event: Some(event.into()),
            ..nothing
        },
        LinkedThreadFrame::Earlier(earlier) => BridgeLinkedThreadFrame {
            earlier: Some(earlier.mirror()),
            ..nothing
        },
        LinkedThreadFrame::Failure(failure) => BridgeLinkedThreadFrame {
            failure: failure.map(|failure| BridgeLinkedThreadFailure {
                problem: failure.problem.mirror(),
                label: failure
                    .label
                    .as_deref()
                    .map(meta_harness_core::visible_name),
                message: meta_harness_core::visible(&failure.message),
            }),
            ..nothing
        },
    }
}

impl Items<LinkedThreadFrame> for Stream<LinkedThreadFrame> {
    async fn next(&mut self) -> Result<Option<LinkedThreadFrame>, String> {
        self.recv().await
    }
}

impl AgentSession {
    pub fn linked_thread(
        &self,
        view: i64,
        environment: String,
        thread: String,
        through: Option<String>,
        sink: StreamSink<BridgeLinkedThreadFrame>,
    ) -> Result<(), String> {
        let (mut ended, unread) = {
            let mut views = locked(&self.views);
            let view = views.entry(view).or_default();
            (view.generation.replace(), Unread::of(view.credit.clone()))
        };
        let session = self.thread.clone();
        attach_results(sink, move |mut deliver| {
            RUNTIME.spawn(async move {
                let through = std::sync::Mutex::new(through);
                follow_items(
                    &mut ended,
                    || {
                        let through = locked(&through).clone();
                        let opening = session.linked_thread(&environment, &thread, through);
                        let unread = unread.clone();
                        async {
                            Ok(Acknowledged {
                                items: opening.await?,
                                size: json_size,
                                unread,
                            })
                        }
                    },
                    |frame| {
                        if let Ok(LinkedThreadFrame::View(view)) = &frame
                            && view.oldest.is_some()
                        {
                            locked(&through).clone_from(&view.oldest);
                        }
                        deliver(frame.map(linked_frame))
                    },
                )
                .await;
            });
            Ok(())
        })
    }

    pub fn linked_thread_applied(&self, view: i64, applied: i64) {
        if let Some(view) = locked(&self.views).get(&view) {
            view.credit.confirm(u64::try_from(applied).unwrap_or(0));
        }
    }

    pub fn linked_thread_stop(&self, view: i64) {
        if let Some(view) = locked(&self.views).remove(&view) {
            view.generation.stop();
        }
    }

    pub fn linked_thread_earlier(&self, environment: String, thread: String) -> Result<(), String> {
        run(self.thread.linked_thread_earlier(&environment, &thread))
    }

    pub fn linked_command_output(
        &self,
        environment: String,
        thread: String,
        item: i64,
    ) -> Result<BridgeCommandOutput, String> {
        let item = ItemId(u64::try_from(item).map_err(|error| error.to_string())?);
        let frame = run(self
            .thread
            .linked_command_output(&environment, &thread, item))?;
        Ok(Output::new().take(&frame))
    }
}
