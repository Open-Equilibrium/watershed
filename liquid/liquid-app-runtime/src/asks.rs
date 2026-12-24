use crate::MAX_VIEW_ASKS;
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Default)]
pub struct Asks {
    held: VecDeque<(u64, Vec<Value>)>,
    asked: u64,
}

impl Asks {
    pub fn push(&mut self, said: Vec<Value>) {
        self.asked += 1;
        self.held.push_back((self.asked, said));
        if self.held.len() > MAX_VIEW_ASKS {
            self.held.pop_front();
        }
    }

    pub fn ran(&mut self, turn: u64) {
        self.held.retain(|(asked, _)| *asked > turn);
    }

    pub fn send(&self) -> Value {
        let asks = self.held.iter().map(|(turn, said)| {
            let turn = std::iter::once(json!(turn));
            turn.chain(said.iter().cloned()).collect::<Value>()
        });
        asks.collect()
    }
}
