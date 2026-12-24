const DAY: i64 = 86_400;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Zone(Vec<(i64, i64)>);

impl Zone {
    pub fn new(mut offsets: Vec<(i64, i64)>) -> Self {
        offsets.retain(|(_, offset)| offset.unsigned_abs() < DAY as u64);
        offsets.sort_unstable();
        Self(offsets)
    }

    fn offset(&self, at: i64) -> i64 {
        let next = self.0.partition_point(|(from, _)| *from <= at);
        let known = self.0.get(next.saturating_sub(1));
        known.map_or(0, |(_, offset)| *offset)
    }

    pub(crate) fn day(&self, at: i64) -> i64 {
        let here = i128::from(at) + i128::from(self.offset(at));
        here.div_euclid(DAY.into()) as i64
    }

    pub(crate) fn midnight(&self, day: i64) -> i64 {
        let start = i128::from(day) * i128::from(DAY);
        let zones = self.0.iter().enumerate();
        let mut begins = zones.map(|(at, (from, offset))| {
            let from = if at == 0 { i64::MIN } else { *from };
            let next = self
                .0
                .get(at + 1)
                .map_or(i128::MAX, |(next, _)| (*next).into());
            ((start - i128::from(*offset)).max(from.into()), next)
        });
        let first = begins.find(|(begins, next)| begins < next);
        let first = first.map_or(start, |(begins, _)| begins);
        first.clamp(i64::MIN.into(), i64::MAX.into()) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_begins_at_its_first_moment_whatever_the_clocks_do() {
        let hour = 3_600;
        let begins = |zone: &[(i64, i64)]| Zone::new(zone.to_vec()).midnight(1);
        assert_eq!(begins(&[]), DAY);
        assert_eq!(begins(&[(0, -5 * hour)]), DAY + 5 * hour);
        assert_eq!(begins(&[(0, 2 * hour), (23 * hour, hour)]), 22 * hour);
        assert_eq!(begins(&[(0, hour), (23 * hour, 2 * hour)]), 23 * hour);
        assert_eq!(
            begins(&[(0, hour), (22 * hour + 1_800, 2 * hour)]),
            22 * hour + 1_800
        );
        assert_eq!(begins(&[(0, i64::MIN), (0, i64::MAX), (0, DAY)]), DAY);
        let last = Zone::new(vec![(0, -5 * hour), (hour, 5 * hour)]);
        let days = i64::MAX / DAY;
        assert_eq!(last.midnight(days), days * DAY - 5 * hour);
        assert_eq!(last.midnight(i64::MAX / DAY + 1), i64::MAX);
        assert_eq!(last.day(i64::MAX), i64::MAX / DAY);
        assert_eq!(last.day(i64::MIN), i64::MIN.div_euclid(DAY));
    }
}
