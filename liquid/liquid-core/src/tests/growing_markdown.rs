use crate::markdown::Item;
use crate::{GrowingMarkdown, MarkdownPatch, chat_blocks};

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as usize % sides
    }
}

const PIECES: [&str; 62] = [
    "Plain text",
    "Some **bold** and `code`",
    "See [a] and [b][A] and ![c]",
    "[a]: https://a.example\n",
    "[A]: https://other.example \"Title\"\n",
    "[b]:\n  https://b.example\n  'late\n  title'\n",
    "[c]: picture.png\n",
    "[ẞ]: https://sharp.example\n",
    "[ss] [ß]",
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
    if dice.roll(8) == 0 {
        text.push_str("---\n");
    }
    for _ in 0..2 + dice.roll(28) {
        text.push_str(PIECES[dice.roll(PIECES.len())]);
        if dice.roll(3) == 0 {
            text.push_str(["\n", "\n\n", "\r\n\r\n"][dice.roll(3)]);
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
        let most = 1 + dice.roll(40);
        let mut growing = GrowingMarkdown::default();
        let mut shown = Vec::new();
        let mut from = 0;
        while from < text.len() {
            let mut to = (from + 1 + dice.roll(most)).min(text.len());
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
fn a_piece_of_a_long_reply_reads_only_its_open_end() {
    let part = "The build fails because `key_after` returns **None** first.\n\n- check\n- test\n\n```rust\nlet key = 1;\n```\n\nSee [the notes].\n\n";
    let read = |parts: usize| {
        let text = part.repeat(parts);
        let mut growing = GrowingMarkdown::default();
        let mut moved = 0;
        for piece in text.as_bytes().chunks(16) {
            let patches = growing.add(std::str::from_utf8(piece).unwrap());
            moved += patches.iter().map(|patch| patch.items.len()).sum::<usize>();
        }
        (growing.parsed, moved, text.len())
    };
    let (parsed, moved, length) = read(240);
    assert!(parsed < 12 * length, "{parsed} of {length}");
    assert!(moved < length / 8, "{moved} blocks for {length}");
    let (half, ..) = read(120);
    assert!(parsed < half * 21 / 10, "{half}, then {parsed}");
}

#[test]
fn a_late_link_changes_only_the_blocks_that_name_it() {
    let mut growing = GrowingMarkdown::default();
    let mut shown = Vec::new();
    apply(
        &mut shown,
        growing.add("One\n\nSee [notes].\n\nThree\n\nFour\n\n"),
    );
    let patches = growing.add("[notes]: https://a.example\n");
    let places: Vec<_> = patches
        .iter()
        .map(|patch| (patch.at, patch.removed, patch.items.len()))
        .collect();
    assert_eq!(places, [(1, 1, 1)]);
}
