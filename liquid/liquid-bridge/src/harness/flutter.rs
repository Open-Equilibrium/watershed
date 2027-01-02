use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, PoisonError, Weak};
use std::time::Duration;

use flutter_rust_bridge::for_generated::{DartAbi, SseSerializer, rust_auto_opaque_encode};

use liquid_channel::{Failure, Request};
use liquid_core::{
    Actor, AgentProfileId, AppRuntime, BlockId, Cell, Changed, Created, DiffLine, Error, FieldId,
    HeldLink, LIQUID_AI, ModelFailure, ModelState, Origin, Progress, Unopened, Workspace,
    ignoring_spaces, patch_lines,
};
use liquid_storage::Sqlite;
use serde_json::{Map, Value, json};

use crate::api::diff_lines::BridgeDiffLines;
use crate::api::replica::{BridgeUnopened, LiquidWorkspace};
use crate::fake_model::FakeModel;
use crate::frb_generated::{MoiArc, SseEncode};
use crate::keys::{DATABASE_FILE, Keys};
use crate::message::message;
use crate::opening::{SessionLock, refuse_half_deleted};
use crate::replica_store::Replica;
use crate::state::{Inner, LINKS, locked, state_of};

struct Given([u8; 32]);

impl Keys for Given {
    fn read(&self, _: &str) -> Result<Option<[u8; 32]>, String> {
        Ok(Some(self.0))
    }

    fn write(&self, _: &str, _: &[u8; 32]) -> Result<(), String> {
        Ok(())
    }

