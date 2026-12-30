use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use liquid_app_runtime::Confinement;
use liquid_channel::{Failure, Response};
use liquid_core::{AppRuntime, HeldLink};
use meta_harness_core::DeviceCall;
use serde_json::{Value, json};
use tokio::sync::mpsc::{Receiver, Sender, channel};

use super::app::held_app;
use super::automation::{new_thread, step, when};
use super::hosts::Memory;
use super::opening::Memory as KeyMemory;
use super::space::{Space, mutation, query};
use super::t3::until;
use super::workspace::Folder;
use crate::api::automation::{BridgeAssign, BridgeStep, BridgeStepKind, BridgeTriggerKind};
use crate::api::database::BridgeFieldKind;
use crate::api::hosts::{BridgeHostAccess, Reported};
use crate::api::replica::LiquidWorkspace;
use crate::api::session::RUNTIME;
use crate::keys::Tokens;
use crate::life::Life;
use crate::linked::{Linked, Outgoing};
use crate::threads::{Listing, now_ms};
use crate::wire::{Heard, Wire};

const PATIENCE: Duration = Duration::from_secs(5);
const IDS: [&str; 2] = ["host a", "host b"];
const THREADS: [&str; 4] = ["t0", "t1", "t2", "t3"];

fn line<T>() -> (Sender<T>, Receiver<T>) {
    channel(64)
}

type Line = (Receiver<Vec<u8>>, Sender<Vec<u8>>);

#[derive(Default)]
struct Ends {
    calls: Option<Sender<DeviceCall>>,
    opened: usize,
    taken: usize,
    lines: HashMap<String, Line>,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Ends>>);

struct Listening(Receiver<DeviceCall>, Fake, String);

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.close();
        let mut ends = self.1.ends();
        ends.lines.retain(|line, _| !line.starts_with(&self.2));
    }
}

impl Fake {
    fn ends(&self) -> MutexGuard<'_, Ends> {
        self.0.lock().unwrap()
    }

    fn listens(&self) -> bool {
        self.ends().calls.as_ref().is_some_and(|to| !to.is_closed())
    }

    fn call(&self, thread: &str) -> Option<Liq> {
        let mut ends = self.ends();
        ends.taken += 1;
        let connection = format!("{}.{}", ends.opened, ends.taken);
        let (say, asked) = line();
        let (answer, hear) = line();
        ends.lines.insert(connection.clone(), (asked, answer));
        let call = DeviceCall {
            connection,
            thread: thread.into(),
        };
        ends.calls.as_ref()?.try_send(call).ok()?;
        Some(Liq {
            say,
            hear,
            heard: Vec::new(),
        })
    }
}

impl Wire for Fake {
    type Calls = Listening;
    type Reader = Receiver<Vec<u8>>;
    type Writer = Sender<Vec<u8>>;

    async fn calls(&self) -> Result<Listening, String> {
        let (calls, listening) = line();
        let mut ends = self.ends();
        ends.calls = Some(calls);
        ends.opened += 1;
        let own = format!("{}.", ends.opened);
        drop(ends);
        Ok(Listening(listening, self.clone(), own))
    }

    async fn next(calls: &mut Listening) -> Heard<DeviceCall> {
        Ok(calls.0.recv().await)
    }

    async fn take(&self, connection: &str) -> Result<Line, String> {
        let line = self.ends().lines.remove(connection);
        line.ok_or_else(|| "the line is gone".into())
    }

    async fn read(from: &mut Self::Reader) -> Heard<Vec<u8>> {
        Ok(from.recv().await)
    }

    async fn write(to: &mut Self::Writer, bytes: &[u8]) -> Result<(), String> {
        to.send(bytes.to_vec())
            .await
            .map_err(|error| error.to_string())
    }
}

struct Liq {
    say: Sender<Vec<u8>>,
    hear: Receiver<Vec<u8>>,
    heard: Vec<u8>,
}

impl Liq {
    fn say(&self, value: &Value) {
        let _ = self.say.try_send(format!("{value}\n").into_bytes());
    }

