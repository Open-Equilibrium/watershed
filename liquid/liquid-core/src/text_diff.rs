use std::collections::HashMap;
use std::hash::Hash;

const CONTEXT: usize = 3;

const TABLE_CELLS: usize = 1 << 22;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Same,
    Remove,
    Add,
}

pub(crate) fn patch(old: &str, new: &str) -> String {
    let before: Vec<&str> = old.split_inclusive('\n').collect();
    let after: Vec<&str> = new.split_inclusive('\n').collect();
    hunks(&ops(&before, &after))
}

pub(crate) fn ops<T: Eq + Hash + Copy>(before: &[T], after: &[T]) -> Vec<(Op, T)> {
    let prefix = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut out: Vec<(Op, T)> = before[..prefix]
        .iter()
        .map(|line| (Op::Same, *line))
        .collect();
    out.extend(changed(
        &before[prefix..before.len() - suffix],
        &after[prefix..after.len() - suffix],
    ));
    out.extend(
        before[before.len() - suffix..]
            .iter()
            .map(|line| (Op::Same, *line)),
    );
    out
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
) -> Vec<(Op, T)> {
    let mut out = Vec::with_capacity(before.len() + after.len());
    let (mut old, mut new) = (0, 0);
    for &(left, right) in anchors {
        out.extend(ops(&before[old..left], &after[new..right]));
        out.push((Op::Same, before[left]));
        (old, new) = (left + 1, right + 1);
    }
    out.extend(ops(&before[old..], &after[new..]));
    out
}

fn changed<T: Eq + Hash + Copy>(before: &[T], after: &[T]) -> Vec<(Op, T)> {
    let (n, m) = (before.len(), after.len());
    if n.saturating_mul(m) > TABLE_CELLS {
        let anchors = [8, 3, 1].iter().map(|&size| anchors(before, after, size));
        if let Some(anchors) = anchors.into_iter().find(|anchors| !anchors.is_empty()) {
            return between(before, after, &anchors);
        }
        return before
            .iter()
            .map(|line| (Op::Remove, *line))
            .chain(after.iter().map(|line| (Op::Add, *line)))
            .collect();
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
    let mut out = Vec::with_capacity(n + m);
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
    out.extend(before[i..].iter().map(|line| (Op::Remove, *line)));
    out.extend(after[j..].iter().map(|line| (Op::Add, *line)));
    out
}

fn hunks(ops: &[(Op, &str)]) -> String {
    let mut old_at = Vec::with_capacity(ops.len());
    let mut new_at = Vec::with_capacity(ops.len());
    let (mut old, mut new) = (1usize, 1usize);
    for (op, _) in ops {
        old_at.push(old);
        new_at.push(new);
        if *op != Op::Add {
            old += 1;
        }
        if *op != Op::Remove {
            new += 1;
        }
    }
    let changed: Vec<usize> = (0..ops.len()).filter(|&at| ops[at].0 != Op::Same).collect();
    let mut out = String::new();
    let mut next = 0;
    while next < changed.len() {
        let first = changed[next];
        let mut last = first;
        next += 1;
        while next < changed.len() && changed[next] <= last + 2 * CONTEXT {
            last = changed[next];
            next += 1;
        }
        let start = first.saturating_sub(CONTEXT);
        let stop = (last + CONTEXT + 1).min(ops.len());
        let span = &ops[start..stop];
        let old_count = span.iter().filter(|(op, _)| *op != Op::Add).count();
        let new_count = span.iter().filter(|(op, _)| *op != Op::Remove).count();
        let old_start = if old_count == 0 {
            old_at[start] - 1
        } else {
            old_at[start]
        };
        let new_start = if new_count == 0 {
            new_at[start] - 1
        } else {
            new_at[start]
        };
        out.push_str(&format!(
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"
        ));
        for (op, line) in span {
            out.push(match op {
                Op::Same => ' ',
                Op::Remove => '-',
                Op::Add => '+',
            });
            match line.strip_suffix('\n') {
                Some(text) => out.push_str(&format!("{text}\n")),
                None => out.push_str(&format!("{line}\n\\ No newline at end of file\n")),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::patch;

    #[test]
    fn a_patch_is_a_minimal_unified_diff() {
        let long: String = (1..=2049).map(|n| format!("line {n}\n")).collect();
        let edited = long.replace("line 1000\n", "changed\n");
        for (before, after, expected) in [
            (
                long.as_str(),
                edited.as_str(),
                "@@ -997,7 +997,7 @@\n line 997\n line 998\n line 999\n-line 1000\n+changed\n line 1001\n line 1002\n line 1003\n",
            ),
            (long.as_str(), long.as_str(), ""),
            ("a\nb\n", "a\r\nb\n", "@@ -1,2 +1,2 @@\n-a\n+a\r\n b\n"),
            (
                "a\nb",
                "a\nb\n",
                "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n",
            ),
            ("", "x\n", "@@ -0,0 +1,1 @@\n+x\n"),
            ("x\n", "", "@@ -1,1 +0,0 @@\n-x\n"),
        ] {
            assert_eq!(patch(before, after), expected);
        }
    }
}
