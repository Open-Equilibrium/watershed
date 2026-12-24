use crate::error::limit;
use crate::{AppError, MAX_CSS_STEPS};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

const NOTED: usize = 16;

type Asked = (usize, usize, u8);

pub struct Work {
    left: Cell<usize>,
    over: Cell<bool>,
    place: RefCell<Option<String>>,
    known: RefCell<HashMap<Asked, bool>>,
}

impl Default for Work {
    fn default() -> Self {
        Self {
            left: Cell::new(MAX_CSS_STEPS),
            over: Cell::new(false),
            place: RefCell::default(),
            known: RefCell::default(),
        }
    }
}

impl Work {
    pub fn follow(&mut self, before: &Self) {
        self.left.set(before.left.get());
    }

    pub fn spend(&self, steps: usize) -> bool {
        match self.left.get().checked_sub(steps) {
            Some(left) => self.left.set(left),
            None => self.over.set(true),
        }
        !self.over.get()
    }

    pub fn turns(&self) -> usize {
        let left = self.left.get();
        left / (2 * (MAX_CSS_STEPS - left).max(1))
    }

    pub fn blame(&self, place: impl FnOnce() -> String) {
        if self.over.get() {
            self.place.borrow_mut().get_or_insert_with(place);
        }
    }

    pub fn check(&self) -> Result<(), AppError> {
        if !self.over.get() {
            return Ok(());
        }
        let place = self.place.borrow();
        let place = place.as_deref().unwrap_or("the App view");
        Err(limit(format!(
            "{place}: the styles of the App view take more than {MAX_CSS_STEPS} steps; use simpler selectors, shorter values or fewer elements"
        )))
    }

    pub fn once(&self, asked: Asked, find: impl FnOnce() -> bool) -> bool {
        if let Some(known) = self.known.borrow().get(&asked) {
            return *known;
        }
        let found = find();
        if self.spend(NOTED) {
            self.known.borrow_mut().insert(asked, found);
        }
        found
    }
}
