use crate::{
    AppError, MAX_DRAW_PIXEL_BYTES, MAX_PENDING_DRAW_COMMANDS, MAX_VIEW_ASKS, canvas::Weight,
    error::limit,
};
use serde_json::{Value, json};
use std::collections::VecDeque;

struct Ask {
    turn: u64,
    said: Vec<Value>,
    weight: Option<Weight>,
}

#[derive(Default)]
pub struct Asks {
    held: VecDeque<Ask>,
    asked: u64,
    sent: u64,
}

impl Asks {
    pub fn push(&mut self, said: Vec<Value>) {
        self.add(said, None);
        if self.held.iter().filter(|ask| ask.weight.is_none()).count() > MAX_VIEW_ASKS {
            let first = self.held.iter().position(|ask| ask.weight.is_none());
            first.and_then(|first| self.held.remove(first));
        }
    }

    pub fn draw(&mut self, mut said: Vec<Value>, weight: Weight) -> Result<(), AppError> {
        let sent = self.sent;
        let unsent = |ask: &&mut Ask| ask.turn > sent && !weight.reads();
        let same = |ask: &Ask| ask.weight.is_some() && ask.said[0] == said[0];
        let reads = |ask: &Ask| ask.weight.is_some_and(Weight::reads);
        let mut recent = self.held.iter_mut().rev().take_while(unsent);
        let before = recent
            .find(|ask| same(ask) || reads(ask))
            .filter(|ask| same(ask));
        match before {
            Some(before) if before.said[2..4] == said[2..4] => {
                let more = said[4].as_array_mut().map(std::mem::take);
                let list = before.said[4].as_array_mut();
                if let Some((list, more)) = list.zip(more) {
                    list.extend(more);
                }
                before.weight = before.weight.map(|held| held.and(weight));
            }
            Some(before) => {
                before.said = said;
                before.weight = Some(weight);
            }
            None => self.add(said, Some(weight)),
        }
        while self.weight().heavy() {
            let known = |ask: &Ask| ask.weight.is_some() && ask.turn <= sent;
            let Some(first) = self.held.iter().position(known) else {
                return Err(limit(format!(
                    "the App draws more than {MAX_PENDING_DRAW_COMMANDS} commands or {MAX_DRAW_PIXEL_BYTES} packed bytes on its <canvas> elements at once; draw less, or draw them one after the other with requestAnimationFrame"
                )));
            };
            self.held.remove(first);
        }
        Ok(())
    }

    fn weight(&self) -> Weight {
        let drawn = self.held.iter().filter_map(|ask| ask.weight);
        drawn.fold(Weight::default(), Weight::and)
    }

    fn add(&mut self, said: Vec<Value>, weight: Option<Weight>) {
        self.asked += 1;
        self.held.push_back(Ask {
            turn: self.asked,
            said,
            weight,
        });
    }

    pub fn ran(&mut self, turn: u64) {
        self.held.retain(|ask| ask.turn > turn);
    }

    pub fn send(&mut self) -> Value {
        self.sent = self.asked;
        let asks = self.held.iter().map(|ask| {
            let turn = std::iter::once(json!(ask.turn));
            turn.chain(ask.said.iter().cloned()).collect::<Value>()
        });
        asks.collect()
    }
}
