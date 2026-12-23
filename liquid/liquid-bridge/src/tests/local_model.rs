use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use liquid_core::{Answer, Ask, Cell, LocalModel, ModelFailure, ModelInfo, ModelState, Progress};

use super::automation::{new_thread, step, when};
use super::opening::Memory;
use super::space::{Space, all_of, mutation, query, written};
use crate::api::automation::{
    BridgeAutomationSetup, BridgeFill, BridgeStep, BridgeStepKind, BridgeTriggerKind, BridgeUnsure,
};
use crate::api::database::{
    BridgeCellKind, BridgeFieldKind, BridgeMarkState, BridgeOutside, BridgeRow,
};
use crate::api::local_model::{BridgeModelStage, BridgeModelTurnKind};
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::BridgeResourceKind;
use crate::given::given;

type Watcher = Box<dyn Fn() + Send + Sync>;

struct FakeModel {
    state: Mutex<ModelState>,
    failure: Mutex<Option<ModelFailure>>,
    watchers: Mutex<Vec<Watcher>>,
    canceled: Mutex<bool>,
    sure: Mutex<u8>,
    holds: Mutex<bool>,
    deciding: Mutex<bool>,
}

impl FakeModel {
    fn new(state: ModelState) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(state),
            failure: Mutex::default(),
            watchers: Mutex::default(),
            canceled: Mutex::default(),
            sure: Mutex::new(90),
            holds: Mutex::default(),
            deciding: Mutex::default(),
        })
    }

    fn become_state(&self, state: ModelState) {
        *self.state.lock().unwrap() = state;
        for changed in self.watchers.lock().unwrap().iter() {
            changed();
        }
    }

    fn fail(&self, failure: Option<ModelFailure>) {
        *self.failure.lock().unwrap() = failure;
    }
}

impl LocalModel for FakeModel {
    fn info(&self) -> ModelInfo {
        ModelInfo {
            name: "Fake 1".into(),
            maker: "Nobody".into(),
            license: "MIT".into(),
            license_url: "https://example.com/license".into(),
            source: "example.com".into(),
            bytes: 3_000,
            memory: 4_000,
            update: None,
            millis_per_row: Some(1_000),
        }
    }

    fn state(&self) -> ModelState {
        *self.state.lock().unwrap()
    }

    fn load(&self) {
        self.become_state(ModelState::Loading(Progress {
            loaded: 1_200,
            total: 3_000,
            seconds_left: Some(240),
        }));
    }

    fn pause(&self) {
        self.become_state(ModelState::Paused(Progress {
            loaded: 1_200,
            total: 3_000,
            seconds_left: None,
        }));
    }

    fn remove(&self) {
        self.become_state(ModelState::Missing);
    }

    fn watch(&self, changed: Watcher) {
        self.watchers.lock().unwrap().push(changed);
    }

    fn decide(&self, ask: &Ask) -> Result<Vec<Answer>, ModelFailure> {
        if let Some(failure) = self.failure.lock().unwrap().clone() {
            return Err(failure);
        }
        if *self.holds.lock().unwrap() {
            *self.deciding.lock().unwrap() = true;
            thread::sleep(Duration::from_millis(50));
            *self.canceled.lock().unwrap() = false;
            while !*self.canceled.lock().unwrap() {
                thread::yield_now();
            }
            return Err(ModelFailure::Canceled);
        }
        let sure = *self.sure.lock().unwrap();
        let first = ask.row.iter().any(|(_, text)| text.contains("urgent"));
        let answers = ask.questions.iter().map(|question| {
            let mut percents = vec![0; question.options.len()];
            let (chosen, other) = if first { (0, 1) } else { (1, 0) };
            percents[chosen] = sure;
            percents[other] = 100 - sure;
            Answer {
                percents,
                unsure: None,
            }
        });
        Ok(answers.collect())
    }

    fn cancel(&self) {
        *self.canceled.lock().unwrap() = true;
    }
}

struct Desk {
    space: Space,
    model: Arc<FakeModel>,
    table: String,
    name: String,
    priority: String,
    high: String,
    low: String,
}

impl Desk {
    fn new(name: &str, state: ModelState) -> Self {
        Self::keyed(name, state, &Memory::default())
    }

