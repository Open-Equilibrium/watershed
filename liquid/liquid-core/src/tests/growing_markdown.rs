use super::wander::Dice;
use crate::markdown::Item;
use crate::{GrowingMarkdown, MarkdownPatch, chat_blocks};

const PIECES: [&str; 87] = [
    "Plain text",
    "Some **bold** and `code`",
    "See [a] and [b][A] and ![c]",
    "[a]: https://a.example\n",
    "[A]: https://other.example \"Title\"\n",
    "[b]:\n  https://b.example\n  'late\n  title'\n",
    "[c]: picture.png\n",
    "[ẞ]: https://sharp.example\n",
    "[ss] [ß]",
    "[a]: https://later.example\n",
    "[a]: <https://angled.example>\n[b]: https://beside.example\n",
    "[ẞ]: https://again.example\n",
    "[SS]: https://double.example\n",
    "[ı]: https://dotless.example\n",
    "[i]: https://dotted.example\n",
    "[İ]: https://capital.example\n",
    "[i\u{307}]: https://combined.example\n",
    "[\u{212a}]: https://kelvin.example\n",
    "[Σ  Σ]: https://sigma.example\n",
    "[a\\]]: https://escaped.example\n",
    "[a|b]: https://piped.example\n",
    "[ı] [i] [I]",
    "[İ][] and [i\u{307}]",
    "[text][k] [K]",
    "[σ\nς]",
    "[a\\]] [a|b]",
    "| [a\\|b] | [a] |\n|---|---|\n| [i] | ![c] |\n",
    "[![c]](https://b.example)",
    "[![c][a]][b]",
    "[![][b]][a]",
    "[ ![](https://b.example/i.svg) ][b]",
    "[one ![c] two][i]",
    "- [![shot](shot.png)][a]",
    "[b]: https://b.example/other.svg\n",
    "> [a]: https://quoted.example\n",
    "- [b]: https://listed.example\n",
    "\n",
    "\n\n",
    "\n \t\n",
    "\r\n",
    "\r",
    "\r\n\r\n",
    "- item",
    "- [ ] task",
    "- [x] done\n  more",
    "1. one",
    "2) two",
    "* star",
    "  - nested",
    "    indented",
    "\ttab",
    "```rust\nlet a = 1;\n",
    "```\n",
    "~~~\n",
    "`",
    "``",
    "# Head",
    "#### Deep",
    "===\n",
    "---\n",
    "---",
    "-",
    "***\n",
    "> quote",
    ">",
    "| a | b |\n|---|---|\n| 1 | 2 |\n",
    "a | b\n",
    "-|-\n",
    "[^1]",
    "[^1]: A note\n",
    "<div>\n",
    "</div>\n",
    "<!-- open\n",
    "-->\n",
    "<b>inline</b>",
    "$$x^2$$",
    "$$\n",
    "$y$",
    "![shot](shot.png)",
    "![](https://b.example/i.svg)",
    "[Trip](liquid://page/p1#b1)",
    "https://a.example",
    "\\",
    "&amp; 🙂 é",
    "~~gone~~",
    " ",
    "title: x\n",
];

fn text(dice: &mut Dice) -> String {
    let mut text = String::new();
    if dice.below(8) == 0 {
        text.push_str("---\n");
    }
    for _ in 0..2 + dice.below(28) {
        text.push_str(PIECES[dice.below(PIECES.len())]);
        if dice.below(3) == 0 {
            text.push_str(["\n", "\n\n", "\r\n\r\n"][dice.below(3)]);
        }
    }
    text
}

fn apply(shown: &mut Vec<Item>, patches: Vec<MarkdownPatch>) {
    for MarkdownPatch { at, removed, items } in patches {
        shown.splice(at..at + removed, items);
    }
}

#[test]
fn a_growing_reply_shows_after_every_piece_what_a_whole_read_shows() {
    for seed in 0..4_000 {
        let mut dice = Dice(seed);
        let text = text(&mut dice);
        let most = 1 + dice.below(40);
        let mut growing = GrowingMarkdown::default();
        let mut shown = Vec::new();
        let mut from = 0;
        while from < text.len() {
            let mut to = (from + 1 + dice.below(most)).min(text.len());
            while !text.is_char_boundary(to) {
                to += 1;
            }
            apply(&mut shown, growing.add(&text[from..to]));
            assert_eq!(
                shown,
                chat_blocks(&text[..to]),
                "seed {seed}, after {:?}, then {:?}",
                &text[..from],
                &text[from..to]
            );
            from = to;
        }
    }
}

#[test]
fn repeated_marks_keep_the_text_and_outer_style() {
    let source = format!("{}x{} end", "**a ".repeat(240), " b**".repeat(240));
    let mut growing = GrowingMarkdown::default();
    let mut shown = Vec::new();
    for piece in [&source[..960], &source[960..]] {
        apply(&mut shown, growing.add(piece));
    }
    assert_eq!(shown, chat_blocks(&source));
    let [Item::Line(line)] = shown.as_slice() else {
        panic!()
    };
    assert_eq!(line.text(), source.replace("**", ""));
    assert_eq!(line.runs.iter().map(|(_, m)| m.len()).max(), Some(1));
    assert_eq!(line.runs.len(), 2);
}

#[test]
fn deep_containers_keep_the_source() {
    for prefix in ["> ", "- "] {
        let source = format!("{}notes", prefix.repeat(100));
        assert!(matches!(&chat_blocks(&source)[..], [Item::Line(line)] if line.text() == source));
    }
}

#[test]
fn tables_share_a_cell_limit_including_padding() {
    let table = |rows| {
        format!(
            "{}\n{}\n{}",
            "|h".repeat(32),
            "|-".repeat(32),
            "|x\n".repeat(rows)
        )
    };
    let tabs = format!("|a|b|\n|-|-|\n|left{}right|c|", "\t".repeat(4096));
    assert!(matches!(&chat_blocks(&tabs)[..], [Item::Line(line)] if line.text() == tabs));
    let large = table(127);
    let over = table(128);
    let cells = |items: &[Item]| {
        items
            .iter()
            .map(|item| match item {
                Item::Table(rows) => rows.iter().map(Vec::len).sum::<usize>(),
                _ => 0,
            })
            .sum::<usize>()
    };
    assert_eq!(cells(&chat_blocks(&large)), 4096);
    let mut growing = GrowingMarkdown::default();
    let mut shown = Vec::new();
    let mut source = String::new();
    for piece in [&large, "\nnext\n\n", &table(2)] {
        source.push_str(piece);
        apply(&mut shown, growing.add(piece));
        assert_eq!(shown, chat_blocks(&source));
    }
    assert_eq!(cells(&shown), 4096);
    let items = chat_blocks(&over);
    assert!(matches!(&items[..], [Item::Line(line)] if line.text() == over.trim_end()));
    for ours in [true, false] {
        assert!(crate::markdown::paste(&over, ours).len() > 128);
    }
}

#[test]
fn over_budget_tables_in_lists_keep_their_source() {
    let source = format!(
        "- {}\n  {}\n{}",
        "|h".repeat(32),
        "|-".repeat(32),
        "  |x\n".repeat(128)
    );
    assert!(
        matches!(&chat_blocks(&source)[..], [Item::Line(line)] if line.text() == source.trim_end())
    );
}
