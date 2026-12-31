use std::collections::HashMap;
use std::hash::Hash;

const TABLE_CELLS: usize = 1 << 22;

const SPLITS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Same,
    Remove,
    Add,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub before: Option<u32>,
    pub after: Option<u32>,
    pub text: String,
}

impl DiffLine {
    fn heading(text: &str) -> Self {
        Self::at(None, None, text)
    }

    fn at(before: Option<u32>, after: Option<u32>, text: &str) -> Self {
        Self {
            before,
            after,
            text: text.to_owned(),
        }
    }

    pub fn is_added(&self) -> bool {
        self.before.is_none() && self.after.is_some()
    }

    pub fn is_removed(&self) -> bool {
        self.before.is_some() && self.after.is_none()
    }
}

pub fn differing_lines(before: &str, after: &str) -> Vec<DiffLine> {
    let ended = |text: &str| match text {
        "" => String::new(),
        text => format!("{}\n", text.strip_suffix('\n').unwrap_or(text)),
    };
    changed_lines(&ended(before), &ended(after), 1)
}

pub(crate) fn changed_lines(before: &str, after: &str, context: usize) -> Vec<DiffLine> {
    let before: Vec<&str> = before.split_inclusive('\n').collect();
    let after: Vec<&str> = after.split_inclusive('\n').collect();
    hunks(&ops(&before, &after), context)
}

pub fn patch_lines(patch: &str) -> Vec<DiffLine> {
    let mut lines = Vec::new();
    let mut at = None;
    for line in patch.split('\n') {
        if line.starts_with("diff --git ") {
            at = None;
        } else if let Some(start) = hunk_start(line) {
            at = Some(start);
            lines.push(DiffLine::heading(line));
        } else if let (Some((before, after)), Some(sign)) = (&mut at, line.chars().next()) {
            let next = |number: &mut u32| {
                *number = number.saturating_add(1);
                Some(*number - 1)
            };
            let (before, after) = match sign {
                '\\' => continue,
                '+' => (None, next(after)),
                '-' => (next(before), None),
                _ => (next(before), next(after)),
            };
            lines.push(DiffLine::at(before, after, &line[sign.len_utf8()..]));
        }
    }
    lines
}

fn hunk_start(line: &str) -> Option<(u32, u32)> {
    let (before, after) = line
        .strip_prefix("@@ -")?
        .split_once(" @@")?
        .0
        .split_once(" +")?;
    let start = |range: &str| {
        let (start, count) = range.split_once(',').unwrap_or((range, "1"));
        count.parse::<u32>().ok()?;
        start.parse().ok()
    };
    Some((start(before)?, start(after)?))
}

pub fn ignoring_spaces(lines: &[DiffLine]) -> Vec<DiffLine> {
    let mut shown = Vec::with_capacity(lines.len());
    let changes = |line: &DiffLine| line.is_added() || line.is_removed();
    for run in lines.chunk_by(|line, next| changes(line) && changes(next)) {
        if !changes(&run[0]) {
            shown.extend_from_slice(run);
            continue;
        }
        let (removed, added): (Vec<_>, Vec<_>) = run.iter().partition(|line| line.is_removed());
        let bare = |lines: &[&DiffLine]| -> Vec<String> {
            let bare = |line: &&DiffLine| line.text.split_whitespace().collect();
            lines.iter().map(bare).collect()
        };
        let (before, after) = (bare(&removed), bare(&added));
        let (before, after): (Vec<_>, Vec<_>) = (
            before.iter().map(String::as_str).collect(),
            after.iter().map(String::as_str).collect(),
        );
        let (mut removed, mut added) = (removed.into_iter(), added.into_iter());
        shown.extend(ops(&before, &after).into_iter().filter_map(|(op, _)| {
            let before = (op != Op::Add).then(|| removed.next()).flatten();
            let after = (op != Op::Remove).then(|| added.next()).flatten();
            let text = &after.or(before)?.text;
            Some(DiffLine::at(
                before.and_then(|line| line.before),
                after.and_then(|line| line.after),
                text,
            ))
        }));
    }
    shown
}

pub(crate) fn ops<T: Eq + Hash + Copy>(before: &[T], after: &[T]) -> Vec<(Op, T)> {
    let mut out = Vec::with_capacity(before.len().max(after.len()));
    compare(before, after, SPLITS, &mut out);
    out
}

