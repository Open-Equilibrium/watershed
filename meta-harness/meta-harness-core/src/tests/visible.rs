use crate::visible::{from_visible, visible, visible_lines, visible_name};

#[test]
fn keeps_windows_line_ends_and_writes_out_other_carriage_returns() {
    assert_eq!(
        visible_lines("one\r\ntwo\rthree\r\nfour\u{202E}\n"),
        "one\r\ntwo<U+000D>three\r\nfour<U+202E>\n"
    );
    assert_eq!(visible_lines("abc\r"), "abc<U+000D>");
    assert_eq!(visible_lines("abc\r\n"), "abc\r\n");
    assert_eq!(visible_lines("abc\r\r\n"), "abc<U+000D>\r\n");
}

#[test]
fn writes_out_every_kind_of_character_that_hides_or_reorders_text() {
    let characters = concat!(
        "\u{AD}\u{34F}\u{600}\u{61C}\u{6DD}\u{70F}\u{890}\u{8E2}\u{115F}\u{17B4}\u{180B}",
        "\u{200B}\u{2028}\u{2060}\u{3164}\u{FE00}\u{FEFF}\u{FFA0}\u{FFF0}\u{110BD}\u{110CD}",
        "\u{13430}\u{1BCA0}\u{1D173}\u{E0000}",
    );
    for character in characters.chars() {
        assert_eq!(
            visible(&character.to_string()),
            format!("<U+{:04X}>", u32::from(character))
        );
    }
}

#[test]
fn from_visible_reverses_visible_name_for_every_character() {
    for code in 0..=char::MAX as u32 {
        let Some(character) = char::from_u32(code) else {
            continue;
        };
        let name = format!("a{character}<U+0041>");
        assert_eq!(from_visible(&visible_name(&name)), name, "U+{code:04X}");
    }
}

#[test]
fn text_written_out_for_display_reads_back_as_the_original() {
    let original = "quote <U+202E> and \u{FE0F}\u{202E}, one\rtwo\r\n<U+0041> <U+zz";
    let shown = visible_lines(original);
    assert_eq!(from_visible(&shown), original);
    assert_eq!(
        from_visible("typed <U+0041> <U+202E"),
        "typed <U+0041> <U+202E"
    );
}
