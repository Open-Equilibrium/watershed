use super::smil::{self, Moves};
use crate::MAX_VIEW_NODES;
use serde_json::{Map, Value as Json, json};

pub const ELEMENTS: &[&str] = &[
    "svg",
    "g",
    "symbol",
    "use",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "text",
    "tspan",
    "textPath",
    "title",
    "desc",
    "defs",
    "clipPath",
    "mask",
    "linearGradient",
    "radialGradient",
    "stop",
    "marker",
    "pattern",
    "filter",
    "feGaussianBlur",
    "feOffset",
    "feDropShadow",
    "feFlood",
    "feMerge",
    "feMergeNode",
    "feComposite",
    "feBlend",
    "feColorMatrix",
    "feMorphology",
    "feComponentTransfer",
    "feFuncR",
    "feFuncG",
    "feFuncB",
    "feFuncA",
];
pub const WORDED: &[&str] = &["text", "tspan", "textPath"];
const SKIPPED: &[&str] = &["title", "desc", "metadata"];

pub fn parse(source: &str) -> Result<(Json, String), String> {
    let mut reader = Reader {
        source,
        at: 0,
        nodes: 0,
        rules: String::new(),
        moves: Vec::new(),
        moving: 0,
    };
    loop {
        reader.space();
        let rest = reader.rest();
        let end = match rest {
            _ if rest.starts_with("<?") => "?>",
            _ if rest.starts_with("<!--") => "-->",
            _ if rest.starts_with("<!DOCTYPE") => ">",
            _ => break,
        };
        reader.past(end)?;
    }
    let mut root = reader.element(0)?.ok_or("it has no <svg> element")?;
    if root["type"] != "svg" {
        return Err("it has no <svg> element".into());
    }
    for Moves {
        animation, target, ..
    } in &reader.moves
    {
        if !smil::moved(&mut root, target.as_deref(), animation) {
            let id = target.as_deref().unwrap_or_default();
            return Err(format!("it moves #{id}, which it does not have"));
        }
    }
    Ok((root, reader.rules))
}

struct Reader<'s> {
    source: &'s str,
    at: usize,
    nodes: usize,
    rules: String,
    moves: Vec<Moves>,
    moving: usize,
}

