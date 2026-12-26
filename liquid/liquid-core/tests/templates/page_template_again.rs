use std::collections::BTreeSet;

use super::page_template::{Customers, all_agree, sets};
use super::*;
use liquid_core::{
    ActionId, Actor, AgentProfileId, Grant, Origin, Permission, Request, Reverted, Target, Template,
};

impl Customers {
    pub(super) fn again(&self, rows: Vec<RowId>) -> Mutation {
        StartPagesAgain {
            block: self.table.clone(),
            rows,
            template: None,
        }
    }

    fn texts_of(&mut self, row: &RowId) -> Vec<String> {
        let page = self.w.row_page(&self.table, row).unwrap();
        texts(&mut self.w, &page).concat()
    }

    fn write_on(&mut self, row: &RowId, text: &str) {
        let page = self.w.row_page(&self.table, row).unwrap();
        let views = self.w.views(&page, 0, usize::MAX).unwrap();
        let add = AddSection {
            id: None,
            page,
            after: views.last().map(|view| view.id.clone()),
            text: text.into(),
        };
        apply(&mut self.w, add).unwrap();
    }
}

#[test]
fn a_written_page_starts_again_from_what_the_template_shows_now() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    c.change_template("Who pays them");
    let before = c.texts();
    assert_eq!(before, ["# Contact", "Who calls them", "Called on Monday"]);
    let steps = c.steps();

    let again = c.again(vec![c.row.clone()]);
    let done = apply(&mut c.w, again).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who pays them"]);
    assert!(c.written());
    assert_eq!(c.steps(), steps + 1);
    let history = c.w.history(None, 1).unwrap();
    assert_eq!(history[0].id, done.action);

    c.change_template("Who visits them");
    assert_eq!(c.texts(), ["# Contact", "Who pays them"]);
    c.open_again();
    assert_eq!(c.texts(), ["# Contact", "Who pays them"]);

    c.w.revert(&owner(), &[done.action]).unwrap();
    assert_eq!(c.texts(), before);
}

#[test]
fn several_pages_start_again_as_one_step_and_the_unwritten_ones_stay() {
    let mut c = Customers::new();
    let table = c.table.clone();
    let rows = [
        c.row.clone(),
        common::row(&mut c.w, &table),
        common::row(&mut c.w, &table),
    ];
    let untouched = c.again([&rows[..], &rows[..1]].concat());
    let refused = apply(&mut c.w, untouched.clone());
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    c.write_on(&rows[0], "One");
    c.write_on(&rows[2], "Three");
    let done = apply(&mut c.w, untouched).unwrap();
    for row in &rows {
        assert_eq!(c.texts_of(row), ["# Contact", "Who calls them"]);
    }
    let shown = c.w.rows(&table, &all()).unwrap().rows;
    let written: Vec<_> = shown.iter().map(|row| row.page).collect();
    assert_eq!(written, [true, false, true]);
    c.w.revert(&owner(), &[done.action]).unwrap();
    assert_eq!(c.texts_of(&rows[0]).last().unwrap(), "One");
    assert_eq!(c.texts_of(&rows[2]).last().unwrap(), "Three");
}

#[test]
fn a_page_that_lost_all_its_blocks_starts_again() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let page = c.page();
    let views = c.w.views(&page, 0, usize::MAX).unwrap();
    let gone = RemoveViews {
        page,
        first: views[0].id.clone(),
        last: views[2].id.clone(),
    };
    apply(&mut c.w, gone).unwrap();
    assert_eq!(c.texts(), Vec::<String>::new());
    let again = c.again(vec![c.row.clone()]);
    apply(&mut c.w, again).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
}

#[test]
fn no_page_starts_again_without_a_template() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let before = c.texts();
    let none = sets(&c.table, None);
    apply(&mut c.w, none).unwrap();
    let again = c.again(vec![c.row.clone()]);
    assert!(matches!(apply(&mut c.w, again), Err(Error::Refused(_))));
    assert_eq!(c.texts(), before);
}