    fn hear(&mut self) -> Option<Value> {
        loop {
            if let Some(end) = self.heard.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.heard.drain(..=end).collect();
                return Some(serde_json::from_slice(&line).unwrap());
            }
            let part = async { tokio::time::timeout(PATIENCE, self.hear.recv()).await };
            let part = RUNTIME.block_on(part).expect("the call hangs");
            self.heard.extend(part?);
        }
    }

    fn answer(&mut self) -> Result<Value, Failure> {
        let gone = || Failure::new("gone", "nothing answered");
        let answer: Response = serde_json::from_value(self.hear().ok_or_else(gone)?).unwrap();
        answer.error.map_or_else(|| Ok(answer.result.unwrap()), Err)
    }

    fn sends(&self, command: &str, args: &Value) {
        self.say(&json!({"thread": "another", "command": command, "args": args}));
    }

    fn sends_a_page(&self) {
        self.sends("page import", &json!({}));
        let text = "# Notes\n";
        self.say(&json!({"kind": "markdown", "from": null, "path": "a.md", "bytes": text.len()}));
        let _ = self.say.try_send(text.into());
        self.say(&json!({"kind": "end"}));
    }
}

struct Pairing {
    address: String,
    linked: Linked,
    fake: Fake,
}

impl Pairing {
    fn new(tokens: &Memory, address: &str, token: &str) -> Self {
        tokens.write(address, token).unwrap();
        Self {
            address: address.into(),
            linked: Linked::new(address, token),
            fake: Fake::default(),
        }
    }

    fn link(&self) -> &str {
        &self.linked.link.held.link
    }

    fn answered(
        &self,
        workspace: &LiquidWorkspace,
        tokens: &Memory,
        id: &str,
    ) -> Result<BridgeHostAccess, String> {
        workspace.unlink_forgotten_hosts_with(tokens)?;
        let reported = Reported {
            id,
            name: "Build server",
            liq: Some("/bin/liq"),
        };
        let fake = self.fake.clone();
        let opened = self.fake.ends().opened;
        let access = workspace.answer_link(tokens, &self.linked, &reported, fake)?;
        if access == BridgeHostAccess::Ready {
            until(|| self.fake.ends().opened > opened);
        }
        Ok(access)
    }

    fn lists(&self, live: &[&str]) {
        std::thread::sleep(Duration::from_millis(2));
        let live = live.iter().map(|thread| (*thread).to_owned()).collect();
        let (at, host) = (now_ms(), String::new());
        self.linked.link.heard(Listing { at, host, live });
        std::thread::sleep(Duration::from_millis(2));
    }
}

struct Desk {
    workspace: Option<LiquidWorkspace>,
    folder: Folder,
    keys: KeyMemory,
    tokens: Memory,
    table: String,
    area: String,
    buttons: Vec<String>,
    automations: Vec<String>,
}

impl Desk {
    fn new(name: &str) -> Self {
        let (folder, keys) = (Folder::new(name), KeyMemory::default());
        let workspace = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
        let space = Space::filled(folder, workspace);
        let table = space.table("Tickets");
        let made = IDS.map(|id| {
            let button = space.field(&table, id, BridgeFieldKind::Button);
            let assign = BridgeAssign {
                host: id.into(),
                ..new_thread(&space)
            };
            let assign = BridgeStep {
                assign: Some(assign),
                ..step(BridgeStepKind::Assign)
            };
            let clicked = BridgeTriggerKind::Clicked;
            let setup = when(clicked, &table, Some(&button), vec![assign]);
            let made = space.make(mutation!(CreateAutomation, automation_setup = setup));
            let automation = made.automation.unwrap();
            space.make(mutation!(
                SetAutomationOn,
                automation = &automation,
                on = true
            ));
            (button, automation)
        });
        let (buttons, automations) = made.into_iter().unzip();
        let Space {
            workspace,
            folder,
            area,
            ..
        } = space;
        Self {
            workspace: Some(workspace),
            folder,
            keys,
            tokens: Memory::default(),
            table,
            area,
            buttons,
            automations,
        }
    }

    fn open(&self) -> &LiquidWorkspace {
        self.workspace.as_ref().unwrap()
    }

    fn reopen(&mut self) {
        self.workspace = None;
        let opened = LiquidWorkspace::open_with(&self.folder.0, &self.keys);
        self.workspace = Some(opened.unwrap());
    }

