use crate::{
    AppError, MAX_DRAW_PIXEL_BYTES, MAX_PENDING_DRAW_COMMANDS,
    canvas::Weight,
    error::{limit, run},
};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

struct Draw {
    canvas: i64,
    size: [u64; 2],
    commands: Vec<Value>,
    weight: Weight,
}

#[derive(Default)]
pub struct Draws {
    held: VecDeque<Draw>,
    open: HashMap<i64, u64>,
    weight: Weight,
    gone: u64,
    sent: u64,
}

impl Draws {
    pub fn push(&mut self, said: &mut [Value], weight: Weight) -> Result<(), AppError> {
        let [canvas, _, width, height, commands] = said else {
            return Err(run("a <canvas> frame is not readable"));
        };
        let whole = canvas.as_i64().zip(width.as_u64().zip(height.as_u64()));
        let Some((canvas, (width, height))) = whole else {
            return Err(run("a <canvas> has a width and a height in whole pixels"));
        };
        let commands = commands.as_array_mut().map(std::mem::take);
        let mut next = Draw {
            canvas,
            size: [width, height],
            commands: commands.unwrap_or_default(),
            weight,
        };
        let before = self.open.get(&canvas).filter(|_| !weight.reads);
        let before = before.map(|turn| (turn - self.gone - 1) as usize);
        let replaced = before
            .map(|at| &self.held[at])
            .filter(|before| before.size != next.size)
            .map_or(Weight::default(), |before| before.weight);
        while self.weight.less(replaced).and(weight).heavy() {
            if self.gone >= self.sent {
                return Err(limit(format!(
                    "the App draws more than {MAX_PENDING_DRAW_COMMANDS} commands or {MAX_DRAW_PIXEL_BYTES} packed bytes on its <canvas> elements at once; draw less, or draw them one after the other with requestAnimationFrame"
                )));
            }
            self.leave();
        }
        self.weight = self.weight.less(replaced).and(weight);
        if weight.reads {
            self.open.clear();
        }
        let before = self
            .open
            .get(&canvas)
            .map(|turn| (turn - self.gone - 1) as usize);
        match before.map(|at| &mut self.held[at]) {
            Some(before) if before.size == next.size => {
                before.commands.append(&mut next.commands);
                before.weight = before.weight.and(weight);
            }
            Some(before) => *before = next,
            None => {
                self.held.push_back(next);
                self.open.insert(canvas, self.gone + self.held.len() as u64);
            }
        }
        Ok(())
    }

    fn leave(&mut self) {
        if let Some(draw) = self.held.pop_front() {
            self.weight = self.weight.less(draw.weight);
            self.gone += 1;
        }
    }

    pub fn drew(&mut self, turn: u64) {
        while self.gone < turn.min(self.sent) {
            self.leave();
        }
    }

    pub fn send(&mut self) -> Value {
        self.sent = self.gone + self.held.len() as u64;
        self.open.clear();
        let draws = self.held.iter().zip(self.gone + 1..).map(|(draw, turn)| {
            let [width, height] = draw.size;
            json!([turn, draw.canvas, width, height, draw.commands])
        });
        draws.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Draws;
    use crate::{MAX_PENDING_DRAW_COMMANDS, canvas::Weight};
    use serde_json::{Value, json};

    fn draw(draws: &mut Draws, canvas: i64, commands: usize, reads: bool) -> bool {
        let mut said = [
            json!(canvas),
            json!("draw"),
            json!(4),
            json!(4),
            json!([canvas]),
        ];
        let weight = Weight {
            commands,
            bytes: 0,
            reads,
        };
        draws.push(&mut said, weight).is_ok()
    }

    fn turns(sent: &Value) -> Vec<u64> {
        let sent = sent.as_array().expect("draws").iter();
        sent.map(|draw| draw[0].as_u64().expect("a turn")).collect()
    }

    #[test]
    fn a_refused_drawing_is_not_kept_and_what_was_sent_makes_room() {
        let mut draws = Draws::default();
        let half = MAX_PENDING_DRAW_COMMANDS / 2;
        assert!(draw(&mut draws, 1, half, true));
        assert!(draw(&mut draws, 1, half, true));
        for _ in 0..3 {
            assert!(!draw(&mut draws, 1, half, true));
            assert!(!draw(&mut draws, 1, half, false));
        }
        assert_eq!(turns(&draws.send()), [1, 2]);
        assert!(draw(&mut draws, 1, half, true));
        assert_eq!(turns(&draws.send()), [2, 3]);
        draws.drew(2);
        assert_eq!(turns(&draws.send()), [3]);
        draws.drew(99);
        assert!(turns(&draws.send()).is_empty());
        assert!(draw(&mut draws, 1, half * 2, false));
        assert_eq!(turns(&draws.send()), [4]);
    }

    #[test]
    fn a_drawing_joins_the_one_before_it_unless_another_canvas_took_that() {
        let mut draws = Draws::default();
        for (canvas, reads) in [
            (1, false),
            (2, false),
            (1, false),
            (2, true),
            (1, false),
            (2, false),
        ] {
            assert!(draw(&mut draws, canvas, 1, reads));
        }
        let sent = draws.send();
        let said: Vec<&Value> = (0..4).map(|at| &sent[at][4]).collect();
        assert_eq!(json!(said), json!([[1, 1], [2], [2, 2], [1]]));
        assert_eq!(turns(&sent), [1, 2, 3, 4]);
    }
}
