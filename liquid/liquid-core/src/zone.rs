use std::cell::OnceCell;
use std::ffi::OsStr;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::GroupUnit;
use crate::chart_axis::Stride;
use crate::moving_date::Today;
use crate::store::Store;
use crate::{Workspace, clock};

const DAY: i64 = 86_400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Zone(TimeZone);

#[cfg(test)]
impl Zone {
    pub(crate) const UTC: Self = Self(TimeZone::UTC);
}

impl Zone {
    pub(crate) fn here() -> Self {
        Self::set_on_this_device(std::env::var_os("TZ").as_deref())
    }

    fn set_on_this_device(named: Option<&OsStr>) -> Self {
        let named = named.map(OsStr::as_encoded_bytes);
        Self(TimeZone::try_system_with_tz_env(named).unwrap_or(TimeZone::UTC))
    }

    pub(crate) fn day(&self, at: i64) -> i64 {
        let known = Timestamp::from_second(at);
        let offset = known.map_or(0, |at| self.0.to_offset(at).seconds());
        let here = i128::from(at) + i128::from(offset);
        here.div_euclid(DAY.into()) as i64
    }

    pub(crate) fn midnight(&self, day: i64) -> i64 {
        let start = day.saturating_mul(DAY);
        let begins = || {
            let date = TimeZone::UTC.to_datetime(Timestamp::from_second(start).ok()?);
            let there = date
                .to_zoned_datetime(self.0.clone())
                .ok()?
                .start_of_day()
                .ok()?;
            Some(there.timestamp().as_second())
        };
        begins().unwrap_or(start)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Moment {
    pub(crate) at: i64,
    pub(crate) zone: Zone,
}

impl Moment {
    pub(crate) fn now(zone: Zone) -> Self {
        let at = clock::since_epoch().as_secs() as i64;
        Self { at, zone }
    }

    pub(crate) fn day(&self) -> i64 {
        self.zone.day(self.at)
    }
}

impl<S: Store> Workspace<S> {
    pub fn on_one_day<T>(&mut self, read: impl FnOnce(&mut Self) -> T) -> T {
        if self.read_at.is_some() {
            return read(self);
        }
        self.read_at = Some(OnceCell::new());
        let done = catch_unwind(AssertUnwindSafe(|| read(self)));
        self.read_at = None;
        done.unwrap_or_else(|panic| resume_unwind(panic))
    }

    pub(crate) fn moment(&self) -> Moment {
        let now = || Moment::now(self.zone());
        match &self.read_at {
            Some(held) => held.get_or_init(now).clone(),
            None => now(),
        }
    }

    pub fn begin_weeks(&mut self, days_after_monday: i64) {
        self.week_begins = days_after_monday.rem_euclid(7);
    }

    pub fn week_begins(&self) -> i64 {
        self.week_begins
    }

    pub(crate) fn stride(&self, unit: GroupUnit) -> Stride {
        Stride {
            unit,
            week_begins: self.week_begins,
        }
    }

    fn zone(&self) -> Zone {
        #[cfg(any(test, feature = "test-clock"))]
        if let Some(zone) = &self.stands_in {
            return zone.clone();
        }
        Zone::here()
    }

    pub(crate) fn today(&self) -> Today {
        Today {
            day: self.moment().day(),
            week_begins: self.week_begins,
        }
    }
}

#[cfg(any(test, feature = "test-clock"))]
impl<S: Store> Workspace<S> {
    pub fn stand_in(&mut self, zone: &str) {
        let known = TimeZone::get(zone).or_else(|_| TimeZone::posix(zone));
        self.stands_in = known.ok().map(Zone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart_axis::day_of;

    fn named(name: &str) -> Zone {
        Zone(TimeZone::get(name).unwrap())
    }

    #[test]
    fn a_read_that_fails_does_not_keep_its_moment() {
        let person = crate::PersonId::new("benni");
        let mut w = Workspace::create(person, crate::MemoryStore::default()).unwrap();
        w.stand_in("UTC");
        let failed = catch_unwind(AssertUnwindSafe(|| {
            w.on_one_day(|w| {
                w.moment();
                w.stand_in("America/New_York");
                w.on_one_day(|w| assert_eq!(w.moment().zone, named("UTC")));
                assert_eq!(w.moment().zone, named("UTC"));
                resume_unwind(Box::new("failed"));
            });
        }));
        assert_eq!(failed.unwrap_err().downcast_ref(), Some(&"failed"));
        assert_eq!(w.moment().zone, named("America/New_York"));
    }

    #[test]
    fn a_day_begins_at_its_first_moment_whatever_the_clocks_do() {
        for (zone, day, begins) in [
            ("UTC", "2026-03-29", 0),
            ("America/New_York", "2026-01-15", 5 * 60),
            ("Europe/Vienna", "2026-03-29", -60),
            ("Europe/Vienna", "2026-03-30", -2 * 60),
            ("Europe/Vienna", "2026-10-26", -60),
            ("America/Sao_Paulo", "2018-11-04", 3 * 60),
            ("America/Havana", "2026-11-01", 4 * 60),
            ("America/Toronto", "1919-03-31", 4 * 60 + 30),
        ] {
            let (zone, day) = (named(zone), day_of(day));
            let begins = day * DAY + begins * 60;
            assert_eq!(zone.midnight(day), begins, "{zone:?}");
            assert_eq!([begins - 1, begins].map(|at| zone.day(at)), [day - 1, day]);
        }
    }

    #[test]
    fn a_moment_no_calendar_reaches_still_has_a_day() {
        let zone = named("Europe/Vienna");
        for at in [i64::MIN, i64::MAX] {
            assert_eq!(zone.day(at), at.div_euclid(DAY));
            assert_eq!(zone.midnight(at), at);
        }
    }

    #[test]
    fn a_zone_that_changes_on_the_device_counts_at_once() {
        let set = |name: &str| Zone::set_on_this_device(Some(OsStr::new(name)));
        let evening = day_of("2027-01-01") * DAY + 3_600;
        for _ in 0..2 {
            assert_eq!(set("Europe/Vienna").day(evening), day_of("2027-01-01"));
            assert_eq!(set("America/New_York").day(evening), day_of("2026-12-31"));
        }
    }
}