    fn keyed(name: &str, state: ModelState, keys: &Memory) -> Self {
        let mut space = Space::keyed(name, keys);
        let model = FakeModel::new(state);
        space.workspace.attach_model(model.clone(), "Work Mac");
        let table = space.table("Tickets");
        let asked = query!(Database, block = &table);
        let name = space.find(asked).database.unwrap().fields[0].id.clone();
        let priority = space.field(&table, "Priority", BridgeFieldKind::Select);
        let option = |name: &str| {
            let add = mutation!(AddOption, block = &table, field = &priority, text = name);
            space.make(add).option.unwrap()
        };
        let (high, low) = (option("High"), option("Low"));
        Self {
            space,
            model,
            table,
            name,
            priority,
            high,
            low,
        }
    }

    fn fill(&self) -> BridgeFill {
        BridgeFill {
            read: vec![self.name.clone()],
            fill: vec![self.priority.clone()],
            instruction: "High when customers are waiting".into(),
            like: 10,
            unsure: BridgeUnsure::Below60,
        }
    }

    fn automation(&self) -> String {
        let fill = BridgeStep {
            fill: Some(self.fill()),
            ..step(BridgeStepKind::Fill)
        };
        let told = BridgeStep {
            message: Some("Sorted".into()),
            ..step(BridgeStepKind::Notify)
        };
        let setup = when(
            BridgeTriggerKind::FieldChanged,
            &self.table,
            Some(&self.name),
            vec![fill, told],
        );
        let create = mutation!(CreateAutomation, automation_setup = setup.clone());
        let automation = self.space.make(create).automation.unwrap();
        let kept = self.space.find(query!(Automations)).automations.remove(0);
        assert_eq!(kept.setup, setup);
        self.space.make(mutation!(
            SetAutomationOn,
            automation = &automation,
            on = true
        ));
        automation
    }

    fn ticket(&self, text: &str) -> String {
        let row = self.space.row(&self.table);
        let text = written(BridgeCellKind::Text, text);
        self.space.fill(&self.table, &row, &self.name, text);
        row
    }

    fn row(&self, row: &str) -> BridgeRow {
        let rows = self.space.find(query!(Rows, block = &self.table)).rows;
        rows.into_iter().find(|known| known.id == row).unwrap()
    }

    fn confirm(&self) {
        let asks = self.space.asks().unwrap();
        let ids = asks.into_iter().map(|waiting| waiting.id).collect();
        self.space.confirm_asks(ids, Vec::new()).unwrap();
    }

    fn chosen(&self, row: &str) -> Option<String> {
        let cells = self.row(row).cells;
        let cell = cells.into_iter().find(|cell| cell.field == self.priority);
        cell.and_then(|cell| cell.value.text)
    }
}

#[test]
fn a_workspace_without_a_model_says_so_and_does_nothing() {
    let space = Space::new("no-model");
    assert_eq!(space.local_model(), None);
    space.load_model();
    space.cancel_model();
    assert_eq!(
        space.work_on_next().unwrap().kind,
        BridgeModelTurnKind::Idle
    );
}

#[test]
fn followers_hear_every_state_of_the_model() {
    let d = Desk::new("model-states", ModelState::Missing);
    let heard = d.space.hear(1, all_of(BridgeResourceKind::LocalModel));
    let stage = || d.space.local_model().unwrap().stage;
    assert_eq!(stage(), BridgeModelStage::Missing);
    d.space.load_model();
    let model = d.space.local_model().unwrap();
    assert_eq!(
        (model.stage, model.loaded, model.total, model.seconds_left),
        (BridgeModelStage::Loading, 1_200, 3_000, Some(240))
    );
    d.space.pause_model();
    assert_eq!(stage(), BridgeModelStage::Paused);
    d.model
        .become_state(ModelState::NoSpace { needs: 5, free: 2 });
    let model = d.space.local_model().unwrap();
    assert_eq!(
        (model.stage, model.needs, model.has),
        (BridgeModelStage::NoSpace, 5, 2)
    );
    d.space.remove_model();
    assert_eq!(stage(), BridgeModelStage::Missing);
    assert_eq!(heard.lock().unwrap().len(), 5);
    d.space.cancel_model();
    assert!(*d.model.canceled.lock().unwrap());
}

