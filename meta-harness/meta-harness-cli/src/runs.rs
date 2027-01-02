use std::collections::HashSet;
use std::io::Write;
use std::process::ExitCode;
use std::time::Duration;

use meta_harness_core::{
    AgentEvent, ChatItem, ItemDetail, ItemId, ItemKind, OptionValue, Permissions, Request,
    Snapshot, StartThread, ThreadState, Turn, TurnId, TurnStatus, Workspace, remote, visible_lines,
    visible_name,
};
use serde_json::json;
use tokio::time::{Instant, sleep, sleep_until};

use crate::args::{given, model, permissions};
use crate::pretty;
use crate::sessions::{
    Refused, asked, error, latest_turn, listed, message, open, project, requests,
};

const WAKE_WAIT: Duration = Duration::from_secs(10);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    Completed,
    Failed,
    Waits,
}

impl From<End> for ExitCode {
    fn from(end: End) -> Self {
        match end {
            End::Completed => Self::SUCCESS,
            End::Failed => Self::FAILURE,
            End::Waits => Self::from(2),
        }
    }
}

pub(crate) async fn run(
    host: &remote::Host,
    args: &[&str],
    out: &mut impl Write,
) -> Result<End, Refused> {
    let valued = [
        "--project",
        "--model",
        "--option",
        "--permissions",
        "--title",
        "--worktree",
        "--branch",
    ];
    let given = given("meta run", args, &valued, &["--detach", "--json"])?;
    let [text] = given.words("needs one message, or - to read it from standard input")?;
    let Some(chosen) = given.one("--model")? else {
        return Err(format!(
            "meta run needs --model INSTANCE/MODEL{}",
            models(host).await?
        )
        .into());
    };
    let mut model = model(chosen)?;
    model.options = given
        .all("--option")
        .map(model_option)
        .collect::<Result<_, _>>()?;
    let workspace = match (given.one("--worktree")?, given.one("--branch")?) {
        (None, None) => Workspace::Checkout,
        (Some(base), branch) => Workspace::NewWorktree {
            base: base.to_owned(),
            branch: branch.map(str::to_owned),
        },
        (None, Some(_)) => return Err("--branch goes only with --worktree BASE".to_owned().into()),
    };
    let id = remote::fresh_id("thread");
    let start = StartThread {
        text: message(text, std::io::stdin().lock())?,
        model,
        workspace,
        permissions: given
            .one("--permissions")?
            .map_or(Ok(Permissions::Supervised), permissions)?,
        message_id: None,
        thread: Some(id.clone()),
        device_calls: false,
        title: given.one("--title")?.map(str::to_owned),
        set: Default::default(),
        changes: Default::default(),
        outgoing: Default::default(),
    };
    let root = project(host, &given).await?;
    let thread = host
        .project(std::path::Path::new(&root))
        .await?
        .start(start)
        .await
        .map_err(|error| Refused::uncertain(error, &id, "meta sessions show"))?;
    let json = given.is("--json");
    if given.is("--detach") {
        let id = thread.id();
        let told = if json {
            pretty(&json!({"thread": id}))?
        } else {
            id.to_owned()
        };
        write(out, &told)?;
        return Ok(End::Completed);
    }
    Ok(follow(host, &thread, 0, json, out).await?)
}

fn model_option(text: &str) -> Result<(String, OptionValue), String> {
    match text
        .split_once('=')
        .map(|(id, value)| (id.trim(), value.trim()))
    {
        Some((id, value)) if !id.is_empty() && !value.is_empty() => Ok((
            id.to_owned(),
            match value {
                "true" => OptionValue::Toggle(true),
                "false" => OptionValue::Toggle(false),
                _ => OptionValue::Text(value.to_owned()),
            },
        )),
        _ => Err(format!("--option {text:?} is not ID=VALUE.")),
    }
}

async fn models(host: &remote::Host) -> Result<String, String> {
    Ok(host
        .providers()
        .await?
        .iter()
        .filter(|provider| provider.available)
        .flat_map(|provider| {
            let models = provider.models.iter();
            models.map(|model| format!("{}/{}", provider.instance, model.id))
        })
        .map(|model| format!("\n  {}", visible_name(&model)))
        .collect())
}

