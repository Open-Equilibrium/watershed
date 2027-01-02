use std::path::Path;
use std::time::Duration;

use meta_harness_core::{
    HostThread, ItemKind, Outgoing, PendingRequest, Question, Request, Snapshot, ThreadState, Turn,
    TurnStatus, remote, visible_lines, visible_name,
};
use serde_json::{Value, json};

use crate::args::{Given, folder, given};
use crate::{USAGE, pretty};

const MESSAGES: usize = 10;
const LOOKS: usize = 100;
const LOOK: Duration = Duration::from_millis(100);
const LONGEST_MESSAGE: u64 = 1024 * 1024;

const UNCONFIRMED: u8 = 3;

#[derive(Debug)]
pub(crate) struct Refused {
    pub text: String,
    pub code: u8,
}

impl Refused {
    pub fn uncertain(error: String, id: &str, check: &str) -> Self {
        if remote::answer_lost(&error) {
            Self {
                text: format!("{error} Check {id} with {check} before trying again."),
                code: UNCONFIRMED,
            }
        } else {
            error.into()
        }
    }
}

impl From<String> for Refused {
    fn from(text: String) -> Self {
        Self { text, code: 1 }
    }
}

pub(crate) fn message(text: &str, input: impl std::io::Read) -> Result<String, String> {
    use std::io::Read as _;
    let text = if text == "-" {
        let mut read = String::new();
        input
            .take(LONGEST_MESSAGE + 1)
            .read_to_string(&mut read)
            .map_err(|e| format!("Could not read the message from standard input: {e}"))?;
        if read.len() as u64 > LONGEST_MESSAGE {
            return Err("The message is longer than 1 MiB.".to_owned());
        }
        read
    } else {
        text.to_owned()
    };
    if text.trim().is_empty() {
        return Err("The message is empty.".to_owned());
    }
    Ok(text)
}

pub(crate) async fn sessions(host: &remote::Host, args: &[&str]) -> Result<String, Refused> {
    let told = match args {
        ["list", rest @ ..] => list(host, rest).await,
        ["show", rest @ ..] => show(host, rest).await,
        ["send", rest @ ..] => {
            let given = given("meta sessions send", rest, &[], &["--steer", "--json"])?;
            let [id, text] = given.words("needs a thread and a message")?;
            let text = message(text, std::io::stdin().lock())?;
            let (_, thread) = open(host, id).await?;
            let before = heard(&thread.snapshot().await?);
            let sent = thread.send_with(&text, given.is("--steer"), Outgoing::default());
            let shown = async || Ok(heard(&thread.snapshot().await?) != before);
            confirmed(id, sent.await, shown, LOOK).await?;
            told(&given, id, "Sent.")
        }
        ["answer", rest @ ..] => {
            let given = given("meta sessions answer", rest, &[], &["--json"])?;
            let [id, request, answers @ ..] = &given.words[..] else {
                return Err(
                    "meta sessions answer needs a thread, a request and an answer"
                        .to_owned()
                        .into(),
                );
            };
            let (_, thread) = open(host, id).await?;
            let answered = answer(&thread, request, answers).await;
            let closed = async || {
                let open = thread.snapshot().await?.requests;
                Ok(!open.iter().any(|open| open.id.0 == *request))
            };
            confirmed(id, answered, closed, LOOK).await?;
            told(&given, id, "Answered.")
        }
        ["stop", rest @ ..] => {
            let given = given("meta sessions stop", rest, &[], &["--json"])?;
            let [id] = given.words("needs a thread")?;
            let (_, thread) = open(host, id).await?;
            thread.stop().await?;
            told(&given, id, "Stopped.")
        }
        _ => Err(format!("unknown sessions command\n{USAGE}")),
    };
    told.map_err(Into::into)
}

fn heard(snapshot: &Snapshot) -> (usize, usize) {
    let items = snapshot.transcript.iter();
    let messages = items.filter(|item| item.kind == ItemKind::UserMessage);
    (snapshot.turns.len(), messages.count())
}

