const CONTEXT: usize = 3;

const TABLE_CELLS: usize = 1 << 22;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Remove,
    Add,
}

pub(crate) fn patch(old: &str, new: &str) -> String {
    let before: Vec<&str> = old.split_inclusive('\n').collect();
    let after: Vec<&str> = new.split_inclusive('\n').collect();
    hunks(&ops(&before, &after))
}

fn ops<'a>(before: &[&'a str], after: &[&'a str]) -> Vec<(Op, &'a str)> {
    let prefix = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut out: Vec<(Op, &str)> = before[..prefix]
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

fn changed<'a>(before: &[&'a str], after: &[&'a str]) -> Vec<(Op, &'a str)> {
    let (n, m) = (before.len(), after.len());
    if n.saturating_mul(m) > TABLE_CELLS {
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

    fn numbered(count: usize) -> String {
        (1..=count).map(|n| format!("line {n}\n")).collect()
    }

    #[test]
    fn a_one_line_edit_in_a_long_document_is_one_small_hunk() {
        let before = numbered(2049);
        let after = before.replace("line 1000\n", "changed\n");
        assert_eq!(
            patch(&before, &after),
            "@@ -997,7 +997,7 @@\n line 997\n line 998\n line 999\n-line 1000\n+changed\n line 1001\n line 1002\n line 1003\n"
        );
    }

    #[test]
    fn identical_long_documents_have_no_diff() {
        let text = numbered(2049);
        assert_eq!(patch(&text, &text), "");
    }

    #[test]
    fn a_line_ending_change_is_a_change() {
        assert_eq!(
            patch("a\nb\n", "a\r\nb\n"),
            "@@ -1,2 +1,2 @@\n-a\n+a\r\n b\n"
        );
    }

    #[test]
    fn a_missing_final_newline_is_marked_on_the_side_that_lacks_it() {
        assert_eq!(
            patch("a\nb", "a\nb\n"),
            "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n"
        );
    }

    #[test]
    fn an_empty_side_names_the_line_before_its_range() {
        assert_eq!(patch("", "x\n"), "@@ -0,0 +1,1 @@\n+x\n");
        assert_eq!(patch("x\n", ""), "@@ -1,1 +0,0 @@\n-x\n");
    }
}