pub(crate) async fn attach(
    host: &remote::Host,
    args: &[&str],
    out: &mut impl Write,
) -> Result<End, String> {
    let given = given("meta attach", args, &[], &["--json"])?;
    let [id] = given.words("needs a thread")?;
    let (_, thread) = open(host, id).await?;
    let snapshot = thread.snapshot().await?;
    let mut turns = snapshot.turns.iter();
    let from = turns
        .find(|turn| live(turn))
        .or_else(|| latest_turn(&snapshot))
        .ok_or("This thread has no turn yet.")?;
    follow(host, &thread, from.number, given.is("--json"), out).await
}

fn write(out: &mut impl Write, text: &str) -> Result<(), String> {
    writeln!(out, "{text}")
        .and_then(|()| out.flush())
        .map_err(|e| format!("Could not write the output: {e}"))
}

fn live(turn: &Turn) -> bool {
    matches!(turn.status, TurnStatus::Queued | TurnStatus::Running)
}

fn replies(snapshot: &Snapshot) -> impl DoubleEndedIterator<Item = &ChatItem> {
    let items = snapshot.transcript.iter();
    items.filter(|item| item.kind == ItemKind::AssistantMessage && item.status.is_some())
}

struct Follow<'a, W> {
    id: &'a str,
    from: u64,
    json: bool,
    out: &'a mut W,
    said: HashSet<ItemId>,
    held: bool,
    settles: Option<Instant>,
}

async fn follow(
    host: &remote::Host,
    thread: &remote::Thread,
    from: u64,
    json: bool,
    out: &mut impl Write,
) -> Result<End, String> {
    eprintln!("Thread {}", thread.id());
    let mut follow = Follow {
        id: thread.id(),
        from,
        json,
        out,
        said: HashSet::new(),
        held: false,
        settles: None,
    };
    let mut changes = host.thread_changes().await?;
    loop {
        let (snapshot, mut events) = thread.subscribe().await?;
        follow.replies(&snapshot)?;
        loop {
            let read = async || {
                let listed = listed(host, thread.id()).await?;
                Ok((listed.thread.state, thread.snapshot().await?))
            };
            if let Some(end) = follow.standing(read).await? {
                return Ok(end);
            }
            let settles = follow
                .settles
                .unwrap_or_else(|| Instant::now() + LONGEST_WAIT);
            let lost = loop {
                tokio::select! {
                    event = events.recv() => match event.ok().flatten() {
                        Some(event) => {
                            if follow.turns_on(event.event)? {
                                break false;
                            }
                        }
                        None => break true,
                    },
                    change = changes.recv() => {
                        if change?.is_none() {
                            changes = host.thread_changes().await?;
                        }
                        break false;
                    }
                    () = sleep_until(settles) => break false,
                }
            };
            if lost {
                break;
            }
        }
        sleep(RETRY).await;
    }
}