#[test]
fn an_agent_starts_no_page_again_from_a_template_it_may_not_read() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let grants = vec![Grant {
        target: Target::Table(c.table.clone()),
        allows: EDIT,
    }];
    let role = role(&mut c.w, grants, Vec::new());
    allow_role(&mut c.w, role);
    let profile = AgentProfileId::new("scribe");
    let agent: Actor =
        c.w.agent_actor("desk", "t", Some(&profile), &mut vec![])
            .unwrap();
    let mutation = c.again(vec![c.row.clone()]);
    let refused = c.w.apply(Request {
        actor: agent,
        origin: Origin::Cli,
        mutation,
    });
    assert!(matches!(refused, Err(Error::Denied { .. })), "{refused:?}");
}

impl Customers {
    fn an_agent_starts_again(&mut self) -> ActionId {
        allow_role(&mut self.w, Template::CanManage.id());
        let profile = AgentProfileId::new("scribe");
        let actor = self
            .w
            .agent_actor("desk", "t", Some(&profile), &mut vec![])
            .unwrap();
        let mutation = self.again(vec![self.row.clone()]);
        let asked = self.w.apply(Request {
            actor,
            origin: Origin::Cli,
            mutation,
        });
        let Some(Created::Proposal(proposal)) = asked.unwrap().created else {
            panic!("a Proposal")
        };
        let approved = self.w.approve(&owner(), &Permission::Owner, &proposal);
        approved.unwrap().action
    }
}

#[test]
fn a_page_an_agent_started_again_goes_back_without_a_question_while_nobody_wrote_on_it() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let before = c.texts();
    let done = [c.an_agent_starts_again()];
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
    let back = c.w.revert_told(&owner(), &done, None).unwrap();
    assert!(matches!(back, Reverted::Applied(_)), "{back:?}");
    assert_eq!(c.texts(), before);
}

#[test]
fn what_a_person_wrote_on_a_page_an_agent_started_again_stays() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let done = [c.an_agent_starts_again()];
    c.write("Paid on Tuesday");
    let page = c.page();
    let block = c.w.views(&page, 0, 10).unwrap()[1].block.clone();
    apply(&mut c.w, splice(&page, &block, 1, 3, "Ada")).unwrap();
    let back = c.w.revert_told(&owner(), &done, None).unwrap();
    assert!(matches!(back, Reverted::Applied(_)), "{back:?}");
    let mut texts = c.texts();
    texts.sort();
    let all = [
        "# Contact",
        "Ada",
        "Called on Monday",
        "Paid on Tuesday",
        "Who calls them",
    ];
    assert_eq!(texts, all);
}

#[test]
fn a_title_a_person_gave_on_a_page_an_agent_started_again_is_told() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let done = [c.an_agent_starts_again()];
    let page = c.page();
    let view = c.w.views(&page, 0, 10).unwrap()[1].id.clone();
    let title = RenameView {
        page,
        view,
        title: "Whom to call".into(),
    };
    apply(&mut c.w, title).unwrap();
    let asked = c.w.revert_told(&owner(), &done, None).unwrap();
    assert!(matches!(asked, Reverted::Asks(_)), "{asked:?}");
}

#[test]
fn only_written_pages_count_among_the_many_chosen_ones() {
    let mut c = Customers::new();
    let table = c.table.clone();
    let rows: Vec<_> = (0..101).map(|_| common::row(&mut c.w, &table)).collect();
    for row in &rows[..100] {
        c.write_on(row, "Mine");
    }
    let again = c.again(rows.clone());
    let done = apply(&mut c.w, again.clone()).unwrap();
    assert_eq!(c.texts_of(&rows[99]), ["# Contact", "Who calls them"]);
    c.w.revert(&owner(), &[done.action]).unwrap();
    c.write_on(&rows[100], "Mine");
    let refused = apply(&mut c.w, again).unwrap_err();
    let told = "At most 100 of these Pages at once.";
    assert_eq!(refused, Error::Refused(told.into()));
}

