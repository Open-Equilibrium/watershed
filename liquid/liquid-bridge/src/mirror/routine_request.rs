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
            schedule: Some(self.times.mirror()),
            damaged: false,
            asked_ms: self.asked,
            declined: self.declined,
            unsettled: self.state.tried(),
        }
    }
}

impl BridgeRoutineRequest {
    pub(crate) fn damaged(id: String, raw: &str) -> Self {
        let mut data: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
        let text = |field: &str| data[field].as_str().unwrap_or_default().to_owned();
        Self {
            unsettled: !RoutineRequest::still_waiting(&id, raw),
            id,
            host: text("host"),
            thread: text("thread"),
            title: blanks(&text("title").name()),
            prompt: blanks(&text("prompt").text()),
            asked_ms: data["asked"]
                .as_i64()
                .filter(|ms| (1..=8_640_000_000_000_000).contains(ms))
                .unwrap_or_default(),
            schedule: data
                .get_mut("times")
                .and_then(|times| serde_json::from_value::<RoutineTimes>(times.take()).ok())
                .filter(RoutineTimes::valid)
                .map(Mirror::mirror),
            declined: false,
            damaged: true,
        }
    }
}
