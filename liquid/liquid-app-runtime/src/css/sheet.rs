use super::paint::{self, ease};
use super::property::{Props, declare, known, longhands, px, unknown};
use super::selector::Selector;
use super::tokens::{Failure, Scanner, Token, failure, print, split, trimmed, words};
use super::value::Context;
use crate::{AppError, MAX_CSS_NESTING, MAX_CSS_RULES, transform::error_at};
use serde_json::{Value as Json, json};
use std::rc::Rc;

#[derive(Debug)]
pub struct Declaration {
    pub id: u32,
    pub name: String,
    pub value: Vec<Token>,
    pub important: bool,
    pub folder: String,
    pub place: String,
}

#[derive(Debug)]
pub struct Rule {
    pub selectors: Vec<Selector>,
    pub declarations: Rc<Vec<Rc<Declaration>>>,
    pub media: Vec<Rc<Media>>,
}

#[derive(Debug)]
pub struct Keyframes {
    pub name: String,
    pub steps: Vec<(f64, Rc<Vec<Rc<Declaration>>>)>,
}

#[derive(Debug, Default)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    pub keyframes: Vec<Keyframes>,
    pub fonts: Vec<Json>,
    pub urls: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct Media(Vec<Vec<(bool, Condition)>>);

#[derive(Debug)]
enum Condition {
    Always(bool),
    Width(char, bool, f64),
    Height(char, bool, f64),
    Dark(bool),
    Reduced(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub width: f64,
    pub height: f64,
    pub dark: bool,
    pub reduced: bool,
}

impl Media {
    pub fn holds(&self, screen: Screen) -> bool {
        self.0.iter().any(|all| {
            all.iter().all(|(wanted, condition)| {
                let compare = |held: f64, how: char, equal: bool, limit: f64| {
                    (equal && held == limit)
                        || (how == '<' && held < limit)
                        || (how == '>' && held > limit)
                };
                let held = match condition {
                    Condition::Always(held) => *held,
                    Condition::Width(how, equal, limit) => {
                        compare(screen.width, *how, *equal, *limit)
                    }
                    Condition::Height(how, equal, limit) => {
                        compare(screen.height, *how, *equal, *limit)
                    }
                    Condition::Dark(dark) => screen.dark == *dark,
                    Condition::Reduced(reduced) => screen.reduced == *reduced,
                };
                held == *wanted
            })
        })
    }
}

pub struct Ids(pub u32);

type Step = (f64, Rc<Vec<Rc<Declaration>>>);

struct Parser<'s> {
    scanner: Scanner<'s>,
    path: &'s str,
    source: &'s str,
    folder: String,
    sheet: Sheet,
    ids: &'s mut Ids,
}

pub fn parse(path: &str, source: &str, ids: &mut Ids) -> Result<Sheet, AppError> {
    let folder = path
        .rsplit_once('/')
        .map_or("", |(folder, _)| folder)
        .to_owned();
    let mut parser = Parser {
        scanner: Scanner::new(source),
        path,
        source,
        folder,
        sheet: Sheet::default(),
        ids,
    };
    parser
        .rules(&[], 0)
        .map_err(|Failure { offset, message }| error_at(path, source, offset, &message))?;
    Ok(parser.sheet)
}

const AT_RULES: &[(&str, &str)] = &[
    (
        "import",
        "import the file from ui.tsx instead: import \"./other.css\"",
    ),
    (
        "supports",
        "write the rules directly; every supported property always works",
    ),
    ("layer", "order the rules in the file instead"),
    (
        "container",
        "use @media (min-width: …), which measures the App's own width",
    ),
    ("property", "animate the property that uses the variable"),
    ("charset", "leave it out"),
    ("page", "leave it out"),
];

