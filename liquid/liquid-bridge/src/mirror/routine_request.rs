use liquid_core::{RoutineRequest, RoutineTimes};

use super::Mirror;
use super::visible::Visible;
use crate::api::details::{BridgeSchedule, BridgeScheduleKind};
use crate::api::routine_requests::BridgeRoutineRequest;

impl Mirror<BridgeSchedule> for RoutineTimes {
    fn mirror(self) -> BridgeSchedule {
        let of = |kind| BridgeSchedule {
            kind,
            every_ms: None,
            time_of_day: None,
            weekdays: Vec::new(),
            run_at: None,
        };
        match self {
            Self::Every { minutes } => BridgeSchedule {
                every_ms: Some(i64::from(minutes) * 60_000),
                ..of(BridgeScheduleKind::Interval)
            },
            Self::Daily { at, weekdays } => BridgeSchedule {
                time_of_day: Some(at),
                weekdays: weekdays.mirror(),
                ..of(BridgeScheduleKind::FixedTime)
            },
            Self::Once { at } => BridgeSchedule {
                run_at: Some(at),
                ..of(BridgeScheduleKind::Once)
            },
        }
    }
}

fn blanks(shown: &str) -> String {
    shown.replace('\u{2800}', "<U+2800>")
}

impl Mirror<BridgeRoutineRequest> for RoutineRequest {
    fn mirror(self) -> BridgeRoutineRequest {
        BridgeRoutineRequest {
            id: self.id,
            host: self.host,
            thread: self.thread,
            title: blanks(&self.title.name()),
            prompt: blanks(&self.prompt.text()),
            schedule: self.times.mirror(),
            asked_ms: self.asked,
            declined: self.declined,
            unsettled: self.state.tried(),
        }
    }
}
