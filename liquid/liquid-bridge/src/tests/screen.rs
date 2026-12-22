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
        text(&["one\ntwo\nthree\u{1b}[2A\r\u{1b}[KO"]),
        "O\ntwo\nthree"
    );
    assert_eq!(text(&["one\ntwo\u{1b}[1F\u{1b}[J1"]), "1");
    assert_eq!(text(&["abcdef\u{1b}[3D\u{1b}[2XY\u{1b}[2@"]), "abcY   f");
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

#[test]
fn what_t3_replays_to_a_new_viewer_shows_as_t3_folded_it() {
    let blank = "\n".repeat(63);
    assert_eq!(
        text(&[&format!("old\n{blank}\u{1b}[2Jnew\nlast")]),
        "old\nnew\nlast"
    );
    assert_eq!(text(&["a\tbc\u{1b}[3GX"]), "a\tXc");
    let long = "x".repeat(30_000);
    let shown = text(&[&long, "\u{1b}[20001G", "Y"]);
    assert_eq!(shown.find('Y'), Some(20_000));
}

#[test]
fn many_long_lines_share_one_budget_and_the_end_stays() {
    let json = format!("{}\n", "x".repeat(25_000)).repeat(40);
    let long = screen(&[&json, "end"]);
    let shown = long.shown().text;
    assert!(long.cut());
    assert!(shown.len() <= 64 * 1024, "{}", shown.len());
    assert!(shown.len() > 40_000, "{}", shown.len());
    assert!(shown.ends_with("x\nend"));

    let marks = "e\u{301}\u{302}\u{303}".repeat(40_000);
    let marked = screen(&[&marks]).shown().text;
    assert!(marked.encode_utf16().count() <= 64 * 1024);
    assert!(marked.starts_with('e'));

    let one = screen(&[&"y".repeat(300_000), "\nend"]).shown().text;
    assert!(one.len() > 60_000 && one.ends_with("y\nend"));

    let above = "a".repeat(30_000);
    let below = format!("\n{}end\u{1b}[1A\r{above}", "z".repeat(60_000));
    let below = screen(&[&below]).shown().text;
    assert!(below.starts_with(&format!("{above}\nz")) && below.ends_with("zend"));
    assert!(below.len() <= 64 * 1024, "{}", below.len());
}

#[test]
fn a_short_escape_never_draws_more_than_a_wide_terminal() {
    for escape in [
        "a\u{1b}[65536b",
        "\u{1b}[65536Ga",
        "ab\u{1b}[1D\u{1b}[65536@",
    ] {
        let drawn = text(&[escape]).len();
        assert!((100..=1100).contains(&drawn), "{escape:?} {drawn}");
    }
    let started = std::time::Instant::now();
    let shown = screen(&["x", &"\u{1b}[65536b".repeat(2000)]).shown();
    assert!(shown.text.len() <= 64 * 1024);
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
}

#[test]
fn hidden_characters_are_written_out_and_take_no_column() {
    assert_eq!(text(&["a\u{202e}b\u{200b}c"]), "a<U+202E>b<U+200B>c");
    assert_eq!(text(&["\u{feff}first"]), "<U+FEFF>first");
    assert_eq!(text(&["a\u{202e}bc\u{1b}[2GX"]), "a<U+202E>Xc");
    assert_eq!(text(&["say <U", "+202E>"]), "say <U+003C>U+202E>");
    let shown = screen(&["\u{202e}\u{1b}[1mb"]).shown();
    assert_eq!(shown.text, "<U+202E>b");
    assert_eq!(
        shown.styles,
        [(
            8,
            Pen {
                bold: true,
                ..Pen::default()
            }
        )]
    );
}

#[test]
fn of_too_many_colors_the_newest_stay() {
    let shown = screen(&[&(0..3000)
        .map(|at| format!("\u{1b}[3{}mx", 1 + at % 2))
        .collect::<String>()])
    .shown();
    assert!(shown.styles.len() <= 2001);
    assert_eq!(shown.styles.last().map(|(at, _)| *at), Some(2999));
}

#[test]
fn output_stored_with_its_item_reads_as_it_did_live() {
    use crate::api::command_output::{Output, stored_output};
    use meta_harness_core::{CommandOutputFrame, CommandOutputKind};

    let raw = "10%\r\u{1b}[31mdeleted\u{1b}[0m \u{202e}txt.a\u{200b}\n";
    let stored = stored_output(raw.to_owned());
    assert_eq!(stored.text, "deleted <U+202E>txt.a<U+200B>");
    let live = Output::new().take(&CommandOutputFrame {
        kind: CommandOutputKind::Replace,
        text: raw.to_owned(),
        truncated: false,
        running: false,
    });
    assert_eq!(live.text.trim_end(), stored.text);
    assert_eq!((live.styles, live.running), (stored.styles, stored.running));

    let long = stored_output(format!("first\n{}last", "é line\n".repeat(100_000)));
    assert!(long.truncated && long.text.encode_utf16().count() <= 64 * 1024);
    assert!(long.text.starts_with("é line\n") && long.text.ends_with("last"));
}
