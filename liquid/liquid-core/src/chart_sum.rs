use crate::chart::ChartValue;

const LARGE: f64 = 1e270;

const REDUCED: f64 = 1.0 / (1_u128 << 64) as f64;

#[derive(Clone, Copy, Default)]
struct Sum {
    sum: f64,
    rest: f64,
}

impl Sum {
    fn add(&mut self, number: f64) {
        let sum = self.sum + number;
        self.rest += if self.sum.abs() >= number.abs() {
            (self.sum - sum) + number
        } else {
            (number - sum) + self.sum
        };
        self.sum = sum;
    }

    fn take(&mut self, other: &Self) {
        self.add(other.sum);
        self.rest += other.rest;
    }

    fn total(&self) -> f64 {
        self.sum + self.rest
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Found {
    plain: Sum,
    large: Sum,
    pub(crate) count: usize,
}

impl Found {
    pub(crate) fn add(&mut self, number: f64) {
        if number.abs() < LARGE {
            self.plain.add(number);
        } else {
            self.large.add(number * REDUCED);
        }
        self.count += 1;
    }

    pub(crate) fn take(&mut self, other: &Self) {
        self.plain.take(&other.plain);
        self.large.take(&other.large);
        self.count += other.count;
    }

    pub(crate) fn value(&self, of: &ChartValue) -> Option<f64> {
        let share = match of {
            ChartValue::Average(_) => self.count as f64,
            ChartValue::Count | ChartValue::Sum(_) => 1.0,
        };
        let joined = |share: f64| {
            let mut all = Sum {
                sum: self.plain.sum / share,
                rest: self.plain.rest / share,
            };
            for part in [self.large.sum, self.large.rest] {
                all.add(part / share / REDUCED);
            }
            all.total()
        };
        let whole = joined(1.0) / share;
        let value = Some(whole).filter(|value| value.is_finite());
        value.or_else(|| Some(joined(share)).filter(|value| value.is_finite()))
    }
}
