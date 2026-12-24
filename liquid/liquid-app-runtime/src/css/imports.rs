use super::tokens::{Failure, Scanner, Token, failure, trimmed};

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