impl Parser<'_> {
    fn rules(&mut self, media: &[Rc<Media>], depth: usize) -> Result<(), Failure> {
        loop {
            self.scanner.skip_space()?;
            let start = self.scanner.at;
            match self.scanner.peek() {
                None => return Ok(()),
                Some('}') if depth > 0 => return Ok(()),
                Some('}') => return failure(start, "'}' has no opening bracket"),
                Some('@') => {
                    self.at_rule(media, depth)?;
                    continue;
                }
                Some(_) => {}
            }
            if self.sheet.rules.len() >= MAX_CSS_RULES {
                return failure(
                    start,
                    format!("a stylesheet has at most {MAX_CSS_RULES} rules"),
                );
            }
            let prelude = self.scanner.until(&['{', ';'])?;
            if !self.scanner.eat('{') {
                return failure(start, format!("{} has no {{ }} block", print(&prelude)));
            }
            let selectors =
                Selector::list(trimmed(&prelude)).or_else(|message| failure(start, message))?;
            let declarations = self.block()?;
            self.sheet.rules.push(Rule {
                selectors,
                declarations: Rc::new(declarations),
                media: media.to_vec(),
            });
        }
    }

    fn block(&mut self) -> Result<Vec<Rc<Declaration>>, Failure> {
        let mut found = Vec::new();
        loop {
            self.scanner.skip_space()?;
            while self.scanner.eat(';') {
                self.scanner.skip_space()?;
            }
            let start = self.scanner.at;
            if self.scanner.eat('}') {
                return Ok(found);
            }
            let head = self.scanner.until(&[':', ';', '}', '{'])?;
            let nested = "nested rules are not supported; write the full selector as its own rule";
            let [Token::Ident(name)] = trimmed(&head) else {
                return failure(
                    start,
                    if self.scanner.peek().is_none() {
                        "a rule is not closed with '}'"
                    } else {
                        nested
                    },
                );
            };
            let name = if name.starts_with("--") {
                name.clone()
            } else {
                name.to_ascii_lowercase()
            };
            if !self.scanner.eat(':') {
                return failure(start, format!("{name} has no value; write {name}: value;"));
            }
            let mut value = self.scanner.until(&[';', '}'])?;
            if value
                .iter()
                .any(|token| matches!(token, Token::Group('{', _)))
            {
                return failure(start, nested);
            }
            let bang = value.iter().rposition(|token| *token == Token::Delim('!'));
            let important =
                bang.is_some_and(|at| print(&value[at + 1..]).eq_ignore_ascii_case("important"));
            if let Some(at) = bang.filter(|_| important) {
                value.truncate(at);
            }
            let declaration = self.declaration(name, trimmed(&value).to_vec(), important, start)?;
            found.push(Rc::new(declaration));
        }
    }

    fn declaration(
        &mut self,
        name: String,
        value: Vec<Token>,
        important: bool,
        start: usize,
    ) -> Result<Declaration, Failure> {
        let context = Context {
            folder: self.folder.clone(),
            ..Context::default()
        };
        let place = error_at(self.path, self.source, start, "")
            .message()
            .trim_end_matches(": ")
            .to_owned();
        let urls = &mut self.sheet.urls;
        check(&name, &value, &context, |url| {
            urls.push((url, place.clone()))
        })
        .or_else(|message| failure(start, message))?;
        self.ids.0 += 1;
        let (id, folder) = (self.ids.0, self.folder.clone());
        Ok(Declaration {
            id,
            name,
            value,
            important,
            folder,
            place,
        })
    }

    fn at_rule(&mut self, media: &[Rc<Media>], depth: usize) -> Result<(), Failure> {
        let start = self.scanner.at;
        let prelude = self.scanner.until(&['{', ';'])?;
        let Some(Token::At(name)) = prelude.first() else {
            return failure(start, "'@' needs a name");
        };
        let rest = trimmed(&prelude[1..]);
        if let Some((_, hint)) = AT_RULES.iter().find(|(known, _)| known == name) {
            return failure(start, format!("@{name} is not supported; {hint}"));
        }
        if !self.scanner.eat('{') {
            return failure(start, format!("@{name} has no {{ }} block"));
        }
        match name.as_str() {
            "media" => {
                if depth >= MAX_CSS_NESTING {
                    return failure(start, format!("CSS nests deeper than {MAX_CSS_NESTING}"));
                }
                let query = query(rest).or_else(|message| failure(start, message))?;
                let mut inner = media.to_vec();
                inner.push(Rc::new(query));
                self.rules(&inner, depth + 1)?;
            }
            "keyframes" | "-webkit-keyframes" => {
                let ([Token::Ident(name)] | [Token::Text(name)]) = rest else {
                    return failure(start, "@keyframes needs a name");
                };
                let steps = self.steps()?;
                self.sheet.keyframes.push(Keyframes {
                    name: name.clone(),
                    steps,
                });
            }
            "font-face" => return self.font(start),
            other => {
                return failure(
                    start,
                    format!("@{other} is not supported; use @media, @keyframes or @font-face"),
                );
            }
        }
        if self.scanner.eat('}') {
            Ok(())
        } else {
            failure(start, "a block is not closed with '}'")
        }
    }

    fn steps(&mut self) -> Result<Vec<Step>, Failure> {
        let mut steps = Vec::new();
        loop {
            self.scanner.skip_space()?;
            let start = self.scanner.at;
            if matches!(self.scanner.peek(), None | Some('}')) {
                steps.sort_by(|a: &(f64, _), b| a.0.total_cmp(&b.0));
                return Ok(steps);
            }
            let prelude = self.scanner.until(&['{'])?;
            self.scanner.eat('{');
            let declarations = Rc::new(self.block()?);
            for part in split(&prelude, &Token::Comma) {
                let at = match part {
                    [Token::Ident(from)] if from == "from" => 0.0,
                    [Token::Ident(to)] if to == "to" => 1.0,
                    [Token::Percent(share)] if (0.0..=100.0).contains(share) => share / 100.0,
                    _ => return failure(start, "a keyframe is from, to or a percentage"),
                };
                steps.push((at, declarations.clone()));
            }
        }
    }

    fn font(&mut self, start: usize) -> Result<(), Failure> {
        let (mut family, mut file, mut weight, mut style) =
            (None, None, json!(null), json!("normal"));
        loop {
            self.scanner.skip_space()?;
            while self.scanner.eat(';') {
                self.scanner.skip_space()?;
            }
            if self.scanner.eat('}') {
                break;
            }
            let at = self.scanner.at;
            let head = print(&self.scanner.until(&[':', '}'])?);
            if !self.scanner.eat(':') {
                return failure(at, "@font-face is not closed");
            }
            let value = self.scanner.until(&[';', '}'])?;
            let value = trimmed(&value);
            match head.as_str() {
                "font-family" => {
                    family = Some(match value {
                        [Token::Text(name)] => name.clone(),
                        value => print(value),
                    })
                }
                "src" => {
                    let context = Context {
                        folder: self.folder.clone(),
                        ..Context::default()
                    };
                    let url = words(value).into_iter().find_map(|token| match token {
                        Token::Url(url) => Some(url.clone()),
                        _ => None,
                    });
                    let Some(url) = url else {
                        return failure(
                            at,
                            "src needs url(\"./font.ttf\"); fonts installed on this computer need no @font-face",
                        );
                    };
                    let path =
                        paint::asset(&url, &context).or_else(|message| failure(at, message))?;
                    if ![".ttf", ".otf"]
                        .iter()
                        .any(|end| path.to_ascii_lowercase().ends_with(end))
                    {
                        return failure(
                            at,
                            format!(
                                "{path}: fonts are .ttf or .otf files; convert .woff and .woff2 first"
                            ),
                        );
                    }
                    let place = error_at(self.path, self.source, at, "")
                        .message()
                        .trim_end_matches(": ")
                        .to_owned();
                    self.sheet.urls.push((path.clone(), place));
                    file = Some(path);
                }
                "font-weight" => weight = json!(print(value)),
                "font-style" => style = json!(print(value)),
                "font-display" | "unicode-range" => {}
                other => {
                    return failure(
                        at,
                        format!(
                            "{other} is not supported in @font-face; use font-family, src, font-weight and font-style"
                        ),
                    );
                }
            }
        }
        let (Some(family), Some(file)) = (family, file) else {
            return failure(start, "@font-face needs font-family and src");
        };
        self.sheet
            .fonts
            .push(json!({"family": family, "file": file, "weight": weight, "style": style}));
        Ok(())
    }
}