async fn confirmed(
    thread: &str,
    done: Result<(), String>,
    shown: impl AsyncFn() -> Result<bool, String>,
    pace: Duration,
) -> Result<(), Refused> {
    let mut lost = None;
    match done {
        Err(error) if remote::answer_lost(&error) || error.contains("closed the connection") => {
            lost = Some(error)
        }
        done => done?,
    }
    for _ in 0..LOOKS {
        if lost.is_some() {
            break;
        }
        match shown().await {
            Ok(true) => return Ok(()),
            Ok(false) => tokio::time::sleep(pace).await,
            Err(error) => lost = Some(error),
        }
    }
    let why = lost.unwrap_or_else(|| "The thread does not show it yet".to_owned());
    Err(Refused {
        text: format!(
            "{why}; it may have arrived. Look with meta sessions show {thread} before you try \
             again."
        ),
        code: UNCONFIRMED,
    })
}

fn told(given: &Given<'_>, thread: &str, text: &str) -> Result<String, String> {
    if given.is("--json") {
        return pretty(&json!({"thread": thread}));
    }
    Ok(text.to_owned())
}

pub(crate) async fn listed(host: &remote::Host, id: &str) -> Result<HostThread, String> {
    host.threads()
        .await?
        .into_iter()
        .find(|listed| listed.thread.id == id)
        .ok_or_else(|| format!("This host has no thread {id:?}; meta sessions list prints them."))
}

pub(crate) async fn open(
    host: &remote::Host,
    id: &str,
) -> Result<(HostThread, remote::Thread), String> {
    let listed = listed(host, id).await?;
    let project = host.project(Path::new(&listed.root)).await?;
    Ok((listed, project.open(id).await?))
}

pub(crate) async fn project(host: &remote::Host, given: &Given<'_>) -> Result<String, String> {
    let named = folder(given.one("--project")?.unwrap_or("."))?;
    let projects = host.projects().await?.into_iter();
    let holding = projects.filter_map(|project| {
        let resolved = folder(&project.root).unwrap_or_else(|_| project.root.clone());
        let holds = Path::new(&named).starts_with(&resolved);
        holds.then_some((resolved.len(), project.root))
    });
    Ok(holding
        .max_by_key(|(length, _)| *length)
        .map_or(named, |(_, root)| root))
}