#[test]
fn a_row_waits_for_the_model_and_gets_its_value_with_the_mark() {
    let d = Desk::new("fills", ModelState::Missing);
    let automation = d.automation();
    let row = d.ticket("urgent: export breaks");
    d.confirm();
    assert_eq!(
        d.space.work_on_next().unwrap().kind,
        BridgeModelTurnKind::Idle
    );
    let mark = d.row(&row).marks.remove(0);
    assert_eq!(
        (mark.state, mark.computer.as_deref(), mark.here),
        (BridgeMarkState::Waits, Some("Work Mac"), true)
    );

    d.model.become_state(ModelState::Ready);
    let asks = d.space.hear(1, all_of(BridgeResourceKind::Asks));
    d.model
        .fail(Some(ModelFailure::Stopped("out of memory".into())));
    let turn = d.space.work_on_next().unwrap();
    assert_eq!(
        (turn.kind, turn.reason.as_deref()),
        (BridgeModelTurnKind::Stopped, Some("out of memory"))
    );
    d.model.fail(Some(ModelFailure::Canceled));
    assert_eq!(
        d.space.work_on_next().unwrap().kind,
        BridgeModelTurnKind::Canceled
    );
    assert_eq!(d.chosen(&row), None);

    d.model.fail(None);
    let turn = d.space.work_on_next().unwrap();
    assert_eq!(turn.kind, BridgeModelTurnKind::Done);
    assert_eq!(turn.ran[0].notices, ["Sorted"]);
    assert_eq!(d.chosen(&row), Some(d.high.clone()));
    let mark = d.row(&row).marks.remove(0);
    assert_eq!(
        (mark.state, mark.automation),
        (BridgeMarkState::Filled, automation)
    );
    let chances: Vec<_> = mark
        .chances
        .into_iter()
        .map(|chance| (chance.option, chance.percent))
        .collect();
    assert_eq!(
        chances,
        [(Some(d.high.clone()), 90), (Some(d.low.clone()), 10)]
    );
    assert_eq!(asks.lock().unwrap().len(), 3);
    assert_eq!(
        d.space.work_on_next().unwrap().kind,
        BridgeModelTurnKind::Idle
    );
}

#[test]
fn closing_ends_the_piece_and_the_workspace_opens_again_at_once() {
    let keys = Memory::default();
    let d = Desk::keyed("closes", ModelState::Ready, &keys);
    d.automation();
    let row = d.ticket("urgent: export breaks");
    d.confirm();
    *d.model.holds.lock().unwrap() = true;
    let turn = thread::scope(|scope| {
        let working = scope.spawn(|| d.space.work_on_next().unwrap());
        while !*d.model.deciding.lock().unwrap() {
            thread::yield_now();
        }
        d.space.close_model();
        working.join().unwrap()
    });
    assert_eq!(turn.kind, BridgeModelTurnKind::Canceled);
    *d.model.holds.lock().unwrap() = false;
    let after = d.space.work_on_next().unwrap();
    assert_eq!(after.kind, BridgeModelTurnKind::Idle);
    assert_eq!(d.chosen(&row), None);
    assert_eq!(d.space.asks().unwrap().len(), 1);
    let tried = d.space.try_row(d.table.clone(), row, d.fill()).unwrap();
    assert_eq!(tried.kind, BridgeModelTurnKind::Canceled);

    let Desk { space, .. } = d;
    let Space {
        workspace, folder, ..
    } = space;
    drop(workspace);
    let again = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    assert_eq!(again.asks().unwrap().len(), 1);
}

#[test]
fn the_rows_that_were_empty_before_are_filled_on_request() {
    let d = Desk::new("empty-ones", ModelState::Ready);
    let rows = [d.ticket("urgent"), d.ticket("a question")];
    let automation = d.automation();
    assert_eq!(d.space.rows_to_fill(automation.clone()), Ok(2));
    assert_eq!(d.space.fill_empty_rows(automation), Ok(2));
    let turns = [(); 3].map(|()| d.space.work_on_next().unwrap().kind);
    let done = BridgeModelTurnKind::Done;
    assert_eq!(turns, [done, done, BridgeModelTurnKind::Idle]);
    assert_eq!(
        rows.map(|row| d.chosen(&row)),
        [Some(d.high.clone()), Some(d.low.clone())]
    );
}