pub fn uses_variable(tokens: &[Token]) -> bool {
    tokens.iter().any(|token| match token {
        Token::Function(name, args) => name == "var" || uses_variable(args),
        Token::Group(_, inner) => uses_variable(inner),
        _ => false,
    })
}

pub fn is_wide(value: &[Token]) -> Option<&str> {
    match value {
        [Token::Ident(word)]
            if matches!(word.as_str(), "inherit" | "initial" | "unset" | "revert") =>
        {
            Some(word)
        }
        _ => None,
    }
}

pub fn check(
    name: &str,
    value: &[Token],
    context: &Context,
    mut url: impl FnMut(String),
) -> Result<(), String> {
    if name.starts_with("--") {
        return Ok(());
    }
    if uses_variable(value) || is_wide(value).is_some() {
        return match longhands(name).or_else(|| known(name).map(|name| vec![name])) {
            Some(_) => Ok(()),
            None if name.starts_with("margin-")
                || name.starts_with("padding-")
                || name.starts_with("inset-") =>
            {
                Ok(())
            }
            None => Err(unknown(name)),
        };
    }
    let mut props = Props::new();
    declare(name, value, context, &mut props)?;
    for (_, json) in props {
        for layer in json.as_array().into_iter().flatten().chain([&json]) {
            if let Some(path) = layer.get("url").and_then(Json::as_str) {
                url(path.to_owned());
            }
        }
    }
    Ok(())
}