async fn list(host: &remote::Host, args: &[&str]) -> Result<String, String> {
    let given = given("meta sessions list", args, &["--project"], &["--json"])?;
    let [] = given.words("takes no name, only --project PATH")?;
    let root = match given.one("--project")? {
        Some(_) => Some(project(host, &given).await?),
        None => None,
    };
    let threads = host.threads().await?.into_iter().filter(|listed| {
        !listed.thread.archived && root.as_ref().is_none_or(|root| *root == listed.root)
    });
    if given.is("--json") {
        return pretty(&threads.map(|listed| summary(&listed)).collect::<Vec<_>>());
    }
    Ok(threads
        .map(|listed| {
            format!(
                "{}  {:<14}  {}",
                listed.thread.id,
                state_word(listed.thread.state).replace('_', " "),
                visible_name(&listed.thread.title)
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

pub(crate) fn state_word(state: Option<ThreadState>) -> String {
    state
        .and_then(|state| serde_json::to_value(state).ok())
        .and_then(|word| word.as_str().map(str::to_owned))
        .unwrap_or_else(|| "idle".to_owned())
}

fn summary(listed: &HostThread) -> Value {
    let thread = &listed.thread;
    json!({
        "thread": thread.id,
        "title": thread.title,
        "project": listed.root,
        "state": state_word(thread.state),
        "branch": thread.branch,
        "worktree": thread.worktree,
        "updated_ms": thread.updated_ms,
    })
}

async fn show(host: &remote::Host, args: &[&str]) -> Result<String, String> {
    let given = given("meta sessions show", args, &["--messages"], &["--json"])?;
    let [id] = given.words("needs a thread")?;
    let count = match given.one("--messages")? {
        Some(count) => count
            .parse()
            .map_err(|_| format!("{count:?} is not a number."))?,
        None => MESSAGES,
    };
    let (listed, thread) = open(host, id).await?;
    let (snapshot, model, permissions) =
        tokio::try_join!(thread.snapshot(), thread.model(), thread.permissions())?;
    let model = model.map(|model| format!("{}/{}", model.instance, model.model));
    let permissions = permissions.map(|permissions| permissions.mode());
    let spoken: Vec<_> = snapshot
        .transcript
        .iter()
        .filter_map(|item| match item.kind {
            ItemKind::UserMessage => Some(("user", item)),
            ItemKind::AssistantMessage => Some(("assistant", item)),
            _ => None,
        })
        .collect();
    let latest = &spoken[spoken.len().saturating_sub(count)..];
    let error = error(&snapshot);
    if given.is("--json") {
        let mut shown = summary(&listed);
        shown["model"] = json!(model);
        shown["permissions"] = json!(permissions);
        shown["error"] = json!(error);
        shown["requests"] = requests(&snapshot);
        shown["messages"] = latest
            .iter()
            .map(|(role, item)| {
                json!({"role": role, "turn": item.turn, "text": item.text, "at_ms": item.at_ms})
            })
            .collect();
        return pretty(&shown);
    }
    let mut lines = vec![
        visible_name(&listed.thread.title),
        [
            Some(state_word(listed.thread.state).replace('_', " ")),
            model,
            permissions.map(str::to_owned),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("  "),
        visible_name(&match &listed.thread.worktree {
            Some(worktree) => worktree.to_string_lossy(),
            None => listed.root.as_str().into(),
        }),
    ];
    lines.extend(error.map(|error| format!("Error: {}", visible_lines(&error))));
    lines.extend(snapshot.requests.iter().map(|request| asked(id, request)));
    for (role, item) in latest {
        lines.push(format!("\n[{role}]\n{}", visible_lines(&item.text)));
    }
    Ok(lines.join("\n"))
}

pub(crate) fn latest_turn(snapshot: &Snapshot) -> Option<&Turn> {
    let moved = |turn: &Turn| {
        let mut items = snapshot.transcript.iter();
        turn.status == TurnStatus::Aborted
            && !items.any(|item| item.kind == ItemKind::UserMessage && item.turn.0 == turn.number)
    };
    let mut turns = snapshot.turns.iter();
    turns.rfind(|turn| !moved(turn)).or(snapshot.turns.last())
}

pub(crate) fn error(snapshot: &Snapshot) -> Option<String> {
    let turn = latest_turn(snapshot);
    if turn.is_some_and(|turn| turn.status != TurnStatus::Aborted) {
        return None;
    }
    if let Some(failure) = &snapshot.activity.failure {
        return Some(match &failure.detail {
            Some(detail) => format!("{} {}", &*failure.message, &**detail),
            None => failure.message.to_string(),
        });
    }
    snapshot
        .transcript
        .iter()
        .rfind(|item| {
            item.kind == ItemKind::Error && turn.is_some_and(|turn| turn.number == item.turn.0)
        })
        .map(|item| item.text.clone())
}

pub(crate) fn requests(snapshot: &Snapshot) -> Value {
    let one = |pending: &PendingRequest| match &pending.request {
        Request::Approval {
            kind,
            prompt,
            reason,
            options,
        } => json!({
            "request": pending.id,
            "asks": "approval",
            "kind": kind,
            "prompt": prompt,
            "reason": reason,
            "answers": options.iter().filter(|option| !option.for_project()).map(|option| {
                json!({"answer": option.decision, "label": option.label, "warning": option.warning})
            }).collect::<Vec<_>>(),
        }),
        Request::Questions(questions) => json!({
            "request": pending.id,
            "asks": "questions",
            "questions": questions.iter().map(|question| json!({
                "header": question.header,
                "question": question.question,
                "answers": question.options.iter().map(|(label, about)| {
                    json!({"answer": label, "description": about})
                }).collect::<Vec<_>>(),
                "several": question.multi_select,
                "own_words": question.custom,
            })).collect::<Vec<_>>(),
        }),
        Request::Secret(secret) => json!({
            "request": pending.id,
            "asks": "secret",
            "label": secret.label,
            "reason": secret.reason,
        }),
    };
    snapshot.requests.iter().map(one).collect()
}

pub(crate) fn asked(thread: &str, pending: &PendingRequest) -> String {
    let mut lines = Vec::new();
    let mut option = |word: &str, about: &str| {
        lines.push(format!("  {}: {}", visible_name(word), visible_name(about)));
    };
    let (asks, answers) = match &pending.request {
        Request::Approval {
            prompt,
            reason,
            options,
            ..
        } => {
            for given in options.iter().filter(|option| !option.for_project()) {
                let warning = given.warning.as_deref().unwrap_or_default();
                option(
                    &given.decision,
                    format!("{} {warning}", given.label).trim_end(),
                );
            }
            let reason = reason.as_deref().map(|reason| format!("\n{reason}"));
            (
                format!("Approval: {prompt}{}", reason.unwrap_or_default()),
                "ANSWER".to_owned(),
            )
        }
        Request::Questions(questions) => {
            for question in questions {
                option("Question", &question.question);
                for (label, about) in &question.options {
                    option(label, about);
                }
            }
            (
                "Questions, one answer each in this order; several options as \"A,B\", or as \
                 '[\"A\",\"B\"]' where a label holds a comma"
                    .to_owned(),
                vec!["ANSWER"; questions.len()].join(" "),
            )
        }
        Request::Secret(secret) => {
            return format!(
                "Secret: {}\n{}\nEnter it in Liquid.",
                visible_name(&secret.label),
                visible_lines(&secret.reason)
            );
        }
    };
    format!(
        "{}\n{}\nAnswer with: meta sessions answer {thread} {} {answers}",
        visible_lines(&asks),
        lines.join("\n"),
        visible_name(&pending.id.0)
    )
}

async fn answer(thread: &remote::Thread, id: &str, answers: &[&str]) -> Result<(), String> {
    let snapshot = thread.snapshot().await?;
    let pending = snapshot
        .requests
        .iter()
        .find(|pending| pending.id.0 == id)
        .ok_or_else(|| {
            format!("This thread waits for no request {id:?}; it may have its answer already.")
        })?;
    match &pending.request {
        Request::Approval { options, .. } => {
            let [decision] = answers else {
                return Err("An approval takes one answer.".to_owned());
            };
            let chosen = options.iter().find(|option| option.decision == *decision);
            match chosen {
                Some(option) if option.for_project() => Err(
                    "A tool is always allowed in a project only from the thread's Chat in Liquid."
                        .to_owned(),
                ),
                Some(_) => thread.respond(&pending.id, decision).await,
                None => Err(format!(
                    "{decision:?} does not answer this approval.\n{}",
                    asked(thread.id(), pending)
                )),
            }
        }
        Request::Questions(questions) => {
            if questions.len() != answers.len() {
                return Err(format!(
                    "This request takes {} answers, one for each question.",
                    questions.len()
                ));
            }
            let answers = questions
                .iter()
                .zip(answers)
                .map(|(question, given)| Ok((question.id.clone(), chosen(question, given)?)))
                .collect::<Result<Vec<_>, String>>()?;
            thread.answer(&pending.id, &answers).await
        }
        Request::Secret(_) => Err("This request asks for a secret; enter it in Liquid.".to_owned()),
    }
}

fn chosen(question: &Question, given: &str) -> Result<Vec<String>, String> {
    let option = |text: &str| {
        let mut labels = question.options.iter().map(|(label, _)| label);
        labels.find(|label| label.trim() == text.trim()).cloned()
    };
    let one = |text: &str| {
        option(text).or_else(|| {
            let own = question.custom && !text.trim().is_empty();
            own.then(|| text.to_owned())
        })
    };
    let listed = serde_json::from_str::<Vec<String>>(given);
    let answers = match listed.ok().filter(|_| question.multi_select) {
        Some(listed) => listed.iter().map(|text| one(text)).collect(),
        None if question.multi_select => {
            let mut read = readings(given, &option);
            if read.len() > 1 {
                return Err(format!(
                    "{given:?} can mean several choices; give the options as a JSON list, such \
                     as '[\"A\",\"B\"]'."
                ));
            }
            read.pop().or_else(|| one(given).map(|answer| vec![answer]))
        }
        None => one(given).map(|answer| vec![answer]),
    };
    answers
        .filter(|answers| !answers.is_empty())
        .ok_or_else(|| {
            format!(
                "{given:?} is no answer to {:?}: {}.",
                question.question,
                question
                    .options
                    .iter()
                    .map(|(label, _)| format!("{label:?}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
}

fn readings(given: &str, option: &impl Fn(&str) -> Option<String>) -> Vec<Vec<String>> {
    let mut read: Vec<_> = option(given).into_iter().map(|label| vec![label]).collect();
    for (comma, _) in given.match_indices(',') {
        if let Some(first) = option(&given[..comma]) {
            let rest = readings(&given[comma + 1..], option).into_iter();
            read.extend(rest.map(|rest| [vec![first.clone()], rest].concat()));
        }
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_takes_its_options_and_own_words_only_where_it_allows_them() {
        let options = ["Blue", "Red, warm", "Green"];
        let mut question = Question {
            id: "colour".to_owned(),
            header: "Colour".to_owned(),
            question: "Which?".to_owned(),
            options: options
                .map(|label| (label.to_owned(), String::new()))
                .into(),
            multi_select: false,
            custom: false,
        };
        assert_eq!(chosen(&question, " Blue ").unwrap(), ["Blue"]);
        assert_eq!(chosen(&question, "Red, warm").unwrap(), ["Red, warm"]);
        assert!(chosen(&question, "Blue,Green").is_err());
        assert!(chosen(&question, "Pink").unwrap_err().contains("\"Green\""));
        question.multi_select = true;
        assert_eq!(chosen(&question, "Blue, Green").unwrap(), ["Blue", "Green"]);
        assert!(chosen(&question, "Blue,Pink").is_err());
        for both in ["Red, warm,Blue", "[\"Red, warm\",\"Blue\"]"] {
            assert_eq!(chosen(&question, both).unwrap(), ["Red, warm", "Blue"]);
        }
        assert!(chosen(&question, "[\"Blue\",\"Pink\"]").is_err());
        assert!(chosen(&question, "[]").is_err());
        question.custom = true;
        assert_eq!(chosen(&question, "Blue,Pink").unwrap(), ["Blue,Pink"]);
        assert!(chosen(&question, " ").is_err());
        assert_eq!(
            chosen(&question, "Red, warm,Blue").unwrap(),
            ["Red, warm", "Blue"]
        );
        assert_eq!(
            chosen(&question, "[\"Blue\",\"Pink, pale\"]").unwrap(),
            ["Blue", "Pink, pale"]
        );
        question
            .options
            .push(("Blue,Green".to_owned(), String::new()));
        let error = chosen(&question, "Blue,Green").unwrap_err();
        assert!(error.contains("JSON"), "{error}");
    }

    #[tokio::test]
    async fn what_a_thread_never_shows_is_unconfirmed_and_a_refusal_is_not() {
        let now = Duration::ZERO;
        let gone = || "Meta-Harness closed the connection".to_owned();
        let seen = confirmed("t", Ok(()), async || Ok(true), now).await;
        assert!(seen.is_ok());
        for unsure in [
            confirmed("t", Ok(()), async || Ok(false), now).await,
            confirmed("t", Ok(()), async || Err("No thread.".to_owned()), now).await,
            confirmed("t", Err(gone()), async || Ok(false), now).await,
            confirmed("t", Err("T3 did not answer in time. The outcome is unknown. The call was not sent again.".to_owned()), async || Ok(true), now).await,
        ] {
            let unsure = unsure.unwrap_err();
            assert_eq!(unsure.code, 3);
            assert!(unsure.text.contains("meta sessions show t"), "{unsure:?}");
        }
        let cut = "T3 closed the connection before it answered; the call was not sent again";
        for check in ["meta sessions show", "meta schedule list"] {
            let lost = Refused::uncertain(cut.to_owned(), "item-42", check);
            assert_eq!(lost.code, 3);
            assert!(lost.text.contains("item-42"));
            assert_eq!(
                Refused::uncertain("No.".to_owned(), "item-42", check).code,
                1
            );
        }
        let cut = confirmed("t", Err(cut.to_owned()), async || Ok(true), now).await;
        assert_eq!(cut.unwrap_err().code, 3);
        let refused = confirmed("t", Err("No.".to_owned()), async || Ok(true), now).await;
        assert_eq!(refused.unwrap_err().code, 1);
    }

    #[test]
    fn a_message_comes_from_the_argument_or_standard_input_and_is_never_cut() {
        assert_eq!(message("Hi", &b""[..]).unwrap(), "Hi");
        assert_eq!(message("-", &b"Two\nlines\n"[..]).unwrap(), "Two\nlines\n");
        let long = vec![b'a'; 1024 * 1024 + 1];
        for (text, input) in [("-", &long[..]), ("-", b" \n"), (" ", b""), ("-", b"\xff")] {
            assert!(message(text, input).is_err());
        }
    }
}
