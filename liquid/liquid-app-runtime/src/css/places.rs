const EVERY: usize = 256;

pub struct Places<'s> {
    path: &'s str,
    source: &'s str,
    marks: Vec<(usize, usize, usize)>,
}

impl<'s> Places<'s> {
    pub fn new(path: &'s str, source: &'s str) -> Self {
        let (mut line, mut column) = (1, 1);
        let mut marks = vec![(0, line, column)];
        for (offset, letter) in source.char_indices() {
            if offset >= marks.len() * EVERY {
                marks.push((offset, line, column));
            }
            (line, column) = after((line, column), letter);
        }
        Self {
            path,
            source,
            marks,
        }
    }

    pub fn of(&self, offset: usize) -> String {
        let mark = self.marks.partition_point(|(at, ..)| *at <= offset);
        let (from, line, column) = self.marks[mark.saturating_sub(1)];
        let between = self.source.get(from..offset).unwrap_or_default();
        let (line, column) = between.chars().fold((line, column), after);
        format!("{}:{line}:{column}", self.path)
    }
}

fn after((line, column): (usize, usize), letter: char) -> (usize, usize) {
    match letter {
        '\n' => (line + 1, 1),
        _ => (line, column + 1),
    }
}