#[test]
fn pages_with_too_many_blocks_together_do_not_start_again_at_once() {
    let mut c = Customers::new();
    let table = c.table.clone();
    let rows: Vec<_> = (0..12).map(|_| common::row(&mut c.w, &table)).collect();
    for row in &rows[1..] {
        c.write_on(row, "Mine");
    }
    let template = c.template.clone();
    let mut last = c.w.views(&template, 0, 10).unwrap()[1].id.clone();
    for _ in 2..200 {
        last = section(&mut c.w, &template, Some(&last), "More").1;
    }
    let told = "At most 10 of these Pages at once: each has 200 Blocks.";
    let again = c.again(rows.clone());
    let refused = apply(&mut c.w, again);
    assert_eq!(refused.unwrap_err(), Error::Refused(told.into()));
    assert_eq!(
        c.texts_of(&rows[1]),
        ["# Contact", "Who calls them", "Mine"]
    );

    let again = c.again([&rows[..2], &rows[1..2]].concat());
    apply(&mut c.w, again).unwrap();
    assert_eq!(c.texts_of(&rows[1]).len(), 200);
}

impl Customers {
    fn starts_again(&mut self) -> Applied {
        let again = self.again(vec![self.row.clone()]);
        apply(&mut self.w, again).unwrap()
    }

    fn written_on_three_devices() -> [Self; 3] {
        let mut c = Self::new();
        c.write("Called on Monday");
        c.change_template("Who pays them");
        c.on_devices()
    }
}

const OLD: [&str; 3] = ["# Contact", "Who calls them", "Called on Monday"];
const ANEW: [&str; 2] = ["# Contact", "Who pays them"];

#[test]
fn devices_that_start_a_page_again_offline_end_with_one_set_of_blocks() {
    let [mut desk, mut laptop, mut phone] = Customers::written_on_three_devices();
    let done = desk.starts_again();
    laptop.starts_again();
    laptop.write("Paid on Tuesday");
    let page = desk.page();
    let block = desk.w.views(&page, 0, 10).unwrap()[1].block.clone();
    apply(&mut desk.w, splice(&page, &block, 1, 3, "Ada")).unwrap();
    let texts = all_agree(&mut desk, &mut laptop, &mut phone);
    assert_eq!(texts, ["# Contact", "Ada pays them", "Paid on Tuesday"]);

    desk.w.revert(&owner(), &[done.action]).unwrap();
    let texts = all_agree(&mut desk, &mut laptop, &mut phone);
    let mut all = [&OLD[..], &["Paid on Tuesday"]].concat();
    let mut texts = texts;
    all.sort_unstable();
    texts.sort();
    assert_eq!(texts, all);
}

#[test]
fn one_undo_takes_back_what_two_devices_started_again() {
    for later in [false, true] {
        let [mut desk, mut laptop, mut phone] = Customers::written_on_three_devices();
        let done = [desk.starts_again(), laptop.starts_again()];
        assert_eq!(all_agree(&mut desk, &mut laptop, &mut phone), ANEW);
        let [first, second] = done.map(|done| done.action);
        match later {
            true => laptop.w.revert(&owner(), &[second]).unwrap(),
            false => desk.w.revert(&owner(), &[first]).unwrap(),
        };
        assert_eq!(all_agree(&mut desk, &mut laptop, &mut phone), OLD);
    }
}

#[test]
fn devices_that_start_again_from_other_versions_of_the_template_lose_nothing() {
    for turned in [false, true] {
        let [mut desk, mut laptop, mut phone] = Customers::written_on_three_devices();
        laptop.change_template("Who writes to them");
        desk.starts_again();
        laptop.starts_again();
        let mut texts = match turned {
            true => all_agree(&mut laptop, &mut desk, &mut phone),
            false => all_agree(&mut desk, &mut laptop, &mut phone),
        };
        texts.sort();
        assert_eq!(texts, ["# Contact", "Who pays them", "Who writes to them"]);
        assert_eq!(phone.shown().0.len(), 2);
    }
}

