use encoding_rs::WINDOWS_1252;
use liquid_core::{CsvFile, read_csv};

fn read(bytes: impl AsRef<[u8]>) -> CsvFile {
    read_csv(bytes.as_ref(), None, 1_000)
}

fn texts(file: &CsvFile) -> Vec<Vec<&str>> {
    let rows = file.rows.iter();
    rows.map(|row| row.iter().map(String::as_str).collect())
        .collect()
}

fn utf_16(text: &str, mark: bool, big: bool) -> Vec<u8> {
    let marked = mark.then_some('\u{feff}').into_iter().chain(text.chars());
    let units: Vec<u16> = marked.collect::<String>().encode_utf16().collect();
    let bytes = units.iter().map(|unit| match big {
        true => unit.to_be_bytes(),
        false => unit.to_le_bytes(),
    });
    bytes.flatten().collect()
}

#[test]
fn every_usual_separator_is_found_by_reading_the_file() {
    for separator in [',', ';', '\t', '|'] {
        let text = "No.;Kunde;Betrag\nINV-1;Müller;5\nINV-2;Café Aster;7\n";
        let file = read(text.replace(';', &separator.to_string()));
        assert_eq!(
            (file.separator, file.others.as_slice()),
            (Some(separator), &[][..])
        );
        assert_eq!(texts(&file)[1], ["INV-1", "Müller", "5"]);
        assert_eq!(file.total, 3);
    }
}

#[test]
fn an_amount_with_a_decimal_comma_does_not_split_a_file_with_semicolons() {
    let file = read("Name;Betrag\nA;1,50\nB;2,30\n");
    assert_eq!((file.separator, file.others.len()), (Some(';'), 0));
    let unnamed = read("A;1,50\nB;2,30\n");
    assert_eq!((unnamed.separator, unnamed.others), (Some(';'), vec![',']));
    let other = read_csv(b"A;1,50\nB;2,30\n", Some(','), 10);
    assert_eq!(texts(&other), [["A;1", "50"], ["B;2", "30"]]);
    assert_eq!((other.separator, other.others), (Some(','), vec![';']));
}

#[test]
fn a_file_of_one_column_and_uneven_lines_are_read_as_they_are() {
    let one = read("Name\nAster\nNordwind\n");
    assert_eq!(texts(&one), [["Name"], ["Aster"], ["Nordwind"]]);
    assert_eq!(one.separator, None);
    let names = read("Name\nLopez, Ana\nAster\nNordwind\n");
    assert_eq!(texts(&names)[1], ["Lopez, Ana"]);
    let uneven = read("a,b,c\n1,2\n3,4,5,6\n\n,,\n7\n");
    let rows = [
        ["a", "b", "c", ""],
        ["1", "2", "", ""],
        ["3", "4", "5", "6"],
        ["7", "", "", ""],
    ];
    assert_eq!(texts(&uneven), rows);
}

#[test]
fn quotes_hold_separators_lines_and_quotes_and_an_open_one_is_just_a_sign() {
    let file = read("a,b\r\n\"x, \"\"y\"\"\nz\",\"\"\r5\" pipe,\"open\r\nlast,1");
    let rows = [
        ["a", "b"],
        ["x, \"y\"\nz", ""],
        ["5\" pipe", "\"open"],
        ["last", "1"],
    ];
    assert_eq!(texts(&file), rows);
    assert_eq!(file.unclosed, Some(4));
    for (text, line) in [
        ("\"a\" b,c\n1,2\n", None),
        ("a,b\r\n\r\n1,\"x", Some(3)),
        ("\"say \"\"hi", Some(1)),
        ("sep=;\na;\"b\nc\"\n\"d", Some(4)),
    ] {
        assert_eq!(read(text).unclosed, line, "{text}");
    }
}

#[test]
fn a_line_that_names_the_separator_is_followed_and_left_out() {
    let file = read("sep=|\r\na|b,c\r\n1|2,3\r\n");
    assert_eq!(texts(&file), [["a", "b,c"], ["1", "2,3"]]);
    assert_eq!((file.separator, file.others.len()), (Some('|'), 0));
}

#[test]
fn every_usual_encoding_is_found_by_reading_the_file() {
    let text = "Name,Preis\nCafé Müller,5 €\n";
    let mut marked = b"\xef\xbb\xbf".to_vec();
    marked.extend(text.as_bytes());
    let mut files = vec![text.into(), marked, WINDOWS_1252.encode(text).0.to_vec()];
    for mark in [true, false] {
        files.extend([false, true].map(|big| utf_16(text, mark, big)));
    }
    for (at, bytes) in files.iter().enumerate() {
        let rows = [["Name", "Preis"], ["Café Müller", "5 €"]];
        assert_eq!(texts(&read(bytes)), rows, "{at}");
    }
}

#[test]
fn an_apostrophe_that_only_keeps_excel_from_running_a_text_goes() {
    let cells = [
        "'=1+1", "''=1", "'-x", "'@x", "'n Abend", "'", "=1+1", "'+43 660",
    ];
    let file = read(cells.join("|") + "\n");
    let kept = [
        "=1+1", "'=1", "-x", "@x", "'n Abend", "'", "=1+1", "+43 660",
    ];
    assert_eq!(texts(&file)[0], kept);
}

#[test]
fn a_long_file_is_counted_whole_but_kept_only_up_to_the_limit() {
    let text = "a,b\n".repeat(5_000);
    let file = read_csv(text.as_bytes(), None, 100);
    assert_eq!((file.total, file.rows.len()), (5_000, 100));
}

#[test]
fn bytes_that_are_no_text_at_all_are_read_without_a_panic() {
    for bytes in [
        &b""[..],
        b"\0",
        b"\xff\xfe",
        b"\xff\xfe\0",
        b"\"",
        b"sep=",
        b"\r",
        b"sep=;",
    ] {
        read(bytes);
    }
    let zip: Vec<u8> = (0..4_000u32).map(|at| (at * at % 251) as u8).collect();
    read(zip);
}

#[test]
fn a_small_file_with_one_wide_line_takes_no_more_room_than_the_cells_of_an_import() {
    let mut text = vec!["x"; 500].join(",");
    text.push_str(&"\ny".repeat(20_000));
    let file = read_csv(text.as_bytes(), Some(','), 20_001);
    assert_eq!((file.total, file.rows.len()), (20_001, 401));
    let mut text = "y\n".repeat(20_000);
    text.push_str(&vec!["x"; 500].join(","));
    let file = read_csv(text.as_bytes(), Some(','), 20_001);
    assert_eq!((file.total, file.rows.len()), (20_001, 20_000));
    assert_eq!(file.rows[0].len(), 1);
}