    fn delete(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

const EXTERNAL_TYPED_DATA: i32 = 8;
const COMPUTER: &str = "Test Mac";

type Post = unsafe extern "C" fn(i64, *mut DartAbi) -> bool;

unsafe extern "C" {
    fn store_dart_post_cobject(post: Post);
}

#[derive(Default)]
struct Mail {
    boxes: Mutex<HashMap<i64, VecDeque<Vec<u8>>>>,
    arrived: Condvar,
}

static MAIL: LazyLock<Mail> = LazyLock::new(Mail::default);

unsafe extern "C" fn keep(port: i64, message: *mut DartAbi) -> bool {
    let message = unsafe { &*message };
    assert_eq!(message.ty as i32, EXTERNAL_TYPED_DATA, "bytes for Dart");
    let bytes = unsafe {
        let sent = message.value.as_external_typed_data;
        let length = usize::try_from(sent.length).expect("a length");
        let bytes = std::slice::from_raw_parts(sent.data, length).to_vec();
        (sent.callback)(sent.data.cast(), sent.peer);
        bytes
    };
    keep_for(port, bytes);
    true
}

fn keep_for(port: i64, bytes: Vec<u8>) {
    locked(&MAIL.boxes)
        .entry(port)
        .or_default()
        .push_back(bytes);
    MAIL.arrived.notify_all();
}

fn hand_over(bytes: &[u8]) -> *mut u8 {
    let mut parcel = (bytes.len() as u64).to_ne_bytes().to_vec();
    parcel.extend_from_slice(bytes);
    Box::into_raw(parcel.into_boxed_slice()).cast()
}

struct Opened {
    state: Weak<Mutex<Inner>>,
    model: Weak<FakeModel>,
}

#[derive(Default)]
struct Workspaces {
    pending: HashMap<i64, Arc<FakeModel>>,
    opened: HashMap<i64, Opened>,
}

static WORKSPACES: LazyLock<Mutex<Workspaces>> = LazyLock::new(Mutex::default);

#[cfg_attr(not(test), unsafe(no_mangle))]
pub extern "C" fn liquid_test_port() -> i64 {
    static PORTS: AtomicI64 = AtomicI64::new(-1);
    unsafe { store_dart_post_cobject(keep) };
    PORTS.fetch_sub(1, Ordering::Relaxed)
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub extern "C" fn liquid_test_take(port: i64, millis: u64) -> *mut u8 {
    let empty = |boxes: &mut HashMap<i64, VecDeque<Vec<u8>>>| !boxes.contains_key(&port);
    let (mut boxes, _) = MAIL
        .arrived
        .wait_timeout_while(locked(&MAIL.boxes), Duration::from_millis(millis), empty)
        .unwrap_or_else(PoisonError::into_inner);
    let Some(mail) = boxes.get_mut(&port) else {
        return std::ptr::null_mut();
    };
    let bytes = mail.pop_front().unwrap_or_default();
    if mail.is_empty() {
        boxes.remove(&port);
    }
    hand_over(&bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn liquid_test_arrived() -> i64 {
    let boxes = locked(&MAIL.boxes);
    boxes.keys().copied().find(|port| *port > 0).unwrap_or(0)
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn liquid_test_free(parcel: *mut u8) {
    unsafe {
        let length = parcel.cast::<u64>().read_unaligned() as usize + size_of::<u64>();
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
            parcel, length,
        )));
    }
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn liquid_test_ask(port: i64, asked: *const u8, length: usize) {
    let answer = match ask(port, unsafe { std::slice::from_raw_parts(asked, length) }) {
        Ok(answer) => json!({ "answer": answer }),
        Err(error) => json!({ "error": error }),
    };
    keep_for(port, answer.to_string().into_bytes());
}

fn ask(port: i64, asked: &[u8]) -> Result<Value, String> {
    let mut asked: Map<String, Value> =
        serde_json::from_slice(asked).map_err(|error| error.to_string())?;
    if let Some(told) = asked.remove("model") {
        let mut workspaces = locked(&WORKSPACES);
        let model = if let Some(opened) = workspaces.opened.get(&port) {
            opened
                .model
                .upgrade()
                .ok_or("the Workspace opened without a model")?
        } else {
            let new = || FakeModel::new(ModelState::Missing);
            Arc::clone(workspaces.pending.entry(port).or_insert_with(new))
        };
        drop(workspaces);
        tell(&model, &told)?;
        return Ok(Value::Null);
    }
    if let Some(Value::String(folder)) = asked.remove("delete") {
        let key = asked.remove("key").ok_or("no key")?;
        let key = serde_json::from_value(key).map_err(|error| error.to_string())?;
        let removed =
            asked["removed"]
                .as_str()
                .map(|workspace| crate::api::replica::BridgeCleanup {
                    workspace: workspace.to_owned(),
                    store: asked
                        .get("store")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                });
        let pending =
            LiquidWorkspace::delete_older_with(Path::new(&folder), &Given(key), removed.as_ref())?;
        return Ok(pending.map_or(Value::Null, |task| json!([task.workspace, task.store])));
    }
    if let Some(Value::String(patch)) = asked.remove("lines") {
        let lines = patch_lines(&patch);
        return Ok(json!([
            lines_told(&lines),
            lines_told(&ignoring_spaces(&lines))
        ]));
    }
    let state = locked(&WORKSPACES)
        .opened
        .get(&port)
        .and_then(|opened| opened.state.upgrade());
    let state = state.filter(|inner| !locked(inner).closing);
    let state = state.ok_or("the Workspace is closed")?;
    let life = locked(&state).life.clone();
    let workspace = LiquidWorkspace::shared(state, life);
    if asked.contains_key("window") {
        return Ok(json!(
            rust_auto_opaque_encode::<_, MoiArc<_>>(workspace)
                .sse_encode_raw()
                .0
        ));
    }
    if let Some(day) = asked.remove("week") {
        let day = day.as_i64().ok_or("no day")?;
        state_of(&workspace.inner)?.workspace.begin_weeks(day);
        return Ok(Value::Null);
    }
    if let Some(mutation) = asked.remove("person") {
        let mutation = serde_json::from_value(mutation).map_err(|error| error.to_string())?;
        let done = workspace.done(mutation)?;
        let row = match done.created {
            Some(Created::Row(row)) => Some(row),
            _ => None,
        };
        return Ok(json!({ "action": done.action, "row": row }));
    }
    if let Some(received) = asked.remove("outside") {
        let received: (BlockId, Vec<(FieldId, Cell)>) =
            serde_json::from_value(received).map_err(|error| error.to_string())?;
        let mut inner = state_of(&workspace.inner)?;
        let done = inner.workspace.receive_row(&received.0, &received.1);
        let (row, mut changed) = done.map_err(message)?;
        changed.push(Changed::Asks);
        inner.notify(&changed);
        return Ok(json!({ "row": row }));
    }
    if let Some(host) = asked.remove("links") {
        let text = |key: &str| host.get(key).and_then(Value::as_str);
        let host = text("host").ok_or("no host")?;
        let held = HeldLink {
            address: host.to_owned(),
            link: text("over").ok_or("no link")?.to_owned(),
        };
        return linking(&workspace, |known| {
            known.link_host(host, &held, text("name").unwrap_or(host), text("liq"))
        });
    }
    if let Some(host) = asked.remove("local") {
        let host = host.as_str().ok_or("no host")?;
        return linking(&workspace, |known| known.local_host(host));
    }
    if let Some(link) = asked.remove("unlinks") {
        let link = link.as_str().ok_or("no link")?;
        return linking(&workspace, |known| known.unlink_host(link).map(|()| true));
    }
    if let Some(Value::String(here)) = asked.remove("here") {
        crate::threads::set_host(here);
        return Ok(Value::Null);
    }
    if let Some(shown) = asked.remove("without_table") {
        let (page, view) = serde_json::from_value(shown).map_err(|error| error.to_string())?;
        let mut inner = state_of(&workspace.inner)?;
        let done = inner.workspace.show_without_table(&page, &view);
        done.map_err(|error| format!("{error:?}"))?;
        inner.notify(&[Changed::Views(page)]);
        return Ok(Value::Null);
    }
    let request: Request = asked
        .remove("agent")
        .map(serde_json::from_value)
        .ok_or("neither person nor agent")?
        .map_err(|error| error.to_string())?;
    let run = asked.get("run").and_then(Value::as_str).map(str::to_owned);
    state_of(&workspace.inner)?.workspace.in_turn(run);
    if let Some(link) = asked.get("over") {
        let link = link.as_str().ok_or("no link")?;
        return agent(&workspace, request, |known, thread, _| {
            known.linked_agent_actor(link, thread)
        })
        .map_err(|failure| failure.error);
    }
    let host = asked.get("host").and_then(Value::as_str);
    let host = host.unwrap_or(super::AGENT_HOST);
    let profile = asked.get("profile").and_then(Value::as_str);
    let profile = AgentProfileId::new(profile.unwrap_or(LIQUID_AI));
    agent(&workspace, request, |known, thread, changed| {
        known.agent_actor(host, thread, Some(&profile), changed)
    })
    .map_err(|failure| failure.error)
}

fn lines_told(lines: &[DiffLine]) -> Value {
    let told = BridgeDiffLines::of(lines);
    json!([
        told.text,
        told.ends,
        told.before,
        told.after,
        told.widest,
        told.columns
    ])
}

fn linking(
    workspace: &LiquidWorkspace,
    change: impl FnOnce(&mut Workspace<Replica>) -> Result<bool, Error>,
) -> Result<Value, String> {
    let mut inner = state_of(&workspace.inner)?;
    let done = change(&mut inner.workspace).map_err(message)?;
    inner.notify(&LINKS);
    Ok(json!(done))
}

fn tell(model: &FakeModel, told: &Value) -> Result<(), String> {
    let number = |key: &str| told[key].as_u64().unwrap_or_default();
    if let Some(sure) = told["sure"].as_u64() {
        let sure = u8::try_from(sure).ok().filter(|sure| *sure <= 100);
        *locked(&model.sure) = sure.ok_or("the model is at most 100 % sure")?;
    }
    if let Some(fails) = told.get("fails") {
        *locked(&model.failure) = failure(fails);
    }
    if let Some(next) = told["next"].as_array() {
        locked(&model.next).extend(next.iter().map(failure));
    }
    let Some(stage) = told["stage"].as_str() else {
        return Ok(());
    };
    *locked(&model.update) = told["update"].as_u64();
    let (needs, has) = (number("needs"), number("has"));
    let progress = Progress {
        loaded: number("loaded"),
        total: number("total"),
        seconds_left: told["seconds_left"].as_u64(),
    };
    model.become_state(match stage {
        "tooLittleMemory" => ModelState::TooLittleMemory { needs, has },
        "noGraphics" => ModelState::NoGraphics,
        "missing" => ModelState::Missing,
        "loading" => ModelState::Loading(progress),
        "paused" => ModelState::Paused(progress),
        "interrupted" => ModelState::Interrupted(progress),
        "noSpace" => ModelState::NoSpace { needs, free: has },
        "wrongFile" => ModelState::WrongFile,
        "checking" => ModelState::Checking,
        "ready" => ModelState::Ready,
        "removing" => ModelState::Removing,
        _ => return Err(format!("no stage {stage}")),
    });
    Ok(())
}

fn failure(told: &Value) -> Option<ModelFailure> {
    told.as_str().map(|reason| match reason {
        "canceled" => ModelFailure::Canceled,
        reason => ModelFailure::Stopped(reason.into()),
    })
}

fn agent(
    workspace: &LiquidWorkspace,
    request: Request,
    actor: impl FnOnce(&mut Workspace<Replica>, &str, &mut Vec<Changed>) -> Result<Actor, Failure>,
) -> Result<Value, Failure> {
    let mut inner = state_of(&workspace.inner).map_err(|error| Failure::new("stopped", error))?;
    let mut changed = Vec::new();
    let actor = actor(&mut inner.workspace, &request.thread, &mut changed);
    inner.notify(&changed);
    let actor = actor?;
    let (answer, changed) = if request.command == "apply" {
        let mutation = serde_json::from_value(request.args)
            .map_err(|error| Failure::new("wrong_args", error.to_string()))?;
        let applied = inner.workspace.apply(liquid_core::Request {
            actor,
            origin: Origin::Cli,
            mutation,
        })?;
        (Value::Null, applied.changed)
    } else {
        inner.workspace.cli(actor, &request.command, request.args)?
    };
    inner.notify(&changed);
    inner.release_unfollowed();
    Ok(answer)
}

#[unsafe(no_mangle)]
pub extern "C" fn liquid_test_passed(millis: u64) {
    liquid_core::passed::set(millis);
}

fn app_runtime() -> Result<AppRuntime, Error> {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"),
        PathBuf::from,
    );
    Ok(super::app_runtime_at(
        target.join("debug/liquid-app-worker"),
    ))
}

unsafe fn folder_at<'a>(folder: *const u8, length: usize) -> &'a Path {
    let folder = unsafe { std::slice::from_raw_parts(folder, length) };
    Path::new(std::str::from_utf8(folder).expect("a folder in UTF-8"))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn liquid_test_saved_by_another(
    folder: *const u8,
    length: usize,
    key: *const [u8; 32],
    newer: bool,
) {
    let (folder, key) = unsafe { (folder_at(folder, length), *key) };
    Sqlite::open(&folder.join(DATABASE_FILE), &key)
        .and_then(|store| store.saved_by_another_liquid(newer))
        .expect("a closed Workspace file");
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn liquid_test_open(
    port: i64,
    folder: *const u8,
    length: usize,
    key: *const [u8; 32],
    create: bool,
) -> usize {
    let (folder, key) = unsafe { (folder_at(folder, length), *key) };
    let opened = (|| {
        if !create {
            crate::opening::require_database(folder)?;
        }
        let lock = SessionLock::take(&folder.join("replica.lock"))?;
        let lock = lock.ok_or(Error::Unopened(Unopened::Held))?;
        refuse_half_deleted(folder)?;
        LiquidWorkspace::open_replica(
            || Sqlite::open_at(&folder.join(DATABASE_FILE), &key, create)?.unsynced(),
            (lock, crate::opening::local_id(folder).unwrap_or_default()),
            create,
            app_runtime,
        )
        .map_err(|error| BridgeUnopened::at(folder, error))
    })();
    match opened {
        Ok(mut workspace) => {
            let mut workspaces = locked(&WORKSPACES);
            let mut model = Weak::new();
            if let Some(pending) = workspaces.pending.remove(&port) {
                model = Arc::downgrade(&pending);
                workspace.attach_model(pending, COMPUTER);
            }
            let state = Arc::downgrade(&workspace.inner);
            workspaces
                .opened
                .retain(|_, opened| opened.state.strong_count() > 0);
            workspaces.opened.insert(port, Opened { state, model });
            drop(workspaces);
            rust_auto_opaque_encode::<_, MoiArc<_>>(workspace)
                .sse_encode_raw()
                .0
        }
        Err(error) => {
            locked(&WORKSPACES).pending.remove(&port);
            let mut told = SseSerializer::new();
            error.sse_encode(&mut told);
            keep_for(port, told.cursor.into_inner());
            0
        }
    }
}

#[cfg(unix)]
mod chat {
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::{LazyLock, Mutex};

    use flutter_rust_bridge::for_generated::rust_auto_opaque_encode;
    use meta_harness_core::harness::stage::Stage;
    use serde_json::{Value, json};

    use super::keep_for;
    use crate::api::session::{AgentSession, RUNTIME};
    use crate::frb_generated::MoiArc;
    use crate::state::locked;

    static STAGES: LazyLock<Mutex<HashMap<i64, Stage>>> = LazyLock::new(Mutex::default);

    fn asked(port: i64, asked: &[u8]) -> Result<Value, String> {
        let asked: Value = serde_json::from_slice(asked).map_err(|error| error.to_string())?;
        let mut stages = locked(&STAGES);
        match asked["do"].as_str() {
            Some("open") => {
                let folder = Path::new(asked["folder"].as_str().ok_or("no folder")?);
                let stage = RUNTIME.block_on(Stage::open(folder, &asked))?;
                stages.insert(port, stage);
            }
            Some("stop") => {
                let stage = stages.remove(&port).ok_or("no stage")?;
                RUNTIME.block_on(stage.stop());
            }
            _ => {
                let _inside = RUNTIME.enter();
                return Ok(stages.get_mut(&port).ok_or("no stage")?.ask(&asked));
            }
        }
        Ok(Value::Null)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn liquid_test_stage(port: i64, request: *const u8, length: usize) {
        let request = unsafe { std::slice::from_raw_parts(request, length) };
        let answer = match asked(port, request) {
            Ok(answer) => json!({ "answer": answer }),
            Err(error) => json!({ "error": error }),
        };
        keep_for(port, answer.to_string().into_bytes());
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn liquid_test_session(port: i64) -> usize {
        let stages = locked(&STAGES);
        let stage = stages.get(&port).ok_or("no stage".to_owned());
        match stage.and_then(|stage| RUNTIME.block_on(stage.thread())) {
            Ok(thread) => {
                let session = AgentSession::follow(thread, "/repo".to_owned());
                rust_auto_opaque_encode::<_, MoiArc<_>>(session)
                    .sse_encode_raw()
                    .0
            }
            Err(reason) => {
                keep_for(port, reason.into_bytes());
                0
            }
        }
    }
}
