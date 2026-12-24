#![allow(clippy::unwrap_used)]

use liquid_core::{
    Cell, Clipboard, Error, Given, Limit, MAX_PASTED_BYTES, MAX_PASTED_CELLS, MAX_PASTED_ROWS,
    read_cells,
};

fn text(text: &str) -> Clipboard {
    Clipboard {
        text: Some(text.into()),
        ..Clipboard::default()
    }
}

fn html(html: &str) -> Clipboard {
    Clipboard {
        text: Some("other".into()),
        html: Some(html.into()),
        own: None,
    }
}

fn texts(clipboard: &Clipboard) -> Vec<Vec<String>> {
    let rows = read_cells(clipboard).unwrap().into_iter();
    rows.map(|row| row.into_iter().map(|cell| cell.text).collect())
        .collect()
}

#[test]
fn tabs_and_lines_part_plain_text_as_excel_writes_it() {
    let cases: &[(&str, &[&[&str]])] = &[
        ("", &[]),
        ("one", &[&["one"]]),
        ("a\tb\nc\td", &[&["a", "b"], &["c", "d"]]),
        ("a\tb\r\nc\td\r\n", &[&["a", "b"], &["c", "d"]]),
        ("a\tb\tc\nd", &[&["a", "b", "c"], &["d", "", ""]]),
        ("a\n\n", &[&["a"], &[""]]),
        ("\t\n", &[&["", ""]]),
        ("\"two\nlines\"\tb", &[&["two\nlines", "b"]]),
        ("\"a \"\"b\"\"\"\tc", &[&["a \"b\"", "c"]]),
        ("\"a\tb\"", &[&["a\tb"]]),
        ("\"a\" b\tc", &[&["\"a\" b", "c"]]),
        ("\"open\tb\nc", &[&["\"open", "b"], &["c", ""]]),
        ("5\"\t\"", &[&["5\"", "\""]]),
    ];
    for (given, rows) in cases {
        assert_eq!(texts(&text(given)), *rows, "{given:?}");
    }
}

#[test]
fn an_html_table_gives_its_texts_and_nothing_else() {
    let page = "<html><head><style>td{color:red}</style></head><body>\
        <!--StartFragment--><p>before</p><TABLE><tbody>\
        <tr><td class=x>A &amp; B&#33;</td><td><b>two</b><br>lines</td></tr>\
        <tr><td>  far\n   apart </td><td><script>alert('x')</script><img src='http://a.b/c'>\
        <a href='http://a.b'>link</a></td></tr>\
        </tbody></table><!--EndFragment--></body></html>";
    assert_eq!(
        texts(&html(page)),
        [["A & B!", "two\nlines"], ["far apart", "link"]]
    );
}

#[test]
fn cells_over_several_columns_and_rows_keep_the_others_in_their_place() {
    let page = "<table><tr><td colspan=2>a</td><td>b</td></tr>\
        <tr><td rowspan='2'>c</td><td>d</td><td>e</td></tr><tr><td>f</td><td>g</td></tr></table>";
    assert_eq!(
        texts(&html(page)),
        [["a", "", "b"], ["c", "d", "e"], ["", "f", "g"]]
    );
}

#[test]
fn a_cell_over_several_rows_ends_there_even_past_a_shorter_row() {
    let page = "<table><tr><td>a</td><td rowspan=3>b</td></tr><tr></tr>\
        <tr><td>c</td></tr><tr><td>d</td><td>e</td></tr></table>";
    assert_eq!(
        texts(&html(page)),
        [["a", "b"], ["", ""], ["c", ""], ["d", "e"]]
    );
}

#[test]
fn exact_numbers_come_from_excel_and_sheets() {
    let page = "<table><tr><td x:num=\"0.0512\">5%</td><td x:num>415</td>\
        <td data-sheets-value='{\"1\":3,\"3\":46115}'>03/04/2026</td>\
        <td data-sheets-value=\"{&quot;1&quot;:2,&quot;2&quot;:&quot;7&quot;}\">7</td>\
        <td x:num=\"no\">8</td></tr></table>";
    let exact: Vec<Option<f64>> = read_cells(&html(page)).unwrap()[0]
        .iter()
        .map(|cell| cell.exact)
        .collect();
    assert_eq!(
        exact,
        [Some(0.0512), Some(415.0), Some(46_115.0), None, None]
    );
}

#[test]
fn html_without_a_table_leaves_the_plain_text() {
    let broken = ["<p>a</p>", "<table", "<table></table>", "<", ""];
    for page in broken {
        assert_eq!(texts(&html(page)), [["other"]], "{page:?}");
    }
    let open = "<table><tr><td>a<td>b<tr><td>c";
    assert_eq!(texts(&html(open)), [["a", "b"], ["c", ""]]);
}

