use std::cmp::Ordering;

use crate::{Error, Place};

const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const SMALLEST: &[u8] = b"A00000000000000000000000000";

pub(crate) const WITHIN: char = '!';

pub(crate) const MAX_KEY: usize = 1_000;

pub(crate) type Gone = (String, String);

pub(crate) type Spot<'a> = (Option<&'a str>, &'a str);

pub(crate) trait Ordered {
    fn spot(&self) -> Spot<'_>;
}

impl Ordered for Gone {
    fn spot(&self) -> Spot<'_> {
        (Some(&self.0), &self.1)
    }
}

pub(crate) fn usable(key: Option<&str>) -> Option<&str> {
    key.filter(|key| {
        let mut parts = key.split(WITHIN).enumerate();
        let fits = |(at, part): (usize, &str)| match at % 2 {
            0 => integer(part.as_bytes()).is_some(),
            _ => !part.is_empty(),
        };
        key.len() <= MAX_KEY && key.matches(WITHIN).count() % 2 == 0 && parts.all(fits)
    })
}

pub(crate) fn as_placed(key: &str, id: &str, others: &[String]) -> String {
    let tied = others
        .iter()
        .filter(|other| own(Some(other)) == own(Some(key)));
    if usable(Some(key)).is_none() || tied.count() < 2 {
        return key.into();
    }
    let first = [SMALLEST, &midpoint(b"", None)].concat();
    let first = String::from_utf8(first).expect("ASCII digits");
    let placed = [key, id, &first].join(&WITHIN.to_string());
    match placed.len() > MAX_KEY {
        true => key.into(),
        false => placed,
    }
}

fn own(key: Option<&str>) -> Option<&str> {
    key.map(|key| key.split_once(WITHIN).map_or(key, |(own, _)| own))
}

fn within<'a>((key, id): Spot<'a>) -> impl Iterator<Item = &'a str> {
    let path = key.and_then(|key| key.split_once(WITHIN));
    let path = path.map(|(_, path)| path.split(WITHIN));
    path.into_iter().flatten().chain([id])
}

pub(crate) fn compare(one: Spot<'_>, other: Spot<'_>) -> Ordering {
    let equal = || within(one).cmp(within(other));
    own(one.0).cmp(&own(other.0)).then_with(equal)
}

pub(crate) fn order(one: &impl Ordered, other: &impl Ordered) -> Ordering {
    compare(one.spot(), other.spot())
}

fn value(digit: u8) -> usize {
    DIGITS.iter().position(|&d| d == digit).unwrap_or(0)
}

pub(crate) fn at(
    living: &[impl Ordered],
    gone: &[Gone],
    place: Place<&str>,
) -> Result<String, Error> {
    match beside(living, gone, &place) {
        Err(Error::TooLong) if !gone.is_empty() => beside(living, &[], &place),
        found => found,
    }
}

pub(crate) fn spread(
    near: &mut Vec<Gone>,
    gone: &[Gone],
    place: Place<&str>,
    ids: &[&str],
) -> Result<(), Error> {
    let middle = ids.len() / 2;
    let Some(id) = ids.get(middle) else {
        return Ok(());
    };
    let placed = (at(near, gone, place.clone())?, (*id).to_owned());
    let index = near.partition_point(|known| order(known, &placed).is_lt());
    near.insert(index, placed);
    spread(near, gone, place, &ids[..middle])?;
    spread(near, gone, Place::After(*id), &ids[middle + 1..])
}