impl<W: Write> Follow<'_, W> {
    fn turns_on(&mut self, event: AgentEvent) -> Result<bool, String> {
        match event {
            AgentEvent::ItemCompleted {
                turn,
                item,
                kind: ItemKind::AssistantMessage,
                text,
                ..
            } => {
                self.reply(turn, item, &text)?;
                Ok(false)
            }
            AgentEvent::ItemStarted {
                detail: ItemDetail::Tool { name, target, .. },
                ..
            } => {
                if !self.json {
                    eprintln!("- {}", visible_name(format!("{name} {target}").trim_end()));
                }
                Ok(false)
            }
            AgentEvent::TurnCompleted { .. }
            | AgentEvent::TurnAborted { .. }
            | AgentEvent::RequestOpened { .. } => Ok(true),
            _ => Ok(false),
        }
    }

    fn reply(&mut self, turn: TurnId, item: ItemId, text: &str) -> Result<(), String> {
        if self.json || turn.0 < self.from || text.is_empty() || !self.said.insert(item) {
            return Ok(());
        }
        write(self.out, &visible_lines(text))
    }

    fn replies(&mut self, snapshot: &Snapshot) -> Result<(), String> {
        for item in replies(snapshot) {
            self.reply(item.turn, item.id, &item.text)?;
        }
        Ok(())
    }

    async fn standing(
        &mut self,
        read: impl AsyncFn() -> Result<(Option<ThreadState>, Snapshot), String>,
    ) -> Result<Option<End>, String> {
        let secret = |snapshot: &Snapshot| {
            let mut pending = snapshot.requests.iter();
            pending.any(|pending| matches!(pending.request, Request::Secret(_)))
        };
        let asks = |state| {
            matches!(
                state,
                Some(
                    ThreadState::PendingApproval
                        | ThreadState::AwaitingInput
                        | ThreadState::NeedsYou
                )
            )
        };
        let (mut state, mut snapshot) = read().await?;
        if asks(state) && snapshot.requests.is_empty() {
            sleep(RETRY).await;
            (state, snapshot) = read().await?;
        }
        if asks(state) || secret(&snapshot) {
            return self.end(&snapshot, End::Waits).map(Some);
        }
        let running = snapshot.turns.iter().any(live);
        let busy = matches!(
            state,
            Some(
                ThreadState::SettingUp
                    | ThreadState::Connecting
                    | ThreadState::Working
                    | ThreadState::Waiting
            )
        );
        if running || busy {
            self.held = !running && state == Some(ThreadState::Waiting);
            self.settles = None;
            return Ok(None);
        }
        let failed = matches!(state, Some(ThreadState::Failed | ThreadState::Limited));
        let end = match latest_turn(&snapshot) {
            Some(turn) if turn.status == TurnStatus::Completed => End::Completed,
            None if !failed => return Ok(None),
            _ => End::Failed,
        };
        if self.held {
            let settles = *self
                .settles
                .get_or_insert_with(|| Instant::now() + WAKE_WAIT);
            if Instant::now() < settles {
                return Ok(None);
            }
        }
        self.end(&snapshot, end).map(Some)
    }

    fn end(&mut self, snapshot: &Snapshot, end: End) -> Result<End, String> {
        self.replies(snapshot)?;
        let turn = latest_turn(snapshot).map(|turn| turn.number);
        let error = error(snapshot);
        let status = match (end, &error) {
            (End::Completed, _) => "completed",
            (End::Waits, _) => "waiting",
            (End::Failed, Some(_)) => "failed",
            (End::Failed, None) => "stopped",
        };
        if self.json {
            let reply = replies(snapshot)
                .rfind(|item| Some(item.turn.0) == turn)
                .filter(|_| end == End::Completed)
                .map(|item| &item.text);
            let told = json!({
                "thread": self.id,
                "turn": turn,
                "status": status,
                "reply": reply,
                "error": error,
                "requests": requests(snapshot),
            });
            write(self.out, &pretty(&told)?)?;
            return Ok(end);
        }
        match (end, error) {
            (End::Completed, _) => {}
            (End::Waits, _) if snapshot.requests.is_empty() => eprintln!(
                "meta: a subagent or background task of this thread waits for you; see meta \
                 sessions list"
            ),
            (End::Waits, _) => {
                eprintln!("meta: the thread waits for you");
                for pending in &snapshot.requests {
                    eprintln!("{}", asked(self.id, pending));
                }
            }
            (End::Failed, Some(error)) => eprintln!("meta: {}", visible_lines(&error)),
            (End::Failed, None) => eprintln!("meta: the thread was stopped"),
        }
        Ok(end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_request_answered_elsewhere_no_longer_waits() {
        let snapshot = |status: TurnStatus| -> Snapshot {
            serde_json::from_value(json!({
                "sequence": 1, "transcript": [], "requests": [], "handoff": null, "tools": null,
                "turns": [{
                    "number": 1, "status": status, "prompt": "Hi", "started_ms": null,
                    "ended_ms": null, "files": 0, "added": 0, "removed": 0, "checkpoint": false,
                    "repositories_changed": false, "retryable": false,
                }],
                "instructions": [], "activity": {"background": []},
            }))
            .unwrap()
        };
        let asks = Some(ThreadState::AwaitingInput);
        for (later, end) in [
            ((None, TurnStatus::Completed), End::Completed),
            ((asks, TurnStatus::Completed), End::Waits),
        ] {
            let reads = std::cell::RefCell::new(vec![later, (asks, TurnStatus::Completed)]);
            let mut follow = Follow {
                id: "t",
                from: 0,
                json: true,
                out: &mut Vec::new(),
                said: HashSet::new(),
                held: false,
                settles: None,
            };
            let read = async || {
                let (state, status) = reads.borrow_mut().pop().unwrap();
                Ok((state, snapshot(status)))
            };
            assert_eq!(follow.standing(read).await, Ok(Some(end)));
        }
    }

    #[test]
    fn a_model_option_is_a_name_with_a_text_or_a_switch() {
        assert_eq!(
            model_option("effort=high").unwrap(),
            ("effort".to_owned(), OptionValue::Text("high".to_owned()))
        );
        for (text, on) in [("fast=true", true), ("fast=false", false)] {
            assert_eq!(
                model_option(text).unwrap(),
                ("fast".to_owned(), OptionValue::Toggle(on))
            );
        }
        assert!(model_option("effort").is_err() && model_option("=high").is_err());
    }
}
