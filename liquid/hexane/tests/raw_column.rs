#![allow(clippy::unwrap_used)]

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    fn values(&mut self) -> Vec<Vec<u8>> {
        let longest = [1, 12, 300, 1_500, 9_000][self.below(5)];
        let many = [1, 1, 3, 40][self.below(4)];
        let value = |_| {
            let bytes = 0..self.below(longest);
            bytes.map(|_| self.below(256) as u8).collect()
        };
        (0..many).map(value).collect()
    }
}

#[test]
fn it_reads_and_saves_like_the_published_column() {
    for seed in 1..=150 {
        let mut random = Random(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed));
        let mut lengths = Vec::new();
        let mut ours = hexane::RawColumn::new();
        let mut theirs = published::RawColumn::new();
        for _ in 0..60 {
            let from = random.below(lengths.len() + 1);
            let many = [0, 0, 1, 5, 200][random.below(5)];
            let to = (from + random.below(many + 1)).min(lengths.len());
            let values = match random.below(4) {
                0 => Vec::new(),
                _ => random.values(),
            };
            let index = lengths[..from].iter().sum();
            let del = lengths[from..to].iter().sum();
            ours.splice(index, del, &values);
            theirs.splice(index, del, &values);
            lengths.splice(from..to, values.iter().map(Vec::len));

            let saved = theirs.save();
            assert_eq!(ours.save(), saved, "seed {seed}");
            if random.below(12) == 0 {
                ours = hexane::RawColumn::load(&saved).unwrap();
                theirs = published::RawColumn::load(&saved).unwrap();
            }
            let (mut a, mut b) = (ours.iter(), theirs.iter());
            for length in &lengths {
                assert_eq!(a.take(*length), b.take(*length), "seed {seed}");
            }
            let start = random.below(lengths.len() + 1);
            let mut pos = lengths[..start].iter().sum();
            let (mut a, mut b) = (ours.iter_at(pos), theirs.iter_at(pos));
            for length in &lengths[start..] {
                if random.below(3) > 0 {
                    a.seek_to(pos);
                    b.seek_to(pos);
                    assert_eq!(a.take(*length), b.take(*length), "seed {seed}");
                    assert_eq!(a.pos(), b.pos(), "seed {seed}");
                }
                pos += length;
            }
        }
    }
}