fn beside(living: &[impl Ordered], gone: &[Gone], place: &Place<&str>) -> Result<String, Error> {
    let unusable = |item: &Spot<'_>| usable(item.0).is_none();
    let index = match place {
        Place::First => 0,
        Place::After(after) => {
            let mut below = living.iter().map(Ordered::spot);
            let at = below.position(|item| item.1 == *after);
            let at = at.ok_or(Error::NotFound)?;
            match unusable(&living[at].spot()) {
                true => at + 1 + below.take_while(unusable).count(),
                false => at + 1,
            }
        }
        Place::Last => living.len(),
    };
    let above = index.checked_sub(1).map(|at| living[at].spot());
    let below = living.get(index).map(Ordered::spot);
    if below.as_ref().is_some_and(unusable) {
        return Err(Error::TooLong);
    }
    let by = |one: &Spot<'_>, other: &Spot<'_>| compare(*one, *other);
    let (above, below) = match place {
        Place::Last => {
            let mut ending = gone.iter().rev().map(Ordered::spot);
            let last = ending.find(|item| !unusable(item));
            (above.into_iter().chain(last).max_by(by), None)
        }
        _ => {
            let passed =
                |item: &Gone| above.is_some_and(|above| compare(item.spot(), above).is_lt());
            let following = gone[gone.partition_point(passed)..].iter();
            let next = following.map(Ordered::spot).find(|item| !unusable(item));
            (above, below.into_iter().chain(next).min_by(by))
        }
    };
    let tied = above
        .zip(below)
        .filter(|(above, below)| !unusable(above) && own(above.0) == own(below.0));
    let key = match tied {
        Some((above, below)) => inside(above, below)?,
        None => between(above.and_then(|item| item.0), below.and_then(|item| item.0))?,
    };
    if key.len() > MAX_KEY {
        return Err(Error::TooLong);
    }
    Ok(key)
}

fn inside(above: Spot<'_>, below: Spot<'_>) -> Result<String, Error> {
    let upper: Vec<&str> = within(above).collect();
    let lower: Vec<&str> = within(below).collect();
    let mut at = 1;
    while at < upper.len() && lower.get(..=at) == Some(&upper[..=at]) {
        at += 2;
    }
    let next = lower.get(at).filter(|_| lower[..at] == upper[..at]);
    let key = between(upper.get(at).copied(), next.copied())?;
    let own = own(above.0).unwrap_or_default();
    let parts = [&[own][..], &upper[..at], &[key.as_str()]].concat();
    Ok(parts.join(&WITHIN.to_string()))
}

pub(crate) fn between(before: Option<&str>, after: Option<&str>) -> Result<String, Error> {
    let before = own(usable(before)).map(str::as_bytes);
    let after = own(usable(after))
        .map(str::as_bytes)
        .filter(|after| before.is_none_or(|before| before < *after));
    let key = key_between(before, after);
    if key.len() > MAX_KEY {
        return Err(Error::TooLong);
    }
    Ok(String::from_utf8(key).expect("ASCII digits"))
}

fn key_between(before: Option<&[u8]>, after: Option<&[u8]>) -> Vec<u8> {
    match (before, after) {
        (None, None) => b"a0".to_vec(),
        (None, Some(after)) => {
            let int = integer(after).expect("a valid key");
            if int == SMALLEST {
                return [int, &midpoint(b"", Some(&after[int.len()..]))].concat();
            }
            if int.len() < after.len() {
                return int.to_vec();
            }
            match decrement(int) {
                Some(smaller) if smaller == SMALLEST => [SMALLEST, &midpoint(b"", None)].concat(),
                Some(smaller) => smaller,
                None => [int, &midpoint(b"", Some(&after[int.len()..]))].concat(),
            }
        }
        (Some(before), None) => {
            let int = integer(before).expect("a valid key");
            increment(int).unwrap_or_else(|| [int, &midpoint(&before[int.len()..], None)].concat())
        }
        (Some(before), Some(after)) => {
            let (low, high) = (
                integer(before).expect("a valid key"),
                integer(after).expect("a valid key"),
            );
            if low == high {
                return [
                    low,
                    &midpoint(&before[low.len()..], Some(&after[high.len()..])),
                ]
                .concat();
            }
            match increment(low) {
                Some(next) if next.as_slice() < after => next,
                _ => [low, &midpoint(&before[low.len()..], None)].concat(),
            }
        }
    }
}