#[test]
fn an_undo_on_one_device_never_empties_a_page_the_other_started_again() {
    for letters in 1..=40 {
        let [mut desk, mut laptop, mut phone] = Customers::written_on_three_devices();
        for (device, letters) in [(&mut desk, 20), (&mut laptop, letters)] {
            let noted = device.write(&"x".repeat(letters));
            device.w.revert(&owner(), &[noted.action]).unwrap();
        }
        laptop.starts_again();
        let done = desk.starts_again();
        desk.w.revert(&owner(), &[done.action]).unwrap();
        let texts = all_agree(&mut desk, &mut laptop, &mut phone);
        for part in ["# Contact", "Who "] {
            let part = texts.iter().any(|text| text.starts_with(part));
            assert!(part, "{letters} letters: {texts:?}");
        }
        match letters {
            1..=20 => assert_eq!(texts, OLD),
            40 => assert_eq!(texts, ANEW),
            _ => {}
        }
    }
}

struct Round {
    c: Customers,
    began: Option<(ActionId, BTreeSet<String>)>,
}

#[test]
fn devices_agree_on_pages_started_again_in_any_order() {
    let seeds = std::env::var("START_AGAIN_SEEDS").ok();
    let seeds = seeds.map_or(30, |seeds| seeds.parse().unwrap());
    for seed in 1..=seeds {
        rounds_of_starting_again(seed);
    }
}

fn rounds_of_starting_again(seed: u64) {
    let mut random = common::Random::of(seed);
    let mut c = Customers::new();
    c.write("own-0.");
    let mut devices: [Round; 2] = c.on_devices().map(|c| Round { c, began: None });
    let mut kept = BTreeSet::from(["own-0.".to_owned()]);
    let mut count = 0;
    for round in 0..6 {
        let mut either = BTreeSet::new();
        let mut gone = BTreeSet::new();
        let mut new_template = false;
        let mut undone = false;
        for step in 0..8 {
            let device = &mut devices[random.below(2)];
            count += 1;
            match random.below(6) {
                0..3 => {
                    let word = format!("own-{count}.");
                    device.c.write(&word);
                    kept.insert(word);
                }
                3 if step < 2 => {
                    device.c.change_template(&format!("Who asks {count}"));
                    new_template = true;
                }
                4 if device.began.is_none() => {
                    let shown = device.c.texts().into_iter();
                    let words = shown.filter(|text| text.starts_with("own-")).collect();
                    let done = device.c.starts_again();
                    device.began = Some((done.action, words));
                }
                5 if random.below(3) == 0 => {
                    if let Some((action, words)) = device.began.take() {
                        device.c.w.revert(&owner(), &[action]).unwrap();
                        either.extend(words);
                        undone = true;
                    }
                }
                _ => {}
            }
        }
        let started = devices.iter_mut().filter_map(|device| device.began.take());
        let started: Vec<_> = started.collect();
        for (_, words) in &started {
            gone.extend(words.iter().cloned());
        }
        let [first, second] = &mut devices;
        first.c.receive(&mut [&mut second.c]);
        second.c.receive(&mut [&mut first.c]);
        let shown = first.c.shown();
        let told = format!("seed {seed}, round {round}: {:?}", shown.1);
        assert_eq!(second.c.shown(), shown, "{told}");
        assert!(!shown.1.is_empty(), "{told}");
        let words: Vec<_> = shown
            .1
            .iter()
            .filter(|text| text.starts_with("own-"))
            .collect();
        let unique: BTreeSet<_> = words.iter().map(|word| (*word).clone()).collect();
        assert_eq!(unique.len(), words.len(), "{told}");
        for word in kept.difference(&gone) {
            assert!(
                either.contains(word) || unique.contains(word),
                "{word} in {told}"
            );
        }
        for word in gone.difference(&either) {
            assert!(!unique.contains(word), "{word} in {told}");
        }
        if !undone && !new_template && !started.is_empty() {
            let rest = shown.1.iter().filter(|text| !text.starts_with("own-"));
            assert_eq!(rest.count(), 2, "{told}");
        }
        kept = unique;
    }
}
