use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use crate::state::locked;

#[derive(Default)]
struct Course {
    closed: bool,
    running: usize,
}

#[derive(Default)]
pub(crate) struct Pieces {
    course: Mutex<Course>,
    ended: Condvar,
}

pub(crate) struct Piece<'a>(&'a Pieces);

impl Pieces {
    const ASK_AGAIN: Duration = Duration::from_millis(20);

    pub(crate) fn begin(&self) -> Option<Piece<'_>> {
        let mut course = locked(&self.course);
        if course.closed {
            return None;
        }
        course.running += 1;
        Some(Piece(self))
    }

    pub(crate) fn close(&self, cancel: impl Fn()) {
        let mut course = locked(&self.course);
        course.closed = true;
        while course.running > 0 {
            drop(course);
            cancel();
            course = locked(&self.course);
            if course.running > 0 {
                let waited = self.ended.wait_timeout(course, Self::ASK_AGAIN);
                course = waited.unwrap_or_else(PoisonError::into_inner).0;
            }
        }
    }
}

impl Drop for Piece<'_> {
    fn drop(&mut self) {
        locked(&self.0.course).running -= 1;
        self.0.ended.notify_all();
    }
}