    fn content(&self) -> (i64, usize) {
        let rows = self.open().find(query!(Rows, block = &self.table)).count;
        let pages = self.open().find(query!(Pages, area = &self.area)).pages;
        (rows, pages.len())
    }

    fn chooses(&self, id: usize) {
        let automation = self.automations[id].clone();
        self.open().choose_pairing(automation).unwrap();
    }

    fn switches(&self, id: usize) {
        for on in [false, true] {
            let automation = &self.automations[id];
            let switch = mutation!(SetAutomationOn, automation = automation, on = on);
            self.open().apply(switch).unwrap();
        }
    }

    fn ordered(&self, id: usize, over: &str) -> (String, bool) {
        let space = self.open();
        let row = space.row(&self.table);
        let button = self.buttons[id].clone();
        space
            .press(self.table.clone(), row.clone(), button)
            .unwrap();
        let mut starts = space.starts().unwrap().into_iter();
        let start = starts
            .find(|start| start.row.as_ref().is_some_and(|at| at.row == row))
            .unwrap()
            .id;
        space.confirm_starts(vec![start.clone()], vec![]).unwrap();
        let order = space.start_order(start.clone(), Some(over.into()));
        let order = order.unwrap().unwrap();
        assert_eq!(order.message.contains("help workspace"), order.calls);
        (start, order.calls)
    }

    fn started(&self, id: usize, over: &str, thread: &str) {
        self.chooses(id);
        let (start, calls) = self.ordered(id, over);
        assert!(calls);
        let over = || Some(over.to_owned());
        let sent = self
            .open()
            .send_starts(vec![start.clone()], thread.into(), over(), None);
        assert_eq!(sent, Ok(true));
        self.open().accept_start(start, over()).unwrap().unwrap();
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) % end as u64) as usize
    }
}

struct Under {
    start: String,
    id: usize,
    at: usize,
    link: String,
    calls: bool,
    thread: Option<&'static str>,
}

struct Importing {
    liq: Liq,
    at: usize,
    link: String,
    thread: &'static str,
    runs: bool,
}

struct World {
    desk: Desk,
    rng: Rng,
    pairs: Vec<Pairing>,
    old: Vec<Pairing>,
    paired: usize,
    said: Vec<String>,
    known: HashMap<usize, String>,
    chosen: HashMap<usize, String>,
    answering: [bool; 2],
    grants: HashMap<(usize, &'static str), String>,
    under: Vec<Under>,
    importing: Vec<Importing>,
    ends: Vec<bool>,
}

impl World {
    fn new(seed: u64) -> Self {
        let desk = Desk::new("who-writes");
        let pairs = (0..2)
            .map(|at| {
                Pairing::new(
                    &desk.tokens,
                    &format!("wss://{at}"),
                    &format!("{seed} {at}"),
                )
            })
            .collect();
        Self {
            desk,
            rng: Rng(seed),
            pairs,
            old: Vec::new(),
            paired: 0,
            said: vec![format!("seed {seed}")],
            known: HashMap::new(),
            chosen: HashMap::new(),
            answering: [false; 2],
            grants: HashMap::new(),
            under: Vec::new(),
            importing: Vec::new(),
            ends: Vec::new(),
        }
    }

    fn thread(&mut self) -> &'static str {
        THREADS[self.rng.below(THREADS.len())]
    }

    fn link(&self, at: usize) -> String {
        self.pairs[at].link().to_owned()
    }

    fn may_write(&self, at: usize, thread: &str) -> bool {
        let link = self.link(at);
        let mut grants = self.grants.iter();
        self.answering[at] && grants.any(|((_, known), over)| *known == thread && *over == link)
    }

    fn stop(&mut self, at: usize) {
        self.answering[at] = false;
        for import in &mut self.importing {
            import.runs &= import.at != at;
        }
    }

    fn unlink(&mut self, link: &str, except: Option<usize>) {
        let elsewhere = |id: &usize, known: &String| Some(*id) != except && known == link;
        if self.known.iter().any(|(id, known)| elsewhere(id, known)) {
            self.grants.retain(|_, over| over != link);
        }
        self.known.retain(|id, known| !elsewhere(id, known));
    }

