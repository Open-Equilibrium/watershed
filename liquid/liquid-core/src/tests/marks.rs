use std::collections::BTreeSet;

use automerge::marks::{ExpandMark, Mark};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, ChangeHash, LoadOptions, ObjId, ObjType, ROOT, ReadDoc, TextEncoding};

use super::wander::Dice;

const NAMES: [&str; 3] = ["bold", "italic", "link"];

fn change(doc: &mut AutoCommit, text: &ObjId, dice: &mut Dice) {
    let length = doc.length(text);
    let at = dice.below(length + 1);
    let end = (at + 1 + dice.below(6)).min(length);
    let expand = [ExpandMark::Both, ExpandMark::After, ExpandMark::None][dice.below(3)];
    let name = NAMES[dice.below(3)];
    match dice.below(8) {
        0 | 1 => doc
            .splice_text(text, at, 0, ["a", "ö😀", "words "][dice.below(3)])
            .unwrap(),
        2 if at < end => doc.splice_text(text, at, (end - at) as isize, "").unwrap(),
        3 => {
            doc.split_block(text, at).unwrap();
        }
        4..=6 if at < end => {
            let value = ["one", "two"][dice.below(2)];
            doc.mark(text, Mark::new(name.into(), value, at, end), expand)
                .unwrap();
        }
        7 if at < end => doc.unmark(text, name, at, end, expand).unwrap(),
        _ => {}
    }
    doc.commit();
}

#[expect(
    clippy::disallowed_methods,
    reason = "The slower way says what is right"
)]
fn agrees(doc: &AutoCommit, text: &ObjId, heads: Option<&[ChangeHash]>) {
    let sorted = |marks: Vec<Mark>| {
        let mut marks: Vec<_> = marks
            .into_iter()
            .map(|mark| {
                let value = mark.value().to_string();
                (mark.start, mark.end, mark.name().to_owned(), value)
            })
            .collect();
        marks.sort_unstable();
        marks
    };
    let right = match heads {
        Some(heads) => doc.marks_at(text, heads).unwrap(),
        None => doc.marks(text).unwrap(),
    };
    let read = crate::marks::of(doc, text, heads).unwrap();
    assert!(read.is_sorted_by_key(|mark| mark.start));
    if heads.is_none() {
        let whole: Vec<u16> = doc.text(text).unwrap().encode_utf16().collect();
        let on_text = |marks: &[Mark]| {
            let units = marks.iter().flat_map(|mark| {
                let value = mark.value().to_string();
                let units = (mark.start..mark.end).filter(|at| whole[*at] != 0xfffc);
                units.map(move |at| (at, mark.name().to_owned(), value.clone()))
            });
            units.collect::<BTreeSet<_>>()
        };
        let laid = crate::marks::of_text(doc, text).unwrap();
        assert_eq!(on_text(&laid), on_text(&right));
    }
    assert_eq!(sorted(read), sorted(right));
}

#[test]
fn marks_are_read_as_the_document_holds_them_now_and_before() {
    for seed in 0..60 {
        let mut dice = Dice(seed);
        let mut doc = AutoCommit::new_with_encoding(TextEncoding::Utf16CodeUnit);
        let text = doc.put_object(ROOT, "text", ObjType::Text).unwrap();
        let mut past: Vec<Vec<ChangeHash>> = Vec::new();
        for _ in 0..40 {
            let mut other = doc.fork();
            change(&mut doc, &text, &mut dice);
            if dice.below(4) == 0 {
                change(&mut other, &text, &mut dice);
                doc.merge(&mut other).unwrap();
            }
            past.push(doc.get_heads());
            agrees(&doc, &text, None);
        }
        for heads in &past {
            agrees(&doc, &text, Some(heads));
        }
        let options = LoadOptions::new().text_encoding(TextEncoding::Utf16CodeUnit);
        let read = AutoCommit::load_with_options(&doc.save(), options).unwrap();
        agrees(&read, &text, None);
    }
}