pub(crate) fn paired<T, K: Eq + Hash>(
    before: Vec<T>,
    after: Vec<T>,
    key: impl Fn(&T) -> K,
) -> Vec<(Op, Option<T>, Option<T>)> {
    let (was, now): (Vec<K>, Vec<K>) = (
        before.iter().map(&key).collect(),
        after.iter().map(&key).collect(),
    );
    let (was, now): (Vec<_>, Vec<_>) = (was.iter().collect(), now.iter().collect());
    let (mut before, mut after) = (before.into_iter(), after.into_iter());
    let mut pair = |op| {
        let was = (op != Op::Add).then(|| before.next()).flatten();
        let now = (op != Op::Remove).then(|| after.next()).flatten();
        (op, was, now)
    };
    ops(&was, &now)
        .into_iter()
        .map(|(op, _)| pair(op))
        .collect()
}

fn compare<T: Eq + Hash + Copy>(before: &[T], after: &[T], splits: usize, out: &mut Vec<(Op, T)>) {
    let prefix = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let same = |line: &T| (Op::Same, *line);
    out.extend(before[..prefix].iter().map(same));
    changed(
        &before[prefix..before.len() - suffix],
        &after[prefix..after.len() - suffix],
        splits,
        out,
    );
    out.extend(before[before.len() - suffix..].iter().map(same));
}

fn once<T: Eq + Hash>(list: &[T], size: usize) -> HashMap<&[T], usize> {
    let mut found: HashMap<&[T], Option<usize>> = HashMap::new();
    for (at, window) in list.windows(size).enumerate() {
        let known = found.entry(window);
        known.and_modify(|at| *at = None).or_insert(Some(at));
    }
    let found = found.into_iter();
    found
        .filter_map(|(window, at)| Some((window, at?)))
        .collect()
}

fn anchors<T: Eq + Hash>(before: &[T], after: &[T], size: usize) -> Vec<(usize, usize)> {
    let (old, new) = (once(before, size), once(after, size));
    let mut both: Vec<(usize, usize)> = old
        .into_iter()
        .filter_map(|(window, at)| Some((at, *new.get(window)?)))
        .collect();
    both.sort_unstable();
    let mut ends: Vec<usize> = Vec::new();
    let mut above: Vec<Option<usize>> = Vec::with_capacity(both.len());
    for (index, (_, place)) in both.iter().enumerate() {
        let length = ends.partition_point(|&end| both[end].1 < *place);
        above.push(length.checked_sub(1).map(|last| ends[last]));
        match ends.get_mut(length) {
            Some(end) => *end = index,
            None => ends.push(index),
        }
    }
    let mut found = Vec::with_capacity(ends.len());
    let mut next = ends.last().copied();
    while let Some(at) = next {
        found.push(both[at]);
        next = above[at];
    }
    found.reverse();
    found
}

fn between<T: Eq + Hash + Copy>(
    before: &[T],
    after: &[T],
    anchors: &[(usize, usize)],
    splits: usize,
    out: &mut Vec<(Op, T)>,
) {
    let (mut old, mut new) = (0, 0);
    for &(left, right) in anchors {
        compare(&before[old..left], &after[new..right], splits, out);
        out.push((Op::Same, before[left]));
        (old, new) = (left + 1, right + 1);
    }
    compare(&before[old..], &after[new..], splits, out);
}

fn changed<T: Eq + Hash + Copy>(before: &[T], after: &[T], splits: usize, out: &mut Vec<(Op, T)>) {
    let removed = |line: &T| (Op::Remove, *line);
    let added = |line: &T| (Op::Add, *line);
    let (n, m) = (before.len(), after.len());
    if n.saturating_mul(m) > TABLE_CELLS {
        let sizes = [8, 3, 1].iter().filter(|_| splits > 0);
        let mut anchors = sizes.map(|&size| anchors(before, after, size));
        if let Some(anchors) = anchors.find(|anchors| !anchors.is_empty()) {
            return between(before, after, &anchors, splits - 1, out);
        }
        out.extend(before.iter().map(removed));
        out.extend(after.iter().map(added));
        return;
    }
    let mut table = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if before[i] == after[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if before[i] == after[j] {
            out.push((Op::Same, before[i]));
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            out.push((Op::Remove, before[i]));
            i += 1;
        } else {
            out.push((Op::Add, after[j]));
            j += 1;
        }
    }
    out.extend(before[i..].iter().map(removed));
    out.extend(after[j..].iter().map(added));
}