    fn step(&mut self) {
        let at = self.rng.below(2);
        let kind = self.rng.below(15);
        self.said.push(format!("{kind} at {at}"));
        match kind {
            0 | 1 => self.answer(at),
            2 | 3 => self.order(at),
            4 => self.send(at),
            5 => self.accept(at),
            6 | 7 => self.call(at),
            8 => self.import(at),
            9 => self.finish(),
            10 => self.list(at),
            11 => self.revoke(at),
            12 => self.forget_or_pair(at),
            13 => self.choose_or_switch(at),
            _ => self.reopen_or_answer_an_old_one(),
        }
    }

    fn answer(&mut self, at: usize) {
        let id = if self.rng.below(4) == 0 { 1 - at } else { at };
        let (pair, link) = (&self.pairs[at], self.link(at));
        if self.desk.tokens.read(&pair.address).unwrap().is_none() {
            return;
        }
        let access = pair.answered(self.desk.open(), &self.desk.tokens, IDS[id]);
        self.stop(at);
        if self.known.get(&id).is_some_and(|known| *known != link) {
            assert_eq!(access, Ok(BridgeHostAccess::Refused));
            return;
        }
        assert_eq!(access, Ok(BridgeHostAccess::Ready));
        self.unlink(&link, Some(id));
        self.known.insert(id, link);
        self.answering[at] = true;
        if self.rng.below(2) == 0 {
            self.choose(id);
        }
    }

    fn choose(&mut self, id: usize) {
        self.desk.chooses(id);
        match self.known.get(&id) {
            Some(link) => self.chosen.insert(id, link.clone()),
            None => self.chosen.remove(&id),
        };
    }

    fn choose_or_switch(&mut self, id: usize) {
        if self.rng.below(2) == 0 {
            return self.choose(id);
        }
        self.desk.switches(id);
        if let Some(link) = self.known.get(&id) {
            self.chosen.entry(id).or_insert_with(|| link.clone());
        }
    }

    fn order(&mut self, at: usize) {
        let id = self.rng.below(2);
        self.order_on(at, id);
        if self.rng.below(3) > 0 {
            self.send(at);
            self.accept(at);
        }
    }

