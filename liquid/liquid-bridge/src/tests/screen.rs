use crate::screen::{Color, Pen, Screen};

fn screen(chunks: &[&str]) -> Screen {
    let mut screen = Screen::default();
    chunks.iter().for_each(|chunk| screen.feed(chunk));
    screen
}

fn text(chunks: &[&str]) -> String {
    screen(chunks).shown().text
}

#[test]
fn a_progress_line_shows_only_its_last_state() {
    assert_eq!(text(&["10%\r", "50%\r100%\ndone"]), "100%\ndone");
    assert_eq!(text(&["a\r\nb\r\n"]), "a\nb\n");
    assert_eq!(
        text(&["one\ntwo\nthree\u{1b}[2A\r\u{1b}[KONE"]),
        "ONE\ntwo\nthree"
    );
    assert_eq!(text(&["one\ntwo\u{1b}[1F\u{1b}[J1"]), "1");
    assert_eq!(text(&["abcdef\u{1b}[3D\u{1b}[XY\u{1b}[2@"]), "abcY  ef");
    assert_eq!(text(&["ab\u{8}X\u{1b}[3b"]), "aXXXX");
    assert_eq!(text(&["\u{1b}7start\u{1b}8S"]), "Start");
    assert_eq!(text(&["old\n\u{1b}[3J\u{1b}[2Jnew"]), "new");
    assert_eq!(text(&["a\nb\u{1b}[1A\r\u{1b}[Lc"]), "c\na\nb");
    assert_eq!(text(&["a\nb\nc\u{1b}[2A\u{1b}[M"]), "b\nc\n");
}

#[test]
fn escapes_that_draw_nothing_leave_no_trace_even_when_split() {
    assert_eq!(
        text(&["\u{1b}]0;ti", "tle\u{7}a\u{1b}", "[?25lb\u{1b}(Bc"]),
        "abc"
    );
    assert_eq!(text(&["\u{1b}Pq#0\u{1b}", "\\x\u{1b}]8;;u\u{1b}\\y"]), "xy");
    assert_eq!(text(&["a\u{1b}[3", "\u{1b}[1mb\0\u{7}\u{7f}"]), "ab");
    assert_eq!(text(&["\u{1b}]0;never closed\nnext"]), "\nnext");
}

#[test]
fn wide_and_combined_characters_keep_their_columns() {
    assert_eq!(text(&["日本\u{1b}[3GX"]), "日X ");
    assert_eq!(text(&["日本\u{1b}[2GX"]), " X本");
    assert_eq!(text(&["e\u{301}a\rx"]), "xa");
}

#[test]
fn colors_become_runs_counted_as_the_app_counts_text() {
    let shown = screen(&[
        "😀\u{1b}[1;31mred",
        "\u{1b}[0m \u{1b}[38;5;196;48;2;1;2;3mx\u{1b}[39;49mb\n",
        "\u{1b}[4:3;92mu\u{1b}[4:0;38:2::9:8:7mc\u{1b}[7;2;3;9mi",
    ])
    .shown();
    let plain = Pen::default();
    assert_eq!(shown.text, "😀red xb\nuci");
    assert_eq!(
        shown.styles,
        [
            (
                2,
                Pen {
                    bold: true,
                    foreground: Color::Palette(1),
                    ..plain
                }
            ),
            (5, plain),
            (
                6,
                Pen {
                    foreground: Color::Rgb(255, 0, 0),
                    background: Color::Rgb(1, 2, 3),
                    ..plain
                }
            ),
            (7, plain),
            (
                9,
                Pen {
                    underline: true,
                    foreground: Color::Palette(10),
                    ..plain
                }
            ),
            (
                10,
                Pen {
                    foreground: Color::Rgb(9, 8, 7),
                    ..plain
                }
            ),
            (
                11,
                Pen {
                    foreground: Color::Rgb(9, 8, 7),
                    inverse: true,
                    dim: true,
                    italic: true,
                    strike: true,
                    ..plain
                }
            ),
        ]
    );
}

#[test]
fn long_output_keeps_its_end_and_counts_the_lines_it_dropped() {
    let mut screen = Screen::default();
    for line in 0..50_000 {
        screen.feed(&format!("\u{1b}[3{}mline {line}\u{1b}[0m\r\n", line % 8));
    }
    let shown = screen.shown();
    assert!(screen.cut());
    assert!(shown.text.len() <= 65 * 1024, "{}", shown.text.len());
    assert!(shown.text.ends_with("line 49999\n"));
    assert!(
        shown
            .text
            .starts_with(&format!("line {}\n", shown.first_line))
    );
    assert!(shown.styles.len() <= 2001);

    let mut endless = Screen::default();
    for _ in 0..30 {
        endless.feed(&"x".repeat(10_000));
    }
    assert!(endless.cut());
    assert!(endless.shown().text.len() <= 70 * 1024);
}

#[test]
fn a_replacing_frame_starts_over_and_an_appending_one_goes_on() {
    use crate::api::command_output::Output;
    use meta_harness_core::{CommandOutputFrame, CommandOutputKind};

    let mut output = Output::new();
    let mut take = |kind, text: &str, truncated, running| {
        let shown = output.take(&CommandOutputFrame {
            kind,
            text: text.to_owned(),
            truncated,
            running,
        });
        (shown.text, shown.truncated, shown.running)
    };
    use CommandOutputKind::{Append, Replace};
    assert_eq!(
        take(Replace, "b\n\u{1b}[31", true, true),
        ("b\n".into(), true, true)
    );
    assert_eq!(take(Append, "mc", false, true), ("b\nc".into(), true, true));
    assert_eq!(take(Replace, "d", false, false), ("d".into(), false, false));
}
