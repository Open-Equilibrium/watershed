use std::collections::{VecDeque, vec_deque};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Snapshot, ThreadEvent, Turn};

pub(crate) const RESUME: Duration = Duration::from_secs(5 * 60);

pub(super) const REMEMBERED: usize = 1024 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct StreamPoint {
    pub stream: String,
    pub count: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Resumed {
    Missed {
        events: Vec<ThreadEvent>,
        point: StreamPoint,
    },
    Snapshot(Box<Snapshot>),
}

pub(super) struct Told {
    point: StreamPoint,
    recent: VecDeque<(ThreadEvent, usize)>,
    held: usize,
    room: usize,
    pub turns: Vec<Turn>,
}

impl Told {
    pub fn new(turns: Vec<Turn>, room: usize) -> Self {
        Self {
            point: StreamPoint {
                stream: crate::t3::fresh_id("stream"),
                count: 0,
            },
            recent: VecDeque::new(),
            held: 0,
            room,
            turns,
        }
    }

    pub fn point(&self) -> StreamPoint {
        self.point.clone()
    }

    pub fn record(&mut self, event: ThreadEvent, size: usize) {
        self.point.count += 1;
        self.held += footprint(size);
        self.recent.push_back((event, size));
        while self.held > self.room
            && let Some((_, size)) = self.recent.pop_front()
        {
            self.held -= footprint(size);
        }
    }

    fn since(&self, since: &StreamPoint) -> Option<vec_deque::Iter<'_, (ThreadEvent, usize)>> {
        if since.stream != self.point.stream {
            return None;
        }
        let missed = usize::try_from(self.point.count.checked_sub(since.count)?).ok()?;
        Some(self.recent.range(self.recent.len().checked_sub(missed)?..))
    }

    pub fn size_since(&self, since: &StreamPoint) -> Option<usize> {
        Some(self.since(since)?.map(|(_, size)| size).sum())
    }

    pub fn missed(&self, since: &StreamPoint) -> Option<(Vec<ThreadEvent>, StreamPoint)> {
        let events = self.since(since)?.map(|(event, _)| event.clone());
        Some((events.collect(), self.point()))
    }
}

fn footprint(size: usize) -> usize {
    std::mem::size_of::<(ThreadEvent, usize)>() + size
}