    fn granted(&mut self, at: usize) -> Option<&'static str> {
        let link = self.link(at);
        let known = self.known.iter().find(|(_, known)| **known == link);
        let id = *known?.0;
        self.choose(id);
        self.order_on(at, id);
        self.send(at);
        let thread = self.under.last()?.thread;
        self.accept(at);
        thread
    }

    fn order_on(&mut self, at: usize, id: usize) {
        let link = self.link(at);
        let (start, calls) = self.desk.ordered(id, &link);
        let chosen = [&self.known, &self.chosen].map(|of| of.get(&id));
        assert_eq!(calls, chosen == [Some(&link); 2]);
        let thread = None;
        self.under.push(Under {
            start,
            id,
            at,
            link,
            calls,
            thread,
        });
    }

    fn other(&self, under: &Under) -> Option<String> {
        let other = self.link(1 - under.at);
        (self.known.get(&under.id) == Some(&under.link)).then_some(other)
    }

    fn send(&mut self, _: usize) {
        let thread = self.thread();
        let Some(under) = self.under.last() else {
            return;
        };
        let (start, known) = (under.start.clone(), under.thread);
        let link = Some(under.link.clone());
        if let Some(other) = self.other(under) {
            let sent =
                self.desk
                    .open()
                    .send_starts(vec![start.clone()], thread.into(), Some(other), None);
            assert_ne!(sent, Ok(true), "over a pairing it was not ordered for");
        }
        let thread = known.unwrap_or(thread);
        let sent = self
            .desk
            .open()
            .send_starts(vec![start], thread.into(), link, None);
        assert_eq!(sent, Ok(true));
        self.under.last_mut().unwrap().thread = Some(thread);
    }

    fn accept(&mut self, _: usize) {
        let Some(under) = self.under.pop_if(|under| under.thread.is_some()) else {
            return;
        };
        let open = self.desk.open();
        if let Some(other) = self.other(&under) {
            let taken = open.accept_start(under.start.clone(), Some(other));
            assert!(taken.is_err(), "over a pairing it was not sent over");
        }
        let taken = open.accept_start(under.start, Some(under.link.clone()));
        taken.unwrap().unwrap();
        let grant = (under.id, under.thread.unwrap());
        if under.calls && self.known.get(&under.id) == Some(&under.link) {
            self.grants.insert(grant, under.link);
        } else if self.grants.get(&grant) == Some(&under.link) {
            self.grants.remove(&grant);
        }
    }

    fn places(&self, at: usize) -> usize {
        let link = self.link(at);
        let running = self.importing.iter();
        running
            .filter(|import| import.runs && import.link == link)
            .count()
    }

    fn call(&mut self, at: usize) {
        if self.places(at) == 2 {
            return;
        }
        let thread = self.thread();
        let (rows, pages) = self.desk.content();
        let done = self.pairs[at].fake.call(thread).map(|mut liq| {
            liq.sends("row add", &json!({"table": "Tickets"}));
            liq.answer().map_err(|refused| refused.code)
        });
        let may = self.may_write(at, thread);
        let did = matches!(done, Some(Ok(_)));
        assert_eq!(did, may, "{thread} over pairing {at}: {done:?}");
        let after = (rows + i64::from(may), pages);
        assert_eq!(self.desk.content(), after, "{thread} over pairing {at}");
    }

    fn import(&mut self, at: usize) {
        if self.places(at) == 2 {
            return;
        }
        let given = match self.rng.below(2) {
            0 => self.granted(at),
            _ => None,
        };
        let thread = given.unwrap_or_else(|| self.thread());
        let may = self.may_write(at, thread);
        let link = self.link(at);
        let liq = self.pairs[at].fake.call(thread);
        let heard = liq.map(|mut liq| {
            liq.sends_a_page();
            (liq.hear(), liq)
        });
        let wants = Some(json!({"wants": []}));
        let runs = heard.as_ref().is_some_and(|(heard, _)| *heard == wants);
        let said = heard.as_ref().map(|(heard, _)| heard);
        assert_eq!(
            runs, may,
            "an import by {thread} over pairing {at}: {said:?}"
        );
        if let Some((_, liq)) = heard.filter(|_| runs) {
            self.importing.push(Importing {
                liq,
                at,
                link,
                thread,
                runs,
            });
        }
    }

    fn finish(&mut self) {
        if self.importing.is_empty() {
            return;
        }
        let which = self.rng.below(self.importing.len());
        let mut import = self.importing.remove(which);
        let mut grants = self.grants.iter();
        let granted =
            grants.any(|((_, thread), over)| *thread == import.thread && *over == import.link);
        let may = import.runs && granted;
        let (rows, pages) = self.desk.content();
        import.liq.say(&json!({"kind": "end"}));
        assert_eq!(import.liq.answer().is_ok(), may, "the end of an import");
        self.ends.push(may);
        let after = (rows, pages + usize::from(may));
        assert_eq!(self.desk.content(), after, "the end of an import");
    }

    fn list(&mut self, at: usize) {
        let gone = self.thread();
        let live: Vec<_> = THREADS.into_iter().filter(|known| *known != gone).collect();
        let link = self.link(at);
        self.pairs[at].lists(&live);
        self.pairs[at].lists(&THREADS);
        if self.answering[at] {
            self.grants
                .retain(|(_, thread), over| *thread != gone || *over != link);
            for import in &mut self.importing {
                import.runs &= import.link != link || import.thread != gone;
            }
        }
    }

    fn revoke(&mut self, id: usize) {
        let thread = self.thread();
        if self.grants.remove(&(id, thread)).is_some() {
            let revoked = self
                .desk
                .open()
                .revoke_agent_grant(IDS[id].into(), thread.into());
            revoked.unwrap();
        }
    }

    fn forget_or_pair(&mut self, at: usize) {
        let (address, link) = (self.pairs[at].address.clone(), self.link(at));
        if self.desk.tokens.read(&address).unwrap().is_some() {
            self.desk.tokens.delete(&address).unwrap();
            let open = self.desk.open();
            open.unlink_forgotten_hosts_with(&self.desk.tokens).unwrap();
            self.unlink(&link, None);
            self.stop(at);
        } else {
            self.paired += 1;
            let token = format!("{} again {}", self.said[0], self.paired);
            let new = Pairing::new(&self.desk.tokens, &address, &token);
            self.old.push(std::mem::replace(&mut self.pairs[at], new));
        }
    }

    fn reopen_or_answer_an_old_one(&mut self) {
        if self.old.is_empty() || self.rng.below(2) == 0 {
            self.desk.reopen();
            self.stop(0);
            self.stop(1);
            return;
        }
        let which = self.rng.below(self.old.len());
        let id = IDS[self.rng.below(2)];
        let old = &self.old[which];
        let access = old.answered(self.desk.open(), &self.desk.tokens, id);
        assert!(access.is_err(), "a forgotten pairing is linked again");
    }
}