#[test]
fn liquids_own_cells_come_first_when_they_can_be_read() {
    let mut clipboard = html("<table><tr><td>a</td></tr></table>");
    clipboard.own = Some(r#"{"rows":[[{"text":"5","cell":{"Number":5.25}}]]}"#.into());
    let own = Given {
        text: "5".into(),
        exact: None,
        own: Some(Cell::Number(5.25)),
        currency: None,
    };
    assert_eq!(read_cells(&clipboard).unwrap(), [[own]]);
    clipboard.own = Some("{\"rows\":3}".into());
    assert_eq!(texts(&clipboard), [["a"]]);
}

#[test]
fn a_clipboard_over_a_limit_is_refused_with_the_limit() {
    let limit = |name, value| Error::Limit(Limit { name, value });
    let rows = "a\n".repeat(MAX_PASTED_ROWS);
    assert_eq!(read_cells(&text(&rows)).unwrap().len(), MAX_PASTED_ROWS);
    let more = format!("{rows}a");
    assert_eq!(
        read_cells(&text(&more)),
        Err(limit("rows", MAX_PASTED_ROWS))
    );
    let wide = format!(
        "{}\n{}",
        "\t".repeat(200),
        "a\n".repeat(MAX_PASTED_ROWS / 2)
    );
    assert_eq!(
        read_cells(&text(&wide)),
        Err(limit("cells", MAX_PASTED_CELLS))
    );
    let spanned = "<table><tr><td colspan=4000000000>a</td></tr></table>";
    let shown = texts(&html(spanned)).remove(0);
    assert_eq!(shown[0], "a");
    assert!(shown.len() <= 1_000);
    let large = "a".repeat(MAX_PASTED_BYTES + 1);
    assert_eq!(
        read_cells(&text(&large)),
        Err(limit("bytes", MAX_PASTED_BYTES))
    );
}

#[test]
fn only_a_clipboard_that_is_a_table_and_nothing_else_makes_one() {
    let text = |text: &str| Clipboard {
        text: Some(text.into()),
        ..Clipboard::default()
    };
    let html = |html: &str| Clipboard {
        html: Some(html.into()),
        ..text("a\tb\nc\td")
    };
    let cells = "<style>td { color: red }</style><table><tr><td>a<td>b</table>";
    for (clipboard, holds) in [
        (text("a\tb\nc\td\n"), true),
        (text("a\tb"), false),
        (text("a b\nc d"), false),
        (text("if x {\n\treturn\n}"), false),
        (text("\ta\tb\n\tc\td"), false),
        (text("a\tb\nc"), false),
        (html(cells), true),
        (html(&format!("<p>Read this:</p>{cells}")), false),
        (html(&format!("{cells}{cells}")), false),
        (html(&format!("{cells}<p>Best, Ada")), false),
        (html(&format!("{cells}Best, Ada")), false),
        (html(&format!("{cells}\n &nbsp;")), true),
        (html("<table><tr><td>a</table>"), false),
        (html("<span>a b</span>"), true),
    ] {
        assert_eq!(
            liquid_core::cells_for_table(&clipboard).is_some(),
            holds,
            "{clipboard:?}"
        );
    }
    let alone = Clipboard {
        html: Some(cells.into()),
        ..Clipboard::default()
    };
    assert!(liquid_core::cells_for_table(&alone).is_some());
}

#[test]
fn a_cell_over_more_rows_than_a_span_can_take_moves_no_other_cell() {
    let below = "<tr><td>b</td></tr>".repeat(1_200);
    let page = format!("<table><tr><td rowspan=1201>a</td><td>b</td></tr>{below}</table>");
    let rows = texts(&html(&page));
    assert_eq!(rows.len(), 1_201);
    assert!(rows.iter().all(|row| row.len() == 2 && row[1] == "b"));
}

#[test]
fn a_line_over_the_limit_is_refused_before_all_of_it_is_read() {
    let time = |clipboard: &Clipboard| {
        let start = std::time::Instant::now();
        let read = read_cells(clipboard);
        (read.map(|rows| rows[0].len()), start.elapsed())
    };
    let (read, fair) = time(&text(&"\t".repeat(MAX_PASTED_CELLS - 1)));
    assert_eq!(read, Ok(MAX_PASTED_CELLS));
    let tabs = "\t".repeat(MAX_PASTED_BYTES);
    let limit = Limit {
        name: "cells",
        value: MAX_PASTED_CELLS,
    };
    let (read, long) = time(&text(&tabs));
    assert_eq!(read, Err(Error::Limit(limit)));
    assert!(long < fair * 20, "{long:?} after {fair:?}");
    let page = html(&format!("{tabs}<td>").repeat(4));
    let start = std::time::Instant::now();
    assert!(liquid_core::cells_for_table(&page).is_none());
    assert!(start.elapsed() < fair * 20);
}
