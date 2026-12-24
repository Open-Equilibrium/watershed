use crate::parts;
use crate::units::cut;

pub const WIDEST: f32 = 1_000_000.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Column {
    pub least: f32,
    pub most: f32,
    pub fixed: bool,
    pub share: Option<f32>,
}

impl Column {
    fn shared(&self, room: f32) -> Option<f32> {
        self.share.map(|share| cut(share * room).max(self.least))
    }

    fn guesses(&self, room: f32) -> [f32; 4] {
        match self.shared(room) {
            Some(shared) => [self.least, shared, shared, shared],
            None if self.fixed => [self.least, self.least, self.most, self.most],
            None => [self.least, self.least, self.least, self.most],
        }
    }

    pub fn needs(&mut self, least: f32, most: f32) {
        self.least = self.least.max(least);
        self.most = self.most.max(most).max(self.least);
    }
}

pub fn capped(columns: &mut [Column]) {
    let mut left = 1.0_f32;
    for column in columns {
        if let Some(share) = &mut column.share {
            *share = share.min(left);
            left -= *share;
        }
    }
}

pub fn widest(columns: &[Column]) -> f32 {
    let most: f32 = columns.iter().map(|column| column.most).sum();
    let share: f32 = columns.iter().filter_map(|column| column.share).sum();
    let others = columns.iter().filter(|column| column.share.is_none());
    let others: f32 = others.map(|column| column.most).sum();
    let mut wide = most;
    for column in columns {
        if let Some(share) = column.share.filter(|share| *share > 0.0) {
            wide = wide.max(column.most / share);
        }
    }
    if share > 0.0 && share < 1.0 {
        wide = wide.max(others / (1.0 - share));
    }
    wide.min(most.max(WIDEST))
}

fn spread(widths: &mut [f32], extra: f32, weights: &[f32]) -> bool {
    let some = weights.iter().sum::<f32>() > 0.0;
    if some {
        parts::columns(widths, weights, extra);
    }
    some
}

pub fn shared(columns: &[Column], room: f32) -> Vec<f32> {
    let guesses: Vec<[f32; 4]> = columns.iter().map(|column| column.guesses(room)).collect();
    let sums = [0, 1, 2, 3].map(|at| guesses.iter().map(|guess| guess[at]).sum::<f32>());
    let pick = |at: usize| guesses.iter().map(|guess| guess[at]).collect::<Vec<_>>();
    if room <= sums[0] {
        return pick(0);
    }
    for at in 1..4 {
        if room < sums[at] {
            let mut widths = pick(at - 1);
            let wants: Vec<f32> = guesses
                .iter()
                .map(|guess| guess[at] - guess[at - 1])
                .collect();
            let _ = spread(&mut widths, room - sums[at - 1], &wants);
            return widths;
        }
    }
    let mut widths = pick(3);
    let extra = room - sums[3];
    let weigh = |wanted: &dyn Fn(&Column) -> f32| columns.iter().map(wanted).collect::<Vec<_>>();
    let auto = |column: &Column| column.share.is_none() && !column.fixed;
    let groups = [
        weigh(&|column| if auto(column) { column.most } else { 0.0 }),
        weigh(&|column| if auto(column) { 1.0 } else { 0.0 }),
        weigh(&|column| match column.share {
            None => column.most,
            Some(_) => 0.0,
        }),
        weigh(&|column| column.share.unwrap_or(0.0)),
        vec![1.0; columns.len()],
    ];
    let _ = groups
        .iter()
        .any(|weights| spread(&mut widths, extra, weights));
    widths
}

pub fn spanned(columns: &mut [Column], least: f32, most: f32, share: Option<f32>) {
    let held: f32 = columns.iter().filter_map(|column| column.share).sum();
    if let Some(rest) = share.map(|share| share - held).filter(|rest| *rest > 0.0) {
        let open: Vec<usize> = (0..columns.len())
            .filter(|at| columns[*at].share.is_none())
            .collect();
        let whole: f32 = open.iter().map(|at| columns[*at].most).sum();
        for at in &open {
            let part = match whole > 0.0 {
                true => columns[*at].most / whole,
                false => 1.0 / open.len() as f32,
            };
            columns[*at].share = Some(rest * part);
        }
    }
    let (narrow, wide) = (shared(columns, least), shared(columns, most));
    for (column, (least, most)) in columns.iter_mut().zip(narrow.into_iter().zip(wide)) {
        column.needs(least, most);
    }
}

pub fn even(columns: &[Column], room: f32) -> Vec<f32> {
    let wide = |column: &Column| match column.share {
        Some(share) => Some(cut(share * room)),
        None => column.fixed.then_some(column.most),
    };
    let mut widths: Vec<f32> = columns
        .iter()
        .map(|column| wide(column).unwrap_or(0.0))
        .collect();
    let extra = (room - widths.iter().sum::<f32>()).max(0.0);
    let open = |column: &Column| if wide(column).is_none() { 1.0 } else { 0.0 };
    let open: Vec<f32> = columns.iter().map(open).collect();
    if !spread(&mut widths, extra, &open) {
        let held = widths.clone();
        let equal = vec![1.0; columns.len()];
        let _ = spread(&mut widths, extra, &held) || spread(&mut widths, extra, &equal);
    }
    widths
}
