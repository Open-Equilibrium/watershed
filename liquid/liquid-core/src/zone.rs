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

pub fn time_zones() -> Vec<String> {
    jiff::tz::db()
        .available()
        .map(|name| name.to_string())
        .collect()
}

pub fn device_zone() -> String {
    Zone::here().name().to_owned()
}

pub(crate) fn written(day: &str) -> &str {
    day.get(..10).unwrap_or(day)
}

pub(crate) fn plain(day: &str) -> String {
    day.split('[').next().unwrap_or_default().replace('T', " ")
}

pub fn stored_date(text: &str) -> Option<String> {
    let value = if text.len() == 16 && matches!(text.as_bytes()[10], b'T' | b' ') {
        format!("{}[{}]", text.replace(' ', "T"), device_zone())
    } else {
        text.to_owned()
    };
    crate::database::valid_date(&value).then_some(value)
}

pub(crate) fn instant(text: &str) -> Option<Timestamp> {
    let (time, zone) = text.strip_suffix(']')?.split_once('[')?;
    if time.len() != 16 || time.as_bytes()[10] != b'T' || zone.len() > 100 || !time.is_ascii() {
        return None;
    }
    let at = jiff::civil::DateTime::strptime("%Y-%m-%dT%H:%M", time).ok()?;
    if !crate::database::valid_date(&time[..10])
        || time.as_bytes()[13] != b':'
        || !time[11..13]
            .bytes()
            .chain(time[14..].bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let there = TimeZone::get(zone).ok()?;
    Some(at.to_zoned_datetime(there).ok()?.timestamp())
}

pub(crate) fn local_date(at: Timestamp) -> Option<String> {
    let zone = Zone::here().0;
    Some(format!(
        "{}[{}]",
        zone.to_datetime(at).strftime("%Y-%m-%dT%H:%M"),
        zone.iana_name()?
    ))
}

pub fn local_minute(text: &str) -> Option<String> {
    let at = Zone::here().0.to_datetime(instant(text)?);
    Some(at.strftime("%Y-%m-%dT%H:%M").to_string())
}

pub(crate) fn now() -> String {
    local_time(clock::now_ms() / 1000)
}

pub(crate) fn local_time(seconds: i64) -> String {
    Moment {
        at: seconds,
        zone: Zone::here(),
    }
    .local_time()
}

const DAY: i64 = 86_400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Zone(pub(crate) TimeZone);

#[cfg(test)]
impl Zone {
    pub(crate) const UTC: Self = Self(TimeZone::UTC);
}

impl Zone {
    pub(crate) fn here() -> Self {
        Self::set_on_this_device(std::env::var_os("TZ").as_deref())
    }

    fn name(&self) -> &str {
        self.0.iana_name().unwrap_or_default()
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

    pub(crate) fn local_time(&self) -> String {
        let at = Timestamp::from_second(self.at).expect("system clock in range");
        self.zone
            .0
            .to_datetime(at)
            .strftime("%Y-%m-%d %H:%M")
            .to_string()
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

    pub(crate) fn zone(&self) -> Zone {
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
    fn a_clock_without_a_zone_name_cannot_supply_a_zone_for_storage() {
        let local = Zone::set_on_this_device(Some(OsStr::new("CET-1")));
        assert!(local.name().is_empty());
        assert!(stored_date(&format!("2026-04-20T10:30[{}]", local.name())).is_none());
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
        let evening = day_of("2027-01-01") * DAY + 3_600;
        let day = |name: &str| Zone::set_on_this_device(Some(OsStr::new(name))).day(evening);
        assert_ne!(day("Europe/Vienna"), day("America/New_York"));
    }
}
