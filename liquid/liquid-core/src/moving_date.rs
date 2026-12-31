use serde::{Deserialize, Serialize};

use crate::chart_axis::{Stride, date_of};
use crate::{Database, Filter, GroupUnit, Match};

stored_words::stored_words! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum MovingDate {
        Today = "today",
        Tomorrow = "tomorrow",
        ThisWeek = "this week",
        NextSevenDays = "next 7 days",
        ThisMonth = "this month",
        PastSevenDays = "past 7 days",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Today {
    pub(crate) day: i64,
    pub(crate) week_begins: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeantDays {
    pub field: String,
    pub moving: MovingDate,
    pub from: String,
    pub until: String,
}

impl MovingDate {
    pub(crate) fn said(self) -> (&'static str, &'static str) {
        let test = match self {
            Self::Today | Self::Tomorrow => "is",
            Self::ThisWeek | Self::ThisMonth => "is in",
            Self::NextSevenDays | Self::PastSevenDays => "is in the",
        };
        (test, self.word())
    }

    pub(crate) fn named(text: &str) -> Option<Self> {
        Self::of(&text.trim().to_lowercase())
    }

    fn days(self, now: Today) -> (String, String) {
        let today = now.day;
        let whole = |unit: GroupUnit| {
            let stride = Stride {
                unit,
                week_begins: now.week_begins,
            };
            let first = stride.first_day(today);
            (first, stride.next(first) - 1)
        };
        let (from, until) = match self {
            Self::Today => (today, today),
            Self::Tomorrow => (today + 1, today + 1),
            Self::ThisWeek => whole(GroupUnit::Week),
            Self::NextSevenDays => (today, today + 6),
            Self::ThisMonth => whole(GroupUnit::Month),
            Self::PastSevenDays => (today - 6, today),
        };
        (date_of(from), date_of(until))
    }
}

impl Match {
    pub(crate) fn on(&self, today: Today) -> Option<Self> {
        let Self::Moving(moving) = self else {
            return None;
        };
        let (from, until) = moving.days(today);
        Some(Self::Between(from, until))
    }
}

pub(crate) fn settle<'a>(filters: impl IntoIterator<Item = &'a mut Filter>, today: Today) {
    for filter in filters {
        if let Some(days) = filter.matches.on(today) {
            filter.matches = days;
        }
    }
}

pub(crate) fn meant<'a>(
    database: &Database,
    filters: impl IntoIterator<Item = &'a Filter>,
    today: Today,
) -> Vec<MeantDays> {
    let filters = filters.into_iter();
    let moving = filters.filter_map(|filter| {
        let Match::Moving(moving) = filter.matches else {
            return None;
        };
        let (from, until) = moving.days(today);
        Some(MeantDays {
            field: database.field(&filter.field).ok()?.name.clone(),
            moving,
            from,
            until,
        })
    });
    moving.collect()
}
