use super::tokens::{Failure, Scanner, Token, failure, trimmed};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Imports {
    pub files: Vec<(String, usize)>,
    pub end: usize,
}

pub fn imports(source: &str) -> Result<Imports, Failure> {
    let mut found = Imports::default();
    let mut scanner = Scanner::new(source);
    let mut layered = false;
    loop {
        scanner.skip_space()?;
        let start = scanner.at;
        if scanner.peek() != Some('@') {
            return Ok(found);
        }
        let prelude = scanner.until(&['{', ';', '}'])?;
        let whole = scanner.eat(';') || scanner.peek().is_none();
        let Some(Token::At(name)) = prelude.first().filter(|_| whole) else {
            return Ok(found);
        };
        match (name.as_str(), trimmed(&prelude[1..])) {
            ("charset", _) => {}
            ("layer", _) => layered = true,
            ("import", _) if layered => {
                return failure(start, "@import stands before @layer in an App");
            }
            ("import", [Token::Text(file) | Token::Url(file)]) => {
                found.files.push((named(file, start)?, start));
                found.end = scanner.at;
            }
            ("import", _) => {
                return failure(
                    start,
                    "@import takes only a file; write @media, @supports and @layer around the rules in that file",
                );
            }
            _ => return Ok(found),
        }
    }
}

fn named(file: &str, start: usize) -> Result<String, Failure> {
    let file = file.trim();
    if !file.to_ascii_lowercase().ends_with(".css") || file.starts_with('/') || file.contains(':') {
        return failure(
            start,
            "@import takes a stylesheet of the App, for example @import \"./other.css\"; Apps have no internet access",
        );
    }
    Ok(match file.starts_with("./") || file.starts_with("../") {
        true => file.to_owned(),
        false => format!("./{file}"),
    })
}

#[derive(Debug, PartialEq)]
pub struct Placed {
    pub name: String,
    pub is_last: bool,
}

pub fn in_order(entries: Vec<String>, imports: impl Fn(&str) -> Vec<String>) -> Vec<Placed> {
    let mut held = BTreeMap::from([(String::new(), entries)]);
    let mut last: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut open = vec![(String::new(), held[""].len())];
    while let Some((name, left)) = open.last_mut() {
        if *left == 0 {
            open.pop();
            continue;
        }
        *left -= 1;
        let child = held[name.as_str()][*left].clone();
        if last.contains_key(&child) {
            continue;
        }
        last.insert(child.clone(), (name.clone(), *left));
        let within = imports(&child);
        open.push((child.clone(), within.len()));
        held.insert(child, within);
    }
    let (mut found, mut seen) = (Vec::new(), BTreeSet::new());
    let mut open = vec![(String::new(), 0, true)];
    while let Some((name, next, is_last)) = open.last_mut() {
        let Some(child) = held[name.as_str()].get(*next) else {
            let (name, _, is_last) = open.pop().unwrap_or_default();
            found.push(Placed { name, is_last });
            continue;
        };
        let (parent, at) = &last[child];
        let is_last = *is_last && parent == name && at == next;
        *next += 1;
        if seen.insert(child) || is_last {
            open.push((child.clone(), 0, is_last));
        }
    }
    found.pop();
    found
}