#[test]
fn only_a_live_grant_over_an_answering_pairing_ever_writes() {
    let mut ends = Vec::new();
    for seed in 0..12 {
        let mut world = World::new(seed);
        let said = Mutex::new(Vec::new());
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for _ in 0..80 {
                world.step();
                *said.lock().unwrap() = world.said.clone();
            }
        }));
        if let Err(panic) = ran {
            eprintln!("after {:?}, then {:?}", said.lock(), world.said.last());
            std::panic::resume_unwind(panic);
        }
        ends.extend(world.ends);
    }
    assert!(ends.contains(&true) && ends.contains(&false), "{ends:?}");
}

#[test]
fn an_import_over_a_pairing_adds_its_page() {
    let desk = Desk::new("linked-import");
    let pair = Pairing::new(&desk.tokens, "wss://a", "an import token");
    let access = pair.answered(desk.open(), &desk.tokens, IDS[0]);
    assert_eq!(access, Ok(BridgeHostAccess::Ready));
    desk.started(0, pair.link(), "t1");
    let (rows, pages) = desk.content();
    let mut liq = pair.fake.call("t1").unwrap();
    liq.sends_a_page();
    assert_eq!(liq.hear(), Some(json!({"wants": []})));
    assert_eq!(desk.content(), (rows, pages));
    liq.say(&json!({"kind": "end"}));
    liq.answer().unwrap();
    assert_eq!(desk.content(), (rows, pages + 1));
}

#[test]
fn a_linked_thread_hears_of_its_own_proposal_and_raises_no_request() {
    let desk = Desk::new("linked-waits");
    let pair = Pairing::new(&desk.tokens, "wss://a", "a waiting token");
    let access = pair.answered(desk.open(), &desk.tokens, IDS[0]);
    assert_eq!(access, Ok(BridgeHostAccess::Ready));
    for thread in ["t1", "t2"] {
        desk.started(0, pair.link(), thread);
    }
    let ask = |thread: &str, command: &str, args: &Value, waits: &str| {
        let mut liq = pair.fake.call(thread).unwrap();
        liq.say(&json!({"thread": "t1", "command": command, "args": args, "waits": waits}));
        liq.answer()
    };
    let table = json!({"table": "Tickets"});
    let row = ask("t1", "row add", &table, "grant").unwrap()["row"].clone();
    let remove = json!({"table": "Tickets", "rows": [row]});
    let proposed = ask("t1", "row rm", &remove, "grant").unwrap();
    let id = proposed["proposal"].as_str().unwrap();
    let wait = |thread: &str| ask(thread, "proposals", &json!({"wait": id}), "proposal");
    let told = |state: &str| json!({"proposal": id, "state": state});
    let mut waiting = told("waiting");
    waiting["again"] = json!(1_000);
    assert_eq!(wait("t1").unwrap(), waiting);
    assert_eq!(wait("t2").unwrap_err().code, "not_found");
    desk.open().approve(id.into(), None).unwrap();
    assert_eq!(wait("t1").unwrap(), told("allowed"));

    let bare = ask("t3", "status", &Value::Null, "grant").unwrap_err();
    assert_eq!((&*bare.code, bare.again), ("no_access", None));
    let revoked = desk.open().revoke_agent_grant(IDS[0].into(), "t1".into());
    revoked.unwrap();
    assert_eq!(wait("t1").unwrap_err(), bare);
    let grants = desk.open().find(query!(AgentGrants)).agent_grants;
    assert_eq!(grants.len(), 2, "nothing was asked for");
}