fn query(tokens: &[Token]) -> Result<Media, String> {
    let context = Context::default();
    let alternatives = split(tokens, &Token::Comma).into_iter().flat_map(|part| {
        let or = Token::Ident("or".into());
        split(part, &or)
    });
    let mut all = Vec::new();
    for part in alternatives {
        let (mut conditions, mut wanted) = (Vec::new(), true);
        for word in words(part) {
            match word {
                Token::Ident(not) if not == "not" => wanted = false,
                Token::Ident(word) if word == "and" || word == "only" => {}
                Token::Ident(word) if word == "screen" || word == "all" => {
                    conditions.push((
                        std::mem::replace(&mut wanted, true),
                        Condition::Always(true),
                    ));
                }
                Token::Ident(word) if word == "print" => {
                    conditions.push((
                        std::mem::replace(&mut wanted, true),
                        Condition::Always(false),
                    ));
                }
                Token::Group('(', inner) => {
                    let wanted = std::mem::replace(&mut wanted, true);
                    for condition in condition(inner, &context)? {
                        conditions.push((wanted, condition));
                    }
                }
                other => return Err(format!("@media cannot read {other}; {MEDIA}")),
            }
        }
        all.push(conditions);
    }
    Ok(Media(all))
}

const MEDIA: &str = "use (min-width: …), (max-width: …), (width >= …), (prefers-color-scheme: dark) or (prefers-reduced-motion: reduce)";

fn condition(inner: &[Token], context: &Context) -> Result<Vec<Condition>, String> {
    let parts = words(inner);
    if let [Token::Ident(name), Token::Colon, value] = parts.as_slice() {
        let word = value.to_string();
        let size = || px(std::slice::from_ref(*value), context);
        return Ok(vec![match (name.as_str(), word.as_str()) {
            ("min-width", _) => Condition::Width('>', true, size()?),
            ("max-width", _) => Condition::Width('<', true, size()?),
            ("min-height", _) => Condition::Height('>', true, size()?),
            ("max-height", _) => Condition::Height('<', true, size()?),
            ("prefers-color-scheme", "dark") => Condition::Dark(true),
            ("prefers-color-scheme", "light") => Condition::Dark(false),
            ("prefers-reduced-motion", "reduce") => Condition::Reduced(true),
            ("prefers-reduced-motion", "no-preference") => Condition::Reduced(false),
            ("hover" | "any-hover", "hover") | ("pointer" | "any-pointer", "fine") => {
                Condition::Always(true)
            }
            ("hover" | "any-hover", "none") | ("pointer" | "any-pointer", "coarse") => {
                Condition::Always(false)
            }
            _ => return Err(format!("@media ({name}: {word}) is not supported; {MEDIA}")),
        }]);
    }
    let mut sides: Vec<Vec<Token>> = vec![Vec::new()];
    let mut signs: Vec<(char, bool)> = Vec::new();
    for word in parts {
        match (word, signs.last_mut()) {
            (Token::Delim(sign @ ('<' | '>')), _) => {
                signs.push((*sign, false));
                sides.push(Vec::new());
            }
            (Token::Delim('='), Some(last)) if sides.last().is_some_and(Vec::is_empty) => {
                last.1 = true
            }
            (word, _) => {
                if let Some(side) = sides.last_mut() {
                    side.push(word.clone());
                }
            }
        }
    }
    let bad = || format!("@media ({}) is not supported; {MEDIA}", print(inner));
    let name = |side: &[Token]| match side {
        [Token::Ident(name)] if name == "width" || name == "height" => Some(name.clone()),
        _ => None,
    };
    let make = |name: &str, how: char, equal: bool, limit: f64| match name {
        "width" => Condition::Width(how, equal, limit),
        _ => Condition::Height(how, equal, limit),
    };
    let flip = |how: char| if how == '<' { '>' } else { '<' };
    match (sides.as_slice(), signs.as_slice()) {
        ([left, right], [(how, equal)]) => match (name(left), name(right)) {
            (Some(name), None) => Ok(vec![make(&name, *how, *equal, px(right, context)?)]),
            (None, Some(name)) => Ok(vec![make(&name, flip(*how), *equal, px(left, context)?)]),
            _ => Err(bad()),
        },
        ([low, middle, high], [(first, a), (second, b)]) if first == second => {
            let name = name(middle).ok_or_else(bad)?;
            Ok(vec![
                make(&name, flip(*first), *a, px(low, context)?),
                make(&name, *second, *b, px(high, context)?),
            ])
        }
        _ => Err(bad()),
    }
}

pub fn step_ease(declarations: &[Rc<Declaration>]) -> Option<Json> {
    let found = declarations
        .iter()
        .find(|held| held.name == "animation-timing-function")?;
    ease(&found.value, &Context::default()).ok()
}
