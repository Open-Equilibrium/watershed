use std::ops::Range;

use crate::Passage;
use crate::revision_changes::{CONTEXT, LIMIT, ObjectChange};
use crate::value_link::as_shown;

type Told = Vec<(char, bool)>;

fn seen(ch: char) -> String {
    match ch {
        '\n' => "↵".into(),
        ' ' => "␣".into(),
        '\t' => "⇥".into(),
        '\u{a0}' => "⍽".into(),
        ch if ch.is_whitespace() => ch.escape_unicode().to_string(),
        ch => ch.into(),
    }
}

fn words(text: &Told) -> impl Iterator<Item = &[(char, bool)]> {
    let words = text.split(|(ch, _)| ch.is_whitespace());
    words.filter(|word| !word.is_empty())
}

fn trimmed(text: &[(char, bool)]) -> &[(char, bool)] {
    let filled = |(ch, _): &(char, bool)| !ch.is_whitespace();
    let start = text.iter().position(filled).unwrap_or(text.len());
    let end = text.iter().rposition(filled).map_or(start, |last| last + 1);
    &text[start..end]
}

fn part(text: &Told, skipped: usize, spaces: bool) -> Option<Told> {
    if text.is_empty() || !spaces && trimmed(text).is_empty() {
        return None;
    }
    let rest = &text[skipped.min(text.len())..];
    let mut start = rest.iter().take(CONTEXT);
    let shown: Told = match spaces || start.all(|(ch, _)| ch.is_whitespace()) {
        true => rest
            .iter()
            .flat_map(|(ch, value)| seen(*ch).chars().map(|ch| (ch, *value)).collect::<Told>())
            .collect(),
        false => rest.to_vec(),
    };
    let shown = trimmed(&shown);
    let mut told: Told = Vec::new();
    told.extend((skipped > 0).then_some(('…', false)));
    told.extend(shown.iter().take(LIMIT));
    told.extend((shown.len() > LIMIT).then_some(('…', false)));
    Some(told)
}

fn values_in(text: &Told) -> Vec<Range<usize>> {
    let mut end = 0;
    let runs = text.chunk_by(|a, b| a.1 == b.1).map(|run| {
        let start = end;
        end += run.iter().map(|(ch, _)| ch.len_utf16()).sum::<usize>();
        (run[0].1, start..end)
    });
    runs.filter(|(value, _)| *value).map(|(_, at)| at).collect()
}

pub(crate) fn replaced(passage: &Passage) -> ObjectChange {
    let (old, new) = (as_shown(&passage.old), as_shown(&passage.new));
    let spaces = words(&old).eq(words(&new));
    let same = old
        .iter()
        .zip(&new)
        .take_while(|(old, new)| old == new)
        .count();
    let skipped = if same < LIMIT / 2 { 0 } else { same - CONTEXT };
    let both = |skipped, spaces| (part(&old, skipped, spaces), part(&new, skipped, spaces));
    let (mut before, mut after) = both(skipped, spaces);
    if before == after {
        (before, after) = both(same.saturating_sub(CONTEXT), true);
    }
    let text = |told: &Told| -> String { told.iter().map(|(ch, _)| ch).collect() };
    let values = |told: &Option<Told>| told.as_ref().map(values_in).unwrap_or_default();
    let name = after.as_ref().or(before.as_ref()).map(text);
    ObjectChange {
        kind: "Text".into(),
        name: name.unwrap_or_default().chars().take(60).collect(),
        values_before: values(&before),
        values_after: values(&after),
        before: before.as_ref().map(text),
        after: after.as_ref().map(text),
    }
}