fn hunks(ops: &[(Op, &str)], context: usize) -> Vec<DiffLine> {
    let (mut before, mut after) = (0, 0);
    let numbered: Vec<DiffLine> = ops
        .iter()
        .map(|(op, line)| {
            before += u32::from(*op != Op::Add);
            after += u32::from(*op != Op::Remove);
            DiffLine::at(
                (*op != Op::Add).then_some(before),
                (*op != Op::Remove).then_some(after),
                line.strip_suffix('\n').unwrap_or(line),
            )
        })
        .collect();
    let changed: Vec<usize> = (0..ops.len()).filter(|&at| ops[at].0 != Op::Same).collect();
    let mut shown = Vec::new();
    for near in changed.chunk_by(|at, next| next - at <= 2 * context + 1) {
        let start = near[0].saturating_sub(context);
        let stop = (near[near.len() - 1] + context + 1).min(ops.len());
        let span = &numbered[start..stop];
        let range = |number: fn(&DiffLine) -> Option<u32>| {
            let earlier = || numbered[..start].iter().rev().find_map(number);
            let first = span.iter().find_map(number);
            let first = first.or_else(earlier).unwrap_or(0);
            format!("{first},{}", span.iter().filter_map(number).count())
        };
        let (before, after) = (range(|line| line.before), range(|line| line.after));
        shown.push(DiffLine::heading(&format!("@@ -{before} +{after} @@")));
        shown.extend_from_slice(span);
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_with_ever_new_places_to_split_is_compared_in_bounded_depth() {
        let text = |sign: usize| -> Vec<usize> {
            let pairs = (1..12_000).flat_map(|at| [at + 1, sign, at, sign]);
            pairs.collect()
        };
        let (before, after) = (text(0), text(usize::MAX));
        let compared = std::thread::Builder::new().stack_size(1 << 18);
        let compared = compared.spawn({
            let (before, after) = (before.clone(), after.clone());
            move || ops(&before, &after)
        });
        let compared = compared.unwrap().join().unwrap();
        let side = |other: Op| -> Vec<usize> {
            let kept = compared.iter().filter(|(op, _)| *op != other);
            kept.map(|(_, word)| *word).collect()
        };
        assert!(side(Op::Add) == before && side(Op::Remove) == after);
    }

    #[test]
    fn differing_lines_keep_one_line_around_them_and_overlook_the_last_line_end() {
        assert_eq!(
            written(&differing_lines("1\n2\n3\n4\n5", "1\n2\n3!\n4\n5\n")),
            "@@ -2,3 +2,3 @@\n2:2 2\n-3 3\n+3 3!\n4:4 4"
        );
        assert!(differing_lines("a\nb", "a\nb\n").is_empty());
    }

    fn written(lines: &[DiffLine]) -> String {
        let sign = |line: &DiffLine| match (line.before, line.after) {
            (None, None) => String::new(),
            (None, Some(after)) => format!("+{after} "),
            (Some(before), None) => format!("-{before} "),
            (Some(before), Some(after)) => format!("{before}:{after} "),
        };
        let line = |line: &DiffLine| sign(line) + &line.text;
        lines.iter().map(line).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn changed_lines_are_minimal_and_numbered_with_three_lines_around_them() {
        let long: String = (1..=2049).map(|n| format!("line {n}\n")).collect();
        let edited = long.replace("line 1000\n", "changed\n");
        for (before, after, expected) in [
            (
                long.as_str(),
                edited.as_str(),
                "@@ -997,7 +997,7 @@\n997:997 line 997\n998:998 line 998\n999:999 line 999\n-1000 line 1000\n+1000 changed\n1001:1001 line 1001\n1002:1002 line 1002\n1003:1003 line 1003",
            ),
            (long.as_str(), long.as_str(), ""),
            ("a\nb\n", "a\r\nb\n", "@@ -1,2 +1,2 @@\n-1 a\n+1 a\r\n2:2 b"),
            ("a\nb", "a\nb\n", "@@ -1,2 +1,2 @@\n1:1 a\n-2 b\n+2 b"),
            ("", "x\n", "@@ -0,0 +1,1 @@\n+1 x"),
            ("x\n", "", "@@ -1,1 +0,0 @@\n-1 x"),
        ] {
            assert_eq!(written(&changed_lines(before, after, 3)), expected);
        }
    }

    #[test]
    fn a_patch_of_git_is_read_with_its_line_numbers() {
        let patch = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@ fn a\n-old\n\\ No newline at end of file\n+--- new\n  kept\n@@ -9 +9,0 @@\n-gone\ndiff --git a/b b/b\nindex 1..2\n@@ -0,0 +4 @@\n+é\n";
        assert_eq!(
            written(&patch_lines(patch)),
            "@@ -1,2 +1,2 @@ fn a\n-1 old\n+1 --- new\n2:2  kept\n@@ -9 +9,0 @@\n-9 gone\n@@ -0,0 +4 @@\n+4 é"
        );
        let spaced = patch_lines("@@ -1,3 +1,3 @@\n-  a\n-b\n+\ta \n+c\n end\n");
        assert_eq!(
            written(&ignoring_spaces(&spaced)),
            "@@ -1,3 +1,3 @@\n1:1 \ta \n-2 b\n+2 c\n3:3 end"
        );
    }
}
