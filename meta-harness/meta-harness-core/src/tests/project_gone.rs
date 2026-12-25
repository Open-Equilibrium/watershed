use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, fail, ok};
use super::thread::{SUBSCRIBE, event, follow_answering, projection, run};
use super::within;
use crate::Thread;
use crate::service::agents::until_over;

const SHELL: &str = "orchestration.subscribeShell";
const KNOWN: &str = "orchestration.getThreadLinkMetadata";
const COMMAND: &str = "orchestration.dispatchCommand";

struct Host {
    fake: Fake,
    thread: Thread,
    projects: Arc<Mutex<Vec<&'static str>>>,
    silent: Arc<AtomicBool>,
    held: Arc<AtomicBool>,
}

fn shell(projects: &[&str]) -> Value {
    let projects: Vec<_> = projects.iter().map(|id| json!({"id": id})).collect();
    json!({"kind": "snapshot", "snapshot": {"projects": projects, "threads": [{"id": "thread-1"}]}})
}

fn removed(project: &str) -> Value {
    json!({"kind": "project.removed", "projectId": project})
}

fn answers(
    projects: Arc<Mutex<Vec<&'static str>>>,
    silent: Arc<AtomicBool>,
    held: Arc<AtomicBool>,
) -> impl Fn(&str, &Value, &str) -> Vec<Message> {
    move |tag, _, id| match tag {
        SHELL if held.load(Ordering::SeqCst) => Vec::new(),
        SHELL => vec![chunk(id, vec![shell(&projects.lock().unwrap())])],
        KNOWN if silent.swap(false, Ordering::SeqCst) => {
            vec![fail(
                id,
                json!({"_tag": "Fail", "error": {"message": "busy"}}),
            )]
        }
        KNOWN => vec![ok(id, json!({"thread-1": {"projectId": "p"}}))],
        _ => vec![ok(id, json!({}))],
    }
}

impl Host {
    async fn with_a_new_thread() -> Self {
        let projects = Arc::new(Mutex::new(vec!["p", "other"]));
        let silent = Arc::new(AtomicBool::default());
        let held = Arc::new(AtomicBool::default());
        let mut made = projection(json!({"runs": [run("r1", 1, "running", "m")]}));
        made["thread"]["projectId"] = json!("p");
        let answers = answers(projects.clone(), silent.clone(), held.clone());
        let (fake, thread) = follow_answering(made, 0, answers).await;
        Self {
            fake,
            thread,
            projects,
            silent,
            held,
        }
    }

    fn delete_project(&self) {
        *self.projects.lock().unwrap() = vec!["other"];
    }

    fn abort(&self) {
        let aborted = event(1, "run.updated", run("r1", 1, "failed", "m"));
        self.fake.push(SUBSCRIBE, vec![aborted]);
    }

    fn tell(&self) {
        self.fake.push(SHELL, vec![removed("p")]);
    }

    async fn seen_gone(&self, order: &str, steps: impl AsyncFnOnce()) {
        let steps = async {
            self.fake.received(SHELL, 1).await;
            steps().await;
        };
        let gone = async { tokio::join!(self.thread.gone(), steps) };
        within(order, gone).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_gone_with_its_project_in_whatever_order_t3_tells_it() {
    let host = Host::with_a_new_thread().await;
    let told_first = async || {
        host.delete_project();
        host.tell();
        host.abort();
    };
    host.seen_gone("project deleted, turn aborted", told_first)
        .await;

    let host = Host::with_a_new_thread().await;
    let aborted_first = async || {
        host.delete_project();
        host.abort();
        host.tell();
    };
    host.seen_gone("turn aborted, project deleted", aborted_first)
        .await;

    let host = Host::with_a_new_thread().await;
    let no_word_of_the_thread = async || {
        host.delete_project();
        host.tell();
    };
    host.seen_gone("no event of the thread", no_word_of_the_thread)
        .await;

    let host = Host::with_a_new_thread().await;
    let no_word_at_all = async || {
        host.delete_project();
        host.fake
            .answer(ok(&host.fake.request_id(SHELL), json!({})));
    };
    host.seen_gone("no event at all, only a new list", no_word_at_all)
        .await;

    let host = Host::with_a_new_thread().await;
    host.delete_project();
    host.seen_gone("deleted before anyone looked", async || {})
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_stays_while_t3_still_has_its_project_and_is_asked_for_until_t3_answers() {
    let host = Host::with_a_new_thread().await;
    let outdated = async {
        host.fake.received(SHELL, 1).await;
        host.tell();
        host.fake.received(KNOWN, 1).await;
        host.fake.received(SHELL, 2).await;
    };
    tokio::select! {
        () = host.thread.gone() => panic!("T3 still has the project"),
        () = outdated => {}
    }

    host.silent.store(true, Ordering::SeqCst);
    host.delete_project();
    host.tell();
    within("the second answer", host.thread.gone()).await;
    assert_eq!(host.fake.payloads(KNOWN).len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_thread_whose_project_is_deleted_is_deleted_after_it() {
    let projects = Arc::new(Mutex::new(vec!["p"]));
    let fake = Fake::start(answers(projects.clone(), Arc::default(), Arc::default())).await;
    let client = fake.client().await;
    let delete = async |id: &str| {
        crate::host::delete_without_project(&client, id)
            .await
            .unwrap();
    };
    delete("thread-1").await;
    projects.lock().unwrap().clear();
    delete("thread-2").await;
    assert_eq!(fake.payloads(COMMAND), Vec::<Value>::new());
    delete("thread-1").await;
    let sent = fake.payloads(COMMAND);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["type"], "thread.delete");
    assert_eq!(sent[0]["threadId"], "thread-1");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_threads_can_be_read_once_a_turn_ended_while_they_were_being_read() {
    let host = Host::with_a_new_thread().await;
    let (_, events) = host.thread.subscribe();
    let turn_ends = async {
        host.fake.received(SHELL, 1).await;
        host.held.store(true, Ordering::SeqCst);
        host.fake
            .answer(ok(&host.fake.request_id(SHELL), json!({})));
        host.fake.received(SHELL, 2).await;
        host.held.store(false, Ordering::SeqCst);
        host.abort();
    };
    let over = async { tokio::join!(until_over(&host.thread, events), turn_ends).0 };
    let over = within("the end of the turn", over).await;
    assert_eq!(over.ended, Some(1));
    let mut list = shell(&["p", "other"]);
    list["snapshot"]["threads"][0]["projectId"] = json!("p");
    host.fake
        .answer(chunk(&host.fake.request_id(SHELL), vec![list]));
    within("the list of threads", host.thread.project_scripts())
        .await
        .unwrap();
}