impl<'s> Reader<'s> {
    fn rest(&self) -> &'s str {
        &self.source[self.at..]
    }

    fn space(&mut self) {
        self.at += self.rest().len() - self.rest().trim_start().len();
    }

    fn line(&self) -> usize {
        self.source[..self.at].matches('\n').count() + 1
    }

    fn fail<T>(&self, message: impl std::fmt::Display) -> Result<T, String> {
        Err(format!("line {}: {message}", self.line()))
    }

    fn level(&mut self) {
        let missing = (self.line() - 1).saturating_sub(self.rules.matches('\n').count());
        self.rules.extend(std::iter::repeat_n('\n', missing));
    }

    fn moves(&mut self, kind: &str, props: &Map<String, Json>) -> Result<(), String> {
        self.moving += 1;
        let made = smil::moves(kind, props, &format!("svg-moves-{}", self.moving));
        let made = made.or_else(|problem| self.fail(problem))?;
        self.level();
        self.rules += &made.rule;
        self.moves.push(made);
        Ok(())
    }

    fn look(&mut self) -> Result<(), String> {
        self.level();
        loop {
            let rest = self.rest();
            let end = rest.find('<').unwrap_or(rest.len());
            self.rules += &entities(&rest[..end]);
            self.at += end;
            if self.rest().starts_with("<![CDATA[") {
                self.at += "<![CDATA[".len();
                let plain = self.past("]]>")?;
                self.rules += plain;
            } else if self.rest().starts_with("<!--") {
                self.past("-->")?;
            } else if self.rest().starts_with("</style") {
                self.past(">")?;
                return Ok(());
            } else {
                return self.fail("<style> is not closed, or holds an element");
            }
        }
    }

    fn past(&mut self, end: &str) -> Result<&'s str, String> {
        match self.rest().find(end) {
            Some(length) => {
                let text = &self.rest()[..length];
                self.at += length + end.len();
                Ok(text)
            }
            None => self.fail(format!("{end} is missing")),
        }
    }

    fn name(&mut self) -> &'s str {
        let rest = self.rest();
        let length =
            rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')));
        let name = &rest[..length.unwrap_or(rest.len())];
        self.at += name.len();
        name
    }

    fn element(&mut self, depth: usize) -> Result<Option<Json>, String> {
        self.nodes += 1;
        if depth > 32 || self.nodes > MAX_VIEW_NODES {
            return self.fail("the drawing is too large");
        }
        if !self.rest().starts_with('<') {
            return self.fail("an element is expected");
        }
        self.at += 1;
        let start = self.at;
        let kind = self.name();
        let looks = kind == "style";
        let moves = smil::ELEMENTS.contains(&kind);
        let first = self.moves.len();
        let skipped = looks || moves || SKIPPED.contains(&kind) || kind.contains(':');
        if !skipped && !ELEMENTS.contains(&kind) {
            self.at = start;
            return self.fail(format!(
                "<{kind}> is not supported in SVG files; use {}",
                [ELEMENTS, smil::ELEMENTS].concat().join(", ")
            ));
        }
        let mut props = Map::new();
        loop {
            self.space();
            if self.rest().starts_with("/>") {
                self.at += 2;
                refused(kind, &props).map_or(Ok(()), |problem| self.fail(problem))?;
                if moves {
                    self.moves(kind, &props)?;
                }
                return Ok(
                    (!skipped).then(|| json!({"type": kind, "props": props, "children": []}))
                );
            }
            if self.rest().starts_with('>') {
                self.at += 1;
                break;
            }
            let name = self.name();
            self.space();
            if name.is_empty() || !self.rest().starts_with('=') {
                return self.fail("an attribute is not readable");
            }
            self.at += 1;
            self.space();
            let quote = match self.rest().chars().next() {
                Some('"') => "\"",
                Some('\'') => "'",
                _ => return self.fail(format!("the value of {name} needs quotes")),
            };
            self.at += 1;
            let value = entities(self.past(quote)?);
            if name == "style" {
                let style: Map<String, Json> = value
                    .split(';')
                    .filter_map(|entry| entry.split_once(':'))
                    .map(|(name, value)| (name.trim().to_owned(), json!(value.trim())))
                    .collect();
                props.insert(name.into(), Json::Object(style));
            } else if name == "class" {
                props.insert("className".into(), json!(value));
            } else if name == "xlink:href" {
                props.insert("href".into(), json!(value));
            } else if !name.contains(':') && name != "xmlns" && name != "version" {
                props.insert(camel(name), json!(value));
            }
        }
        refused(kind, &props).map_or(Ok(()), |problem| self.fail(problem))?;
        if looks {
            return self.look().map(|()| None);
        }
        if moves {
            self.moves(kind, &props)?;
        }
        let inner = self.moves.len();
        let mut children = Vec::new();
        let own = |moves: &mut Moves| moves.target.is_none();
        loop {
            let text = match self.rest().find('<') {
                Some(length) => &self.rest()[..length],
                None => return self.fail(format!("<{kind}> is not closed")),
            };
            self.at += text.len();
            if WORDED.contains(&kind) && !text.is_empty() {
                children.push(json!(entities(text)));
            }
            if self.rest().starts_with("<!--") {
                self.past("-->")?;
            } else if self.rest().starts_with("</") {
                self.past(">")?;
                if skipped {
                    self.moves.extract_if(inner.., own).for_each(drop);
                    return Ok(None);
                }
                let mut made = json!({"type": kind, "props": props, "children": children});
                for Moves { animation, .. } in self.moves.extract_if(first.., own) {
                    smil::moved(&mut made, None, &animation);
                }
                return Ok(Some(made));
            } else {
                children.extend(self.element(depth + 1)?);
            }
        }
    }
}

fn refused(kind: &str, props: &Map<String, Json>) -> Option<&'static str> {
    let arithmetic = props.get("operator").and_then(Json::as_str) == Some("arithmetic");
    let outside = |link: &Json| !link.as_str().is_some_and(|link| link.starts_with('#'));
    if props.get("href").is_some_and(outside) {
        return Some("href names an element of the same file, for example #icon");
    }
    (kind == "feComposite" && arithmetic)
        .then_some("operator=\"arithmetic\" is not supported; use operator=\"out\"")
}

fn entities(text: &str) -> String {
    let mut parts = text.split('&');
    let mut read = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let found = part.split_once(';');
        let found = found.and_then(|(name, rest)| Some((letter(name)?, rest)));
        let (letter, rest) = found.unwrap_or(('&', part));
        read.push(letter);
        read += rest;
    }
    read
}

fn letter(name: &str) -> Option<char> {
    Some(match name {
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "amp" => '&',
        name => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok().filter(|code| *code > 0)?)?
        }
    })
}

pub fn camel(name: &str) -> String {
    let mut made = String::new();
    let mut raise = false;
    for c in name.chars() {
        match c {
            '-' => raise = true,
            c if raise => {
                made.push(c.to_ascii_uppercase());
                raise = false;
            }
            c => made.push(c),
        }
    }
    made
}