#[test]
fn a_linked_thread_asks_for_a_routine_only_while_its_host_lists_it() {
    let desk = Desk::new("linked-routine");
    let pair = Pairing::new(&desk.tokens, "wss://a", "a routine token");
    let access = pair.answered(desk.open(), &desk.tokens, IDS[0]);
    assert_eq!(access, Ok(BridgeHostAccess::Ready));
    desk.started(0, pair.link(), "t1");
    let ask = |claimed: &str| {
        let mut liq = pair.fake.call("t1").unwrap();
        let news = json!({"title": "News", "text": "Read.", "every": "60"});
        liq.say(&json!({"thread": claimed, "command": "routine add", "args": news}));
        liq.answer()
    };
    assert_eq!(ask("t1").unwrap_err().code, "busy");
    pair.lists(&["t1"]);
    assert_eq!(ask("t2").unwrap()["state"], "waiting");
    let waiting = desk.open().routine_requests().unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!((&*waiting[0].host, &*waiting[0].thread), (IDS[0], "t1"));
}

#[test]
fn a_call_ends_with_its_thread_its_listener_and_its_workspace() {
    let mut desk = Desk::new("calls-end");
    let pair = Pairing::new(&desk.tokens, "wss://a", "a token");
    let answers = |desk: &Desk| {
        let access = pair.answered(desk.open(), &desk.tokens, IDS[0]);
        assert_eq!(access, Ok(BridgeHostAccess::Ready));
    };
    let hanging = |waiting: usize| -> Vec<Liq> {
        let calls = (0..8 + waiting).map(|_| pair.fake.call("t1").unwrap());
        let calls: Vec<_> = calls.collect();
        until(|| pair.fake.ends().lines.len() == waiting);
        calls
    };
    answers(&desk);
    desk.started(0, pair.link(), "t1");
    let calls = hanging(0);
    pair.lists(&[]);
    for mut call in calls {
        let refused = call.answer().unwrap_err();
        assert!(
            ["no_access", "gone"].contains(&&*refused.code),
            "{refused:?}"
        );
    }
    desk.started(0, pair.link(), "t1");
    let calls = hanging(4);
    answers(&desk);
    let mut call = pair.fake.call("t1").unwrap();
    call.sends("row add", &json!({"table": "Tickets"}));
    call.answer().unwrap();
    for mut call in calls {
        assert!(call.answer().is_err());
    }
    let calls = hanging(4);
    desk.reopen();
    for mut call in calls {
        assert!(call.answer().is_err());
    }
    let held = [HeldLink {
        address: "wss://a".into(),
        link: pair.link().into(),
    }];
    let known = desk.open().with_core(|core| core.held_links()).unwrap();
    assert_eq!(known, Ok(held.to_vec()));
}

#[test]
fn a_long_call_answers_only_with_the_access_it_has_at_its_end() {
    let mut desk = Desk::new("long-call");
    let pair = Pairing::new(&desk.tokens, "wss://a", "a long token");
    let (app, held) = held_app(desk.open(), &desk.area, &desk.folder.0);
    let begun = |desk: &Desk| {
        let access = pair.answered(desk.open(), &desk.tokens, IDS[0]);
        assert_eq!(access, Ok(BridgeHostAccess::Ready));
        desk.started(0, pair.link(), "t1");
        let liq = pair.fake.call("t1").unwrap();
        held.holds();
        liq.sends("app check", &json!({"app": app}));
        held.started();
        liq
    };
    let mut closed = begun(&desk);
    desk.reopen();
    held.goes_on();
    assert!(closed.answer().is_err());
    let runtime = AppRuntime {
        program: desk.folder.0.join("worker"),
        confinement: Confinement::UnconfinedForTests,
    };
    desk.open()
        .with_core(|core| core.set_app_runtime(runtime))
        .unwrap();
    let mut revoked = begun(&desk);
    let content = desk.content();
    let revoke = desk.open().revoke_agent_grant(IDS[0].into(), "t1".into());
    revoke.unwrap();
    held.goes_on();
    assert_eq!(revoked.answer().unwrap_err().code, "no_access");
    assert_eq!(desk.content(), content);
}

