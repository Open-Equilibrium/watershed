use std::collections::HashSet;

use liquid_core::{
    AddressKind, BlockId, FieldKind, FoundKind, Given, NumberFormat, NumberStyle, Region, RowNames,
    find_kind,
};

fn english() -> Region {
    Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    }
}

fn german() -> Region {
    let long = [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ];
    Region {
        decimal: ',',
        group: '.',
        day_first: true,
        currency: "EUR".into(),
        language: "de".into(),
        months: long.map(str::to_owned).into(),
    }
}

fn found(cells: &[&str], region: &Region) -> FoundKind {
    let given: Vec<Given> = cells.iter().map(|text| Given::text(*text)).collect();
    find_kind(&given, region, &[])
}

fn told(found: &FoundKind) -> String {
    let kind = match found.kind {
        FieldKind::Select if found.several => "Select, several".into(),
        FieldKind::Number => match &found.format.style {
            NumberStyle::Plain | NumberStyle::Address(_) => "Number".into(),
            NumberStyle::Percent => "Number %".into(),
            NumberStyle::Currency(code) => format!("Number {code}"),
        },
        kind => format!("{kind:?}"),
    };
    match found.unsure {
        true => format!("{kind}?"),
        false => kind,
    }
}

#[test]
fn a_column_gets_the_kind_that_every_filled_cell_fits() {
    let (en, de) = (english(), german());
    let cases: &[(&[&str], &Region, &str)] = &[
        (&[], &en, "Text"),
        (&["", " "], &en, "Text"),
        (&["yes", "No", "", "YES"], &en, "Checkbox"),
        (&["TRUE", "FALSE"], &en, "Checkbox"),
        (&["WAHR", "falsch", "no"], &de, "Checkbox"),
        (&["ja", "nein"], &en, "Text"),
        (&["x", "", "X"], &en, "Checkbox"),
        (&["x", "yes"], &en, "Text"),
        (&["x", "y"], &en, "Text"),
        (&["2026-04-20", "2026-12-01"], &en, "Date"),
        (&["20.04.2026", "1.5.2026"], &en, "Date"),
        (&["04/20/2026", "05/02/2026"], &de, "Date"),
        (&["20/04/2026", "05/02/2026"], &en, "Date"),
        (&["03/04/2026"], &en, "Date?"),
        (&["04/04/2026"], &en, "Date"),
        (&["Apr 12, 2026", "2 May 2026"], &en, "Date"),
        (&["12. März 2026", "1. Mai 2026"], &de, "Date"),
        (&["12. März 2026"], &en, "Text"),
        (&["2026-04-20 00:00:00"], &en, "Date"),
        (&["2026-04-20 10:30"], &en, "Text"),
        (&["2026-02-30"], &en, "Text"),
        (&["1-2"], &en, "Text"),
        (&["MARCH1"], &en, "Text"),
        (&["5/6"], &en, "Text"),
        (&["1.2.26"], &en, "Text"),
        (&["April 2026"], &en, "Text"),
        (&["2026-04-20", "soon"], &en, "Text"),
        (&["1", "2.5", "-3", "0", "0.5"], &en, "Number"),
        (&["415", "2050", "135,5"], &de, "Number"),
        (&["1,240.50", "2,000.00"], &de, "Number"),
        (&["1.240"], &de, "Number?"),
        (&["1.240", "1.5"], &de, "Number"),
        (&["5%", "7.5 %"], &en, "Number %"),
        (&["€415.00", "€2,050.00"], &en, "Number EUR"),
        (&["1.240,00 €", "-5,00 €"], &de, "Number EUR"),
        (&["CHF 5", "CHF 7"], &de, "Number CHF"),
        (&["5%", "5"], &en, "Text"),
        (&["€5", "$5"], &en, "Text"),
        (&["01010", "02020"], &en, "Text"),
        (&["+43 660 1234567"], &en, "Text"),
        (&["660 123"], &en, "Text"),
        (&["4111111111111111"], &en, "Text"),
        (&["123456789012345"], &en, "Number"),
        (&["1E5", "2E7"], &en, "Text"),
        (&["10:30", "11:00"], &en, "Text"),
        (&["NaN", "inf"], &en, "Text"),
        (&["=1+1", "=2"], &en, "Text"),
        (&["1,24,5"], &en, "Text"),
        (
            &["Open", "Paid", "Open", "open", "Paid", "Paid"],
            &en,
            "Select",
        ),
        (&["Open", "Paid", "Open", "Paid", "Paid"], &en, "Text"),
        (
            &["Red, Blue", "Red", "Blue", "Red, Blue", "Blue", "Red"],
            &en,
            "Select, several",
        ),
        (
            &[
                "Vienna, Austria",
                "Graz, Austria",
                "Vienna, Austria",
                "Graz, Austria",
                "Vienna, Austria",
                "Graz, Austria",
            ],
            &en,
            "Select",
        ),
        (&["Aster", "Nordwind", "Lopez"], &en, "Text"),
        (&["two\nlines", "two\nlines", "two\nlines"], &en, "Text"),
    ];
    let wrong: Vec<_> = cases
        .iter()
        .map(|(cells, region, kind)| (cells, *kind, told(&found(cells, region))))
        .filter(|(_, kind, found)| kind != found)
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_column_of_web_or_mail_addresses_is_found_and_a_phone_number_never() {
    let url = Some(AddressKind::Url);
    let email = Some(AddressKind::Email);
    for (cells, address) in [
        (&["https://adler.example/a b".replace(' ', "%20")][..], url),
        (
            &["http://localhost:8080".into(), "WWW.Haas.example".into()],
            url,
        ),
        (&["https://haas.example?q=1".into(), String::new()], url),
        (
            &[
                "ben@berger.example".into(),
                " lena+1@berger.example ".into(),
            ],
            email,
        ),
        (&["https://ben@berger.example".into()], url),
        (
            &["ben@berger.example".into(), "https://berger.example".into()],
            None,
        ),
        (&["https://adler.example".into(), "ask Ben".into()], None),
        (&["https://adler.example and more".into()], None),
        (&["https://".into()], None),
        (&["https://:80".into()], None),
        (&["javascript:alert(1)".into()], None),
        (&["file:///etc/hosts".into()], None),
        (&["report.pdf".into()], None),
        (&["www.".into()], None),
        (&["www.1".into()], None),
        (&["ben@berger".into()], None),
        (&["@berger.example".into()], None),
        (&["Ben <ben@berger.example>".into()], None),
        (&["mailto:ben@berger.example".into()], None),
        (&["+43 664 555 0181".into()], None),
        (&["+436645550181".into(), "tel:01010".into()], None),
    ] {
        let given: Vec<_> = cells.iter().map(Given::text).collect();
        let found = find_kind(&given, &english(), &[]);
        assert_eq!(found.format.address(), address, "{cells:?}");
        assert!(
            address.is_none() || found.kind == FieldKind::Text,
            "{cells:?}"
        );
    }
    let again = ["ben@berger.example"; 6].map(Given::text);
    let found = find_kind(&again, &english(), &[]);
    assert_eq!(found.format.address(), email);
}

#[test]
fn a_web_address_is_one_that_a_browser_can_read() {
    let url = Some(AddressKind::Url);
    for (text, address) in [
        ("http://[::1]:8080/a", url),
        ("https://[2001:db8::7]", url),
        ("https://[::1", None),
        ("https://[ben]/", None),
        ("https://haas.example:8443/a", url),
        ("https://haas.example:", url),
        ("https://haas.example:99999", None),
        ("https://haas.example:web", None),
        ("www.haas.example:8443", url),
        ("https://ben:secret@haas.example", url),
        ("https://ben@", None),
        ("https://ben@:80", None),
        ("www.ben@www.haas.example", Some(AddressKind::Email)),
        ("https://haas%20gmbh.example", None),
        ("https://haas<b>.example", None),
        ("https://haas.example/a%20b", url),
        ("https:///haas.example", None),
        ("https:haas.example", None),
        ("https:\\\\haas.example", None),
        ("https:///", None),
        ("https://?q=1", None),
        ("https://#top", None),
        ("https://m\u{fc}ller.example/\u{e9}", url),
        ("www.m\u{fc}ller.example", url),
        ("https://\u{4f8b}\u{3048}.example", url),
        ("https://xn--mller-kva.example", url),
        ("https://xn--\u{fc}.example", None),
        ("https://10.0.0.1", url),
        ("https://256.0.0.1", None),
        ("ftp://haas.example", None),
    ] {
        let found = find_kind(&[Given::text(text)], &english(), &[]);
        assert_eq!(found.format.address(), address, "{text}");
    }
}

#[test]
fn texts_that_come_back_make_a_select_up_to_its_limits() {
    let texts = |distinct: usize, times: usize, length: usize| -> Vec<String> {
        let one = |at: usize| format!("{:a<length$}", format!("{}-", (b'a' + at as u8) as char));
        let times = 0..times;
        times.flat_map(|_| (0..distinct).map(one)).collect()
    };
    let kind = |texts: Vec<String>| {
        let given: Vec<_> = texts.into_iter().map(Given::text).collect();
        find_kind(&given, &english(), &[]).kind
    };
    assert_eq!(kind(texts(20, 3, 40)), FieldKind::Select);
    assert_eq!(kind(texts(21, 3, 40)), FieldKind::Text);
    assert_eq!(kind(texts(20, 2, 40)), FieldKind::Text);
    assert_eq!(kind(texts(20, 3, 41)), FieldKind::Text);
}

#[test]
fn a_number_keeps_how_it_was_written() {
    let format = |cells: &[&str], region: &Region| {
        let found = found(cells, region);
        assert_eq!(found.kind, FieldKind::Number, "{cells:?}");
        found.format
    };
    let plain = NumberFormat::default();
    let ungrouped = NumberFormat {
        thousands: false,
        ..plain.clone()
    };
    assert_eq!(format(&["1", "2.5"], &english()), plain);
    assert_eq!(format(&["1,240", "2.5"], &english()), plain);
    assert_eq!(format(&["2024", "2025"], &english()), ungrouped);
    assert_eq!(
        format(&["€415.00", "€2,050.00"], &english()),
        NumberFormat {
            style: NumberStyle::Currency("EUR".into()),
            decimals: Some(2),
            thousands: true,
        }
    );
}

#[test]
fn the_exact_value_of_the_other_program_settles_what_reads_two_ways() {
    let given = |text: &str, exact: f64| Given {
        text: text.into(),
        exact: Some(exact),
        own: None,
        currency: None,
        outside: None,
    };
    let unsure = |cells: &[Given], region: &Region| {
        let found = find_kind(cells, region, &[]);
        (found.kind, found.unsure)
    };
    let april = given("03/04/2026", 46_115.0);
    assert_eq!(
        unsure(std::slice::from_ref(&april), &english()),
        (FieldKind::Date, false)
    );
    assert_eq!(
        unsure(&[given("1.240", 1_240.0)], &english()),
        (FieldKind::Number, false)
    );
    assert_eq!(
        unsure(&[given("1.24E+05", 124_000.0)], &english()),
        (FieldKind::Number, false)
    );
    assert_eq!(
        unsure(&[given("01010", 1_010.0)], &english()),
        (FieldKind::Text, false)
    );
}

#[test]
fn the_names_of_one_tables_rows_make_a_link() {
    let customers = BlockId::new().unwrap();
    let names: HashSet<String> = ["Aster", "Nordwind", "2026-04-20"]
        .map(str::to_owned)
        .into();
    let tables = [RowNames {
        table: customers.clone(),
        names,
    }];
    let find = |cells: &[&str]| {
        let given: Vec<Given> = cells.iter().map(|text| Given::text(*text)).collect();
        let found = find_kind(&given, &english(), &tables);
        (found.kind, found.table)
    };
    assert_eq!(
        find(&["Aster", "", "Nordwind"]),
        (FieldKind::Link, Some(customers))
    );
    assert_eq!(find(&["Aster", "Lopez"]), (FieldKind::Text, None));
    assert_eq!(find(&["2026-04-20"]), (FieldKind::Date, None));
}

#[test]
fn a_number_with_more_places_than_a_format_counts_is_text() {
    let long = |places: usize| format!("0.{}1", "0".repeat(places - 1));
    for places in [254, 255, 256, 257, 300] {
        let given = |text: String, exact| Given {
            text,
            exact,
            own: None,
            currency: None,
            outside: None,
        };
        let percent = given(
            format!("{}%", long(places)),
            Some(10_f64.powi(-(places as i32) - 2)),
        );
        let plain = given(long(places), None);
        for cell in [plain, percent] {
            let found = find_kind(std::slice::from_ref(&cell), &english(), &[]);
            let kind = match places {
                254 | 255 => FieldKind::Number,
                _ => FieldKind::Text,
            };
            assert_eq!(found.kind, kind, "{places} {cell:?}");
        }
    }
}

#[test]
fn turkish_answers_are_known_in_capitals() {
    let turkish = Region {
        language: "tr".into(),
        ..english()
    };
    for answers in [["HAYIR", "EVET"], ["YANLIŞ", "DOĞRU"], ["hayır", "NO"]] {
        assert_eq!(found(&answers, &turkish).kind, FieldKind::Checkbox);
    }
}
