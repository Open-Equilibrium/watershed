use std::collections::BTreeMap;

use super::wander::Dice;
use crate::Place;
use crate::sort_key::{Gone, WITHIN, at, order};

#[derive(Clone)]
struct Item {
    key: String,
    gone: bool,
    stamp: (usize, usize),
}

#[derive(Clone, Default)]
struct Device(BTreeMap<String, Item>);

impl Device {
    fn sorted(&self, gone: bool) -> Vec<Gone> {
        let all = self.0.iter().filter(|(_, item)| item.gone == gone);
        let mut all: Vec<Gone> = all
            .map(|(id, item)| (item.key.clone(), id.clone()))
            .collect();
        all.sort_by(order);
        all
    }

    fn receive(&mut self, other: &Self) {
        for (id, item) in &other.0 {
            let known = self.0.entry(id.clone()).or_insert_with(|| item.clone());
            if known.stamp < item.stamp {
                *known = item.clone();
            }
        }
    }
}

#[test]
fn two_devices_that_add_move_delete_and_bring_back_keep_one_order() {
    let (mut deepest, mut ties) = (0, 0);
    for seed in 0..200 {
        let mut dice = Dice(seed);
        let mut devices = [Device::default(), Device::default()];
        for step in 1..120 {
            let on = dice.below(2);
            let stamp = (step, on);
            let device = &mut devices[on];
            let mut living = device.sorted(false);
            let gone = device.sorted(true);
            let some = |list: &[Gone], at: usize| list[at % list.len()].1.clone();
            let roll = dice.below(64);
            match dice.below(10) {
                0 if living.len() > 1 => {
                    let item = device.0.get_mut(&some(&living, roll)).unwrap();
                    (item.gone, item.stamp) = (true, stamp);
                }
                1 if !gone.is_empty() => {
                    let item = device.0.get_mut(&some(&gone, roll)).unwrap();
                    (item.gone, item.stamp) = (false, stamp);
                }
                choice @ 2..=7 => {
                    let mut id = format!("{:02x}{step}", dice.below(256));
                    if choice == 2 && living.len() > 1 {
                        id = some(&living, roll);
                        living.retain(|known| known.1 != id);
                    }
                    let above = dice.below(living.len() + 2);
                    let (place, expected) = match living.get(above) {
                        Some((_, after)) => (Place::After(after.as_str()), above + 1),
                        None if above == living.len() => (Place::First, 0),
                        None => (Place::Last, living.len()),
                    };
                    let key = at(&living, &gone, place.clone()).unwrap();
                    let item = Item {
                        key: key.clone(),
                        gone: false,
                        stamp,
                    };
                    deepest = deepest.max(key.matches(WITHIN).count() / 2);
                    device.0.insert(id.clone(), item);
                    let shown = device.sorted(false);
                    assert_eq!(shown[expected].1, id, "seed {seed} step {step}");
                    let mut all = device.sorted(true);
                    all.extend(shown);
                    all.sort_by(order);
                    let found = all.iter().position(|known| known.1 == id).unwrap();
                    if let Place::After(after) = place {
                        assert_eq!(all[found - 1].1, after, "seed {seed} step {step}");
                    }
                }
                8 => {
                    let [one, other] = &mut devices;
                    one.receive(other);
                    other.receive(one);
                    let shown = one.sorted(false);
                    let mut mirrored = other.sorted(false);
                    mirrored.reverse();
                    mirrored.sort_by(order);
                    assert_eq!(shown, mirrored);
                    ties += shown.windows(2).filter(|two| two[0].0 == two[1].0).count();
                }
                _ => {}
            }
        }
    }
    assert!(deepest > 1 && ties > 100, "{deepest} {ties}");
}