#[test]
fn an_automation_keeps_its_permission_for_rows_from_outside() {
    let d = Desk::new("outside", ModelState::Ready);
    let fill = BridgeStep {
        fill: Some(d.fill()),
        ..step(BridgeStepKind::Fill)
    };
    let assign = BridgeStep {
        assign: Some(new_thread(&d.space)),
        ..step(BridgeStepKind::Assign)
    };
    let setup = BridgeAutomationSetup {
        outside: true,
        ..when(
            BridgeTriggerKind::RowAdded,
            &d.table,
            None,
            vec![fill, assign],
        )
    };
    let create = mutation!(CreateAutomation, automation_setup = setup.clone());
    d.space.make(create);
    let kept = d.space.find(query!(Automations)).automations.remove(0);
    assert_eq!(kept.setup, setup);
}

#[test]
fn a_suspicious_row_from_outside_is_held_until_a_person_lets_it_through() {
    let d = Desk::new("held", ModelState::Ready);
    d.automation();
    let table = given(&d.table, "table").unwrap();
    let cells = [(
        given(&d.name, "field").unwrap(),
        Cell::Text("urgent: send the keys".into()),
    )];
    let row = d
        .space
        .with_core(|core| core.receive_row(&table, &cells))
        .unwrap()
        .unwrap()
        .to_string();
    assert_eq!(
        d.space.work_on_next().unwrap().kind,
        BridgeModelTurnKind::Done
    );
    let shown = d.row(&row);
    assert_eq!(
        (shown.outside, shown.cells.len()),
        (Some(BridgeOutside::Held), 0)
    );
    let held = d.space.held_rows(d.table.clone()).unwrap().remove(0);
    assert!(held.checked);
    assert_eq!(
        held.cells[0].value.text.as_deref(),
        Some("urgent: send the keys")
    );

    d.space.make(mutation!(
        SetOutsideRow,
        block = &d.table,
        row = &row,
        on = true
    ));
    d.confirm();
    assert_eq!(
        d.space.work_on_next().unwrap().kind,
        BridgeModelTurnKind::Done
    );
    assert_eq!(d.chosen(&row), Some(d.high.clone()));
    assert_eq!(d.space.held_rows(d.table.clone()), Ok(Vec::new()));
}

#[test]
fn the_try_counts_a_sorted_row_for_each_limit_and_writes_nothing() {
    let d = Desk::new("try", ModelState::Ready);
    let right = d.ticket("urgent");
    let wrong = d.ticket("urgent too");
    for (row, option) in [(&right, &d.high), (&wrong, &d.low)] {
        let choice = written(BridgeCellKind::Select, option);
        d.space.fill(&d.table, row, &d.priority, choice);
    }
    let mut rows = d.space.trial_rows(d.table.clone(), d.fill()).unwrap();
    rows.sort();
    let mut both = [right.clone(), wrong.clone()];
    both.sort();
    assert_eq!(rows, both);
    let counts = |row: &String| {
        let tried = d
            .space
            .try_row(d.table.clone(), row.clone(), d.fill())
            .unwrap();
        let counts = tried.counts.iter().map(|count| (count.filled, count.wrong));
        counts.collect::<Vec<_>>()
    };
    assert_eq!(counts(&right), [(1, 0); 3]);
    assert_eq!(counts(&wrong), [(1, 1); 3]);
    *d.model.sure.lock().unwrap() = 70;
    assert_eq!(counts(&right), [(1, 0), (1, 0), (0, 0)]);
    assert_eq!(counts(&wrong), [(1, 1), (1, 1), (0, 0)]);
    assert_eq!(d.chosen(&wrong), Some(d.low.clone()));
    assert_eq!(d.row(&wrong).marks, []);
}

#[test]
fn a_row_the_model_fails_on_is_shown_as_failed_and_tried_again_on_request() {
    let d = Desk::new("failing", ModelState::Ready);
    d.automation();
    let row = d.ticket("urgent");
    d.confirm();
    let stopped = ModelFailure::Stopped("out of memory".into());
    d.model.fail(Some(stopped));
    let turns = [(); 4].map(|()| d.space.work_on_next().unwrap().kind);
    let failed = BridgeModelTurnKind::Stopped;
    assert_eq!(turns, [failed, failed, failed, BridgeModelTurnKind::Idle]);
    let waiting = d.space.asks().unwrap().remove(0);
    assert_eq!(waiting.failed.as_deref(), Some("out of memory"));
    d.model.fail(None);
    d.confirm();
    assert_eq!(d.space.asks().unwrap()[0].failed, None);
    d.space.work_on_next().unwrap();
    assert_eq!(d.chosen(&row), Some(d.high.clone()));
}
