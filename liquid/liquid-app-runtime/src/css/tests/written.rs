use super::super::Styles;
use super::super::sheet::supports;
use super::super::svg;
use super::super::tokens::Scanner;

const CASES: &str = "../app/test/css_conformance";

fn read(folder: &str) -> String {
    let path = format!(
        "{}/{CASES}/{folder}/supports.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}

fn block<'t>(text: &'t str, name: &str) -> &'t str {
    let head = format!("=== {name}");
    let mut blocks = text.split("\n=== ");
    blocks
        .find(|block| {
            block
                .trim_start_matches("=== ")
                .split_whitespace()
                .next()
                .is_some_and(|found| head.ends_with(&format!(" {found}")))
        })
        .unwrap()
}

#[test]
fn a_declaration_is_kept_or_left_out_as_in_chromium() {
    let (cases, expected) = (read("cases"), read("expected"));
    let mut wrong = Vec::new();
    for case in cases.split("\n=== ") {
        let name = case.trim_start_matches("=== ").split_whitespace().next();
        let expected = block(&expected, name.unwrap());
        for line in case.lines() {
            let asked = line.strip_prefix("@supports ");
            let Some((asked, rule)) = asked.and_then(|line| line.split_once(" { .page > .")) else {
                continue;
            };
            let class = rule.split_whitespace().next().unwrap();
            let is_drawn = |line: &str| {
                let mut parts = line.split_whitespace();
                parts.next().and_then(|name| name.strip_prefix("div.")) == Some(class)
                    && parts.nth(2) == Some("20")
            };
            let is_valid = expected.lines().any(is_drawn);
            if asked.starts_with("selector") {
                let tokens = Scanner::new(asked).until(&[]).unwrap();
                if supports(&tokens).unwrap_or(false) != is_valid {
                    wrong.push(asked.to_owned());
                }
                continue;
            }
            let written = &asked[1..asked.len() - 1];
            let css = format!(".a {{ {written} }}");
            match Styles::new(&[("a.css", &css)]) {
                Err(error) => wrong.push(format!("refused: {error}")),
                Ok(styles) if styles.notes.is_empty() != is_valid => {
                    wrong.push(format!("{written}: {:?}", styles.notes))
                }
                Ok(_) => {}
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn letters_written_as_numbers_are_read_once() {
    let text = "&#x26; &#38; &amp;#38; &lt;&#8364;&#x1F600; &#0; & &none;";
    let (drawing, _) = svg::parse(&format!("<svg><text>{text}</text></svg>")).unwrap();
    let read = &drawing["children"][0]["children"][0];
    assert_eq!(read, "& & &#38; <€😀 &#0; & &none;");
}