fn integer(key: &[u8]) -> Option<&[u8]> {
    let length = match *key.first()? {
        head @ b'a'..=b'z' => usize::from(head - b'a') + 2,
        head @ b'A'..=b'Z' => usize::from(b'Z' - head) + 2,
        _ => return None,
    };
    let fraction = key.get(length..)?;
    let valid = key != SMALLEST
        && key[1..].iter().all(|digit| DIGITS.contains(digit))
        && fraction.last() != Some(&b'0');
    valid.then(|| &key[..length])
}

fn increment(int: &[u8]) -> Option<Vec<u8>> {
    let (head, mut digits) = (int[0], int[1..].to_vec());
    for digit in digits.iter_mut().rev() {
        if *digit == DIGITS[DIGITS.len() - 1] {
            *digit = DIGITS[0];
        } else {
            *digit = DIGITS[value(*digit) + 1];
            return Some([&[head], digits.as_slice()].concat());
        }
    }
    match head {
        b'Z' => Some(vec![b'a', DIGITS[0]]),
        b'z' => None,
        _ => {
            let head = head + 1;
            if head > b'a' {
                digits.push(DIGITS[0]);
            } else {
                digits.pop();
            }
            Some([&[head], digits.as_slice()].concat())
        }
    }
}

fn decrement(int: &[u8]) -> Option<Vec<u8>> {
    let (head, mut digits) = (int[0], int[1..].to_vec());
    for digit in digits.iter_mut().rev() {
        if *digit == DIGITS[0] {
            *digit = DIGITS[DIGITS.len() - 1];
        } else {
            *digit = DIGITS[value(*digit) - 1];
            return Some([&[head], digits.as_slice()].concat());
        }
    }
    match head {
        b'a' => Some(vec![b'Z', DIGITS[DIGITS.len() - 1]]),
        b'A' => None,
        _ => {
            let head = head - 1;
            if head < b'Z' {
                digits.push(DIGITS[DIGITS.len() - 1]);
            } else {
                digits.pop();
            }
            Some([&[head], digits.as_slice()].concat())
        }
    }
}

