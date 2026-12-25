use serde::{Deserialize, Serialize};

use crate::chart_axis::{Stride, date_of};
use crate::{Database, Filter, GroupUnit, Match};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MovingDate {
    Today,
    Tomorrow,
    ThisWeek,
    NextSevenDays,
    ThisMonth,
    PastSevenDays,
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
    pub const ALL: [Self; 6] = [
        Self::Today,
        Self::Tomorrow,
        Self::ThisWeek,
        Self::NextSevenDays,
        Self::ThisMonth,
        Self::PastSevenDays,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Tomorrow => "tomorrow",
            Self::ThisWeek => "this week",
            Self::NextSevenDays => "next 7 days",
            Self::ThisMonth => "this month",
            Self::PastSevenDays => "past 7 days",
        }
    }

    pub(crate) fn said(self) -> String {
        match self {
            Self::Today | Self::Tomorrow => format!("is {}", self.words()),
            Self::ThisWeek | Self::ThisMonth => format!("is in {}", self.words()),
            Self::NextSevenDays | Self::PastSevenDays => format!("is in the {}", self.words()),
        }
    }

    pub(crate) fn named(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        Self::ALL.into_iter().find(|moving| moving.words() == text)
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