#[test]
fn a_linked_thread_keeps_a_picture_only_with_the_access_it_has_once_all_of_it_came() {
    let desk = Desk::new("linked-picture");
    let pair = Pairing::new(&desk.tokens, "wss://a", "a picture token");
    let (app, held) = held_app(desk.open(), &desk.area, &desk.folder.0);
    drop(held);
    let access = pair.answered(desk.open(), &desk.tokens, IDS[0]);
    assert_eq!(access, Ok(BridgeHostAccess::Ready));
    let picture = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x28\0\0\0\x1e and more";
    let (first, rest) = picture.split_at(20);
    let writes = |path: &str| {
        desk.started(0, pair.link(), "t1");
        let liq = pair.fake.call("t1").unwrap();
        let args = json!({"app": app, "path": path, "size": picture.len()});
        liq.sends("app draft write", &args);
        let _ = liq.say.try_send(first.to_vec());
        until(|| liq.say.capacity() == liq.say.max_capacity());
        liq
    };
    let reads = |path: &str| {
        let mut liq = pair.fake.call("t1").unwrap();
        liq.sends("app read", &json!({"app": app, "save": path, "part": 0}));
        liq.answer()
    };
    let mut kept = writes("kept.png");
    let _ = kept.say.try_send(rest.to_vec());
    kept.answer().unwrap();
    assert_eq!(reads("kept.png").unwrap()["size"], picture.len());

    let mut late = writes("late.png");
    let revoke = desk.open().revoke_agent_grant(IDS[0].into(), "t1".into());
    revoke.unwrap();
    let _ = late.say.try_send(rest.to_vec());
    assert_eq!(late.answer().unwrap_err().code, "no_access");
    desk.started(0, pair.link(), "t1");
    assert_eq!(reads("late.png").unwrap_err().code, "not_found");
}

#[cfg(target_os = "macos")]
#[test]
fn a_silent_linked_picture_keeps_no_other_from_being_drawn() {
    let desk = Desk::new("silent-picture");
    let pair = Pairing::new(&desk.tokens, "wss://a", "a silent token");
    let (app, held) = held_app(desk.open(), &desk.area, &desk.folder.0);
    drop(held);
    let access = pair.answered(desk.open(), &desk.tokens, IDS[0]);
    assert_eq!(access, Ok(BridgeHostAccess::Ready));
    desk.started(0, pair.link(), "t1");
    let mut silent = pair.fake.call("t1").unwrap();
    let file = json!({"app": app, "do": ["file:Bill>a.csv"], "files": [9]});
    silent.sends("app render", &file);
    let _ = silent.say.try_send(b"a".to_vec());
    until(|| silent.say.capacity() == silent.say.max_capacity());
    let mut other = pair.fake.call("t1").unwrap();
    other.sends("app render", &json!({"app": app}));
    assert_eq!(other.answer().unwrap_err().code, "app");
    while let Ok(part) = silent.hear.try_recv() {
        assert_eq!(part, b" ", "the silent call has ended");
    }
}

#[test]
fn a_pairing_that_turns_out_to_be_this_computer_answers_no_more() {
    let desk = Desk::new("claimed");
    let pair = Pairing::new(&desk.tokens, "wss://a", "a claimed token");
    let access = pair.answered(desk.open(), &desk.tokens, IDS[0]);
    assert_eq!(access, Ok(BridgeHostAccess::Ready));
    desk.started(0, pair.link(), "t1");
    let mut call = pair.fake.call("t1").unwrap();
    until(|| pair.fake.ends().lines.is_empty());
    let claimed = desk.open().state().unwrap().this_computer_is(IDS[0]);
    claimed.unwrap();
    assert!(call.answer().is_err());
    until(|| !pair.fake.listens());
}

#[test]
fn an_ended_call_writes_its_last_words_only_for_a_while() {
    let (line, mut heard) = line();
    let life = Life::new();
    let mut out = Outgoing::<Fake> {
        line,
        life: life.clone(),
        until: None,
    };
    life.end();
    out.write_all(b"last words").unwrap();
    let until = out.until.as_mut().unwrap();
    *until = tokio::time::Instant::now();
    assert!(out.write_all(b"and more").is_err());
    assert_eq!(heard.try_recv().unwrap(), b"last words");
    assert!(heard.try_recv().is_err());
}