fn midpoint(mut before: &[u8], mut after: Option<&[u8]>) -> Vec<u8> {
    let digit = |key: &[u8], i: usize| key.get(i).copied().unwrap_or(DIGITS[0]);
    let mut key = Vec::new();
    loop {
        if let Some(bound) = after {
            let shared = (0..bound.len())
                .take_while(|&i| digit(before, i) == bound[i])
                .count();
            if shared > 0 {
                key.extend_from_slice(&bound[..shared]);
                before = before.get(shared..).unwrap_or(&[]);
                after = Some(&bound[shared..]);
                continue;
            }
        }
        let low = value(digit(before, 0));
        let high = after.map_or(DIGITS.len(), |after| value(after[0]));
        if high - low > 1 {
            key.push(DIGITS[(low + high).div_ceil(2)]);
            return key;
        }
        if let Some(after) = after.filter(|after| after.len() > 1) {
            key.push(after[0]);
            return key;
        }
        key.push(DIGITS[low]);
        before = before.get(1..).unwrap_or(&[]);
        after = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{Gone, MAX_KEY, at, between, midpoint, order, usable};
    use crate::{Error, Place};

    fn list(sorted: &[(&str, &str)]) -> Vec<Gone> {
        let item = |(id, key): &(&str, &str)| (key.to_string(), id.to_string());
        sorted.iter().map(item).collect()
    }

    fn place(sorted: &[(&str, &str)], spot: Place<&str>) -> Result<String, Error> {
        at(&list(sorted), &[], spot)
    }

    fn insert(list: &mut Vec<Gone>, item: Gone) -> usize {
        let index = list.partition_point(|known| order(known, &item).is_lt());
        list.insert(index, item);
        index
    }

    #[test]
    fn keys_order_between_any_neighbors_and_stay_short_at_the_ends() {
        let sorted = [("x", "a0"), ("y", "a0"), ("z", "a1")];
        for (at, (id, _)) in sorted.iter().enumerate() {
            for new in ["a", "x", "y", "zz"] {
                let after = place(&sorted, Place::After(id)).unwrap();
                let index = insert(&mut list(&sorted), (after, new.into()));
                assert_eq!(index, at + 1, "{id} {new}");
            }
        }
        assert!(place(&sorted, Place::First).unwrap().as_str() < "a0");
        assert!(place(&sorted, Place::Last).unwrap().as_str() > "a1");
        assert_eq!(place(&sorted, Place::After("w")), Err(Error::NotFound));
        let mut keys = vec![between(None, None).unwrap()];
        for round in 0..200 {
            let i = (round * 7) % (keys.len() + 1);
            let key = between(
                i.checked_sub(1).map(|j| keys[j].as_str()),
                keys.get(i).map(String::as_str),
            );
            keys.insert(i, key.unwrap());
        }
        assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));
        let (mut last, mut first) = (between(None, None).unwrap(), between(None, None).unwrap());
        for _ in 0..10_000 {
            (last, first) = (
                between(Some(&last), None).unwrap(),
                between(None, Some(&first)).unwrap(),
            );
        }
        assert!(last.len() <= 4 && first.len() <= 4, "{last} {first}");
        let high = format!("A{}1", "0".repeat(25));
        let lower = between(None, Some(&high)).unwrap();
        assert!(between(None, Some(&lower)).unwrap() < lower && lower < high);
        let fraction = "z".repeat(100_000);
        assert_eq!(
            midpoint(fraction.as_bytes(), None),
            format!("{fraction}V").into_bytes()
        );
    }

    #[test]
    fn a_key_past_the_cap_is_refused_and_an_unusable_neighbor_counts_as_none() {
        let after = |lower: &str| place(&[("x", lower), ("y", "a1")], Place::After("x"));
        let longest = format!("a0{}", "z".repeat(MAX_KEY - 3));
        assert_eq!(after(&longest).unwrap().len(), MAX_KEY);
        assert!(matches!(after(&format!("{longest}z")), Err(Error::TooLong)));
        let over = format!("a0{}", "z".repeat(MAX_KEY));
        for unusable in ["", "!", "a0!x", "a0!!a0", "a0!x!", "a0!x!!", over.as_str()] {
            assert_eq!(usable(Some(unusable)), None);
            let sorted = [("x", unusable), ("y", "a1")];
            assert!(matches!(place(&sorted, Place::First), Err(Error::TooLong)));
            assert!(place(&sorted, Place::After("x")).unwrap().as_str() < "a1");
            let living = list(&[("x", "a0"), ("y", "a1")]);
            let gone = list(&[("g", unusable)]);
            for spot in [Place::First, Place::After("x"), Place::Last] {
                let alone = at(&living, &[], spot.clone());
                assert_eq!(at(&living, &gone, spot), alone, "{unusable}");
            }
        }
        assert_eq!(between(Some(&over), Some("a1")), between(None, Some("a1")));
    }

    #[test]
    fn a_place_between_equals_takes_thousands_and_deleted_ones_never_fill_a_gap() {
        let equals = list(&[("x", "a0"), ("y", "a0")]);
        let mut below = equals.clone();
        for _ in 0..5_000 {
            let key = at(&below, &[], Place::After("x")).unwrap();
            assert_eq!(insert(&mut below, (key, "n".into())), 1);
        }
        let mut chain = equals.clone();
        for nth in 0..5_000 {
            let above = chain[nth].1.clone();
            let key = at(&chain, &[], Place::After(&above)).unwrap();
            assert!(key.len() < 20, "{key}");
            assert_eq!(insert(&mut chain, (key, format!("n{nth}"))), nth + 1);
        }
        for living in [equals, list(&[("x", "a0"), ("y", "a1")])] {
            let mut gone = Vec::new();
            for _ in 0..10_000 {
                let key = at(&living, &gone, Place::After("x")).unwrap();
                insert(&mut gone, (key, "n".into()));
            }
        }
    }
}
