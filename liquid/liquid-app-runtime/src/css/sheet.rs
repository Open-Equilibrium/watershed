use super::assets::{self, Drawings};
use super::condition::Condition;
use super::container::Container;
use super::imports::imports;
use super::layers::Layers;
use super::media::{self, Media};
use super::open::{Defined, Terms};
use super::places::Places;
use super::property::{Props, declare, ease, is_invalid, longhands, unknown};
use super::registered::Registered;
use super::selector::{Group, Selector, Selectors};
use super::tokens::{Failure, Scanner, Token, cost, failure, print, split, trimmed, words};
use super::value::Context;
use super::variables::uses_variable;
use crate::transform::error_at;
use crate::{AppError, MAX_CSS_NESTING, MAX_CSS_NOTES, MAX_CSS_RULES, MAX_KEYFRAME_STEPS};
use serde_json::Value as Json;
use std::rc::Rc;

#[derive(Debug)]
pub struct Declaration {
    pub id: u32,
    pub name: String,
    pub value: Vec<Token>,
    pub important: bool,
    pub folder: String,
    pub place: String,
    pub cost: usize,
}

pub type Declarations = Rc<Vec<Rc<Declaration>>>;

#[derive(Debug)]
pub enum Gate {
    Media(Media),
    Container(Container),
}

#[derive(Debug)]
pub struct Rule {
    pub selectors: Selectors,
    pub declarations: Declarations,
    pub terms: Terms,
}

impl Rule {
    pub fn place(&self) -> String {
        let first = self.declarations.first();
        first.map(|held| held.place.clone()).unwrap_or_default()
    }
}

#[derive(Debug)]
pub struct Keyframes {
    pub name: String,
    pub steps: Vec<(f64, Declarations)>,
    pub terms: Terms,
}

#[derive(Debug, Default)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    pub gated: Option<String>,
    pub defined: Defined,
    pub urls: Vec<(String, String)>,
    pub drawings: Drawings,
    pub notes: Vec<String>,
}

#[derive(Default)]
pub struct Ids {
    last: u32,
    rules: usize,
    pub layers: Layers,
}

#[derive(Clone, Default)]
struct Scope {
    terms: Terms,
    parent: Option<Selectors>,
    depth: usize,
    dead: bool,
}

pub(super) struct Parser<'s> {
    pub(super) scanner: Scanner<'s>,
    path: &'s str,
    imported: usize,
    places: Places<'s>,
    pub(super) folder: String,
    pub(super) sheet: Sheet,
    ids: &'s mut Ids,
}

pub fn parse(path: &str, source: &str, ids: &mut Ids) -> Result<Sheet, AppError> {
    let folder = path
        .rsplit_once('/')
        .map_or("", |(folder, _)| folder)
        .to_owned();
    let imported = imports(source)
        .map_err(|Failure { offset, message }| error_at(path, source, offset, &message))?;
    let mut parser = Parser {
        scanner: Scanner::new(source),
        path,
        imported: imported.end,
        places: Places::new(path, source),
        folder,
        sheet: Sheet::default(),
        ids,
    };
    parser
        .body(&Scope::default())
        .map_err(|Failure { offset, message }| error_at(path, source, offset, &message))?;
    Ok(parser.sheet)
}

pub fn name_layers(path: &str, source: &str, ids: &mut Ids) -> Result<(), AppError> {
    let before = (ids.last, ids.rules);
    parse(path, source, ids)?;
    (ids.last, ids.rules) = before;
    Ok(())
}

pub const AGENT_PATH: &str = "liquid.css";

const AT_RULES: &[(&str, &str)] = &[
    ("scope", "nest the rules in the selector of the scope"),
    ("starting-style", "use @keyframes for the first appearance"),
    ("namespace", "leave it out"),
    (
        "counter-style",
        "write the marker with ::before and content",
    ),
    (
        "position-try",
        "place the element with top, right, bottom or left",
    ),
    ("font-feature-values", "use font-feature-settings"),
    ("font-palette-values", "leave it out"),
    ("function", "use calc() and custom properties"),
];
const BARS: &str = "a scrollbar of an App lies over the content and takes no room; of ::-webkit-scrollbar only display: none and the background of -thumb show, better written as scrollbar-width and scrollbar-color";
const PAGED: [&str; 2] = ["page", "view-transition"];
const FOREIGN: [&str; 4] = ["-moz-", "-ms-", "-o-", "-khtml-"];

fn is_foreign(token: &Token) -> bool {
    match token {
        Token::Ident(name) => FOREIGN.iter().any(|vendor| name.starts_with(vendor)),
        Token::Function(name, inner) => {
            FOREIGN.iter().any(|vendor| name.starts_with(vendor)) || inner.iter().any(is_foreign)
        }
        Token::Group(_, inner) => inner.iter().any(is_foreign),
        _ => false,
    }
}

fn is_own(token: &Token) -> bool {
    match token {
        Token::Ident(name) => name.starts_with("-liquid-"),
        Token::Function(_, inner) => inner.iter().any(is_own),
        _ => false,
    }
}

impl Parser<'_> {
    pub(super) fn place(&self, offset: usize) -> String {
        self.places.of(offset)
    }

    fn body(&mut self, scope: &Scope) -> Result<Vec<Rc<Declaration>>, Failure> {
        let mut found = Vec::new();
        loop {
            self.scanner.skip_space()?;
            while scope.parent.is_some() && self.scanner.eat(';') {
                self.scanner.skip_space()?;
            }
            let start = self.scanner.at;
            match self.scanner.peek() {
                None => return Ok(found),
                Some('}') if scope.depth > 0 => return Ok(found),
                Some('}') => return failure(start, "'}' has no opening bracket"),
                Some('@') => {
                    self.at_rule(scope)?;
                    continue;
                }
                Some(_) => {}
            }
            let head = self.scanner.until(&['{', ';', '}'])?;
            let custom = matches!(head.first(), Some(Token::Ident(name)) if name.starts_with("--"));
            if scope.parent.is_some() && (custom || self.scanner.peek() != Some('{')) {
                self.scanner.at = start;
                found.extend(self.declared(scope.dead)?);
            } else {
                self.rule(scope, &head, start)?;
            }
        }
    }

    fn rule(&mut self, scope: &Scope, prelude: &[Token], start: usize) -> Result<(), Failure> {
        if !self.scanner.eat('{') {
            return failure(start, format!("{} has no {{ }} block", print(prelude)));
        }
        if self.path != AGENT_PATH && prelude.iter().any(is_own) {
            return failure(start, "names that begin with -liquid- belong to Liquid");
        }
        let mut inner = self.deeper(scope, start)?;
        inner.dead |= prelude.iter().any(is_foreign);
        let parent = scope.parent.as_ref();
        inner.parent = Some(Group::of(match Selector::list(trimmed(prelude), parent) {
            Ok(selectors) => selectors,
            Err(_) if inner.dead => Vec::new(),
            Err(message) => return failure(start, message),
        }));
        let mut declarations = self.body(&inner)?;
        self.close(start)?;
        self.scrollbar(&mut inner, &mut declarations, start)?;
        self.add(&inner, declarations, start)
    }

    fn scrollbar(
        &mut self,
        scope: &mut Scope,
        declarations: &mut Vec<Rc<Declaration>>,
        start: usize,
    ) -> Result<(), Failure> {
        let selectors = scope.parent.clone().unwrap_or_default();
        let (hosts, parts): (Vec<Selector>, Vec<Option<&str>>) =
            selectors.all.iter().filter_map(Selector::scroller).unzip();
        if hosts.is_empty() || declarations.is_empty() {
            return Ok(());
        }
        if hosts.len() < selectors.all.len() {
            return failure(start, "write ::-webkit-scrollbar in a rule of its own");
        }
        let last = |names: &[&str]| {
            let held = declarations
                .iter()
                .filter(|held| names.contains(&held.name.as_str()));
            held.max_by_key(|held| (held.important, held.id))
        };
        let gone = |name: &str, how: &[&str]| {
            last(&[name]).filter(|held| how.contains(&print(&held.value).as_str()))
        };
        let hidden = gone("display", &["none"])
            .or_else(|| gone("width", &["0", "0px"]))
            .or_else(|| gone("height", &["0", "0px"]));
        let all = |part: &str| parts.iter().all(|found| *found == Some(part));
        let none = vec![Token::Ident("none".into())];
        let clear = [Token::Space, Token::Ident("transparent".into())];
        let fill = last(&["background", "background-color"])
            .map(|held| (held.important, [&held.value, &clear[..]].concat()));
        let fill = fill.filter(|(_, both)| {
            check("scrollbar-color", both, &Context::default(), |_| {}).is_ok()
        });
        let shown = match (fill, hidden) {
            (_, Some(held)) if all("") => Some(("scrollbar-width", (held.important, none))),
            (fill, _) => {
                self.note(start, BARS);
                fill.filter(|_| all("-thumb"))
                    .map(|fill| ("scrollbar-color", fill))
            }
        };
        let shown = shown.map(|(name, (important, value))| {
            self.declaration(name.into(), value, important, start)
        });
        *declarations = shown.transpose()?.into_iter().map(Rc::new).collect();
        scope.parent = Some(Group::of(hosts));
        Ok(())
    }

    fn add(
        &mut self,
        scope: &Scope,
        declarations: Vec<Rc<Declaration>>,
        start: usize,
    ) -> Result<(), Failure> {
        self.ids.rules += 1;
        if self.ids.rules > MAX_CSS_RULES {
            return failure(
                start,
                format!("the stylesheets have at most {MAX_CSS_RULES} rules"),
            );
        }
        if let (Some(selectors), false) = (&scope.parent, declarations.is_empty()) {
            self.sheet.rules.push(Rule {
                selectors: selectors.clone(),
                declarations: Rc::new(declarations),
                terms: scope.terms.clone(),
            });
        }
        Ok(())
    }

    fn deeper(&self, scope: &Scope, start: usize) -> Result<Scope, Failure> {
        if scope.depth >= MAX_CSS_NESTING {
            return failure(start, format!("CSS nests deeper than {MAX_CSS_NESTING}"));
        }
        Ok(Scope {
            depth: scope.depth + 1,
            ..scope.clone()
        })
    }

    fn close(&mut self, start: usize) -> Result<(), Failure> {
        match self.scanner.eat('}') {
            true => Ok(()),
            false => failure(start, "a block is not closed with '}'"),
        }
    }

    fn block(&mut self) -> Result<Vec<Rc<Declaration>>, Failure> {
        let mut found = Vec::new();
        loop {
            self.scanner.skip_space()?;
            while self.scanner.eat(';') {
                self.scanner.skip_space()?;
            }
            if self.scanner.eat('}') {
                return Ok(found);
            }
            found.extend(self.declared(false)?);
        }
    }

    fn declared(&mut self, dead: bool) -> Result<Option<Rc<Declaration>>, Failure> {
        let start = self.scanner.at;
        let head = self.scanner.until(&[':', ';', '}', '{'])?;
        let [Token::Ident(name)] = trimmed(&head) else {
            if self.scanner.peek().is_none() {
                return failure(start, "a rule is not closed with '}'");
            }
            self.scanner.until(&[';', '}'])?;
            if !dead {
                self.skip(start, &format!("{} is not a property", print(&head)));
            }
            return Ok(None);
        };
        let name = if name.starts_with("--") {
            name.clone()
        } else {
            name.to_ascii_lowercase()
        };
        if !self.scanner.eat(':') {
            self.scanner.until(&[';', '}'])?;
            if !dead {
                self.skip(start, &format!("{name} has no value; write {name}: value;"));
            }
            return Ok(None);
        }
        let mut value = self.scanner.until(&[';', '}'])?;
        let bang = value.iter().rposition(|token| *token == Token::Delim('!'));
        let important =
            bang.is_some_and(|at| print(&value[at + 1..]).eq_ignore_ascii_case("important"));
        if let Some(at) = bang.filter(|_| important) {
            value.truncate(at);
        }
        let named = matches!(name.as_str(), "font-family" | "animation-name");
        let foreign = is_foreign(&Token::Ident(name.clone()))
            || (!named && !name.starts_with("--") && value.iter().any(is_foreign));
        if dead || foreign || is_void(&name, &value) {
            return Ok(None);
        }
        if let Some(problem) = self.invalid(&name, &value) {
            self.skip(start, &problem);
            return Ok(None);
        }
        let declaration = self.declaration(name, trimmed(&value).to_vec(), important, start)?;
        Ok(Some(Rc::new(declaration)))
    }

    fn invalid(&self, name: &str, value: &[Token]) -> Option<String> {
        (self.path != AGENT_PATH).then(|| problem(name, value))?
    }

    fn skip(&mut self, start: usize, problem: &str) {
        self.note(start, &skipped(problem));
    }

    fn note(&mut self, start: usize, note: &str) {
        if self.sheet.notes.len() < MAX_CSS_NOTES {
            let place = self.place(start);
            self.sheet.notes.push(format!("{place}: {note}"));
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
        let place = self.place(start);
        let urls = &mut self.sheet.urls;
        if self.path != AGENT_PATH || !aligns_heading(&value) {
            check(&name, &value, &context, |url| {
                urls.push((url, place.clone()))
            })
            .or_else(|message| failure(start, message))?;
        }
        assets::collect(&name, &value, &place, &mut self.sheet.drawings);
        self.ids.last += 1;
        let (id, folder) = (self.ids.last, self.folder.clone());
        Ok(Declaration {
            cost: cost(&value),
            id,
            name,
            value,
            important,
            folder,
            place,
        })
    }

    fn at_rule(&mut self, scope: &Scope) -> Result<(), Failure> {
        let start = self.scanner.at;
        let prelude = self.scanner.until(&['{', ';', '}'])?;
        let Some(Token::At(name)) = prelude.first() else {
            return failure(start, "'@' needs a name");
        };
        let rest = trimmed(&prelude[1..]);
        if name == "charset" && self.scanner.eat(';') {
            return Ok(());
        }
        if name == "layer" && self.scanner.eat(';') {
            for part in split(rest, &Token::Comma)
                .into_iter()
                .filter(|_| !scope.dead)
            {
                let layer = self.ids.layers.named(&scope.terms, part);
                layer.or_else(|message| failure(start, message))?;
            }
            return Ok(());
        }
        if name == "import" && self.path.ends_with(".css") {
            if start >= self.imported {
                self.skip(start, "@import stands after a rule");
            }
            return self.skipped(start);
        }
        if scope.dead || PAGED.contains(&name.as_str()) || is_foreign(&Token::Ident(name.clone())) {
            return self.skipped(start);
        }
        if let Some((_, hint)) = AT_RULES.iter().find(|(known, _)| known == name) {
            return failure(start, format!("@{name} is not supported; {hint}"));
        }
        if !self.scanner.eat('{') {
            return failure(start, format!("@{name} has no {{ }} block"));
        }
        let mut inner = self.deeper(scope, start)?;
        if matches!(name.as_str(), "media" | "container") && self.sheet.gated.is_none() {
            self.sheet.gated = Some(self.place(start));
        }
        match name.as_str() {
            "media" => {
                let query = media::query(rest).or_else(|message| failure(start, message))?;
                inner.terms.gates.push(Rc::new(Gate::Media(query)));
            }
            "container" => {
                let query = Container::read(rest).or_else(|message| failure(start, message))?;
                inner.terms.gates.push(Rc::new(Gate::Container(query)));
            }
            "supports" => {
                inner.dead |= !supports(rest).or_else(|message| failure(start, message))?
            }
            "layer" => {
                inner.terms.layer = self
                    .ids
                    .layers
                    .named(&scope.terms, rest)
                    .or_else(|message| failure(start, message))?
            }
            "keyframes" | "-webkit-keyframes" => {
                let ([Token::Ident(name)] | [Token::Text(name)]) = rest else {
                    return failure(start, "@keyframes needs a name");
                };
                let steps = self.steps()?;
                self.sheet.defined.keyframes.push(Keyframes {
                    name: name.clone(),
                    steps,
                    terms: scope.terms.clone(),
                });
                self.close(start)?;
                return Ok(());
            }
            "font-face" => return self.font_face(start, &scope.terms),
            "property" => return self.property(rest, start, &scope.terms),
            other => {
                return failure(
                    start,
                    format!("@{other} is not supported; use @media, @keyframes or @font-face"),
                );
            }
        }
        let declarations = self.body(&inner)?;
        self.close(start)?;
        if inner.parent.is_none() {
            return Ok(());
        }
        self.add(&inner, declarations, start)
    }

    fn skipped(&mut self, start: usize) -> Result<(), Failure> {
        if self.scanner.eat(';') || self.scanner.peek() != Some('{') {
            return Ok(());
        }
        self.scanner.eat('{');
        self.scanner.until(&['}'])?;
        self.close(start)
    }

    fn property(&mut self, name: &[Token], start: usize, terms: &Terms) -> Result<(), Failure> {
        let [Token::Ident(name)] = name else {
            return failure(start, "@property needs a name such as --angle");
        };
        let mut made = Registered::default();
        loop {
            self.scanner.skip_space()?;
            while self.scanner.eat(';') {
                self.scanner.skip_space()?;
            }
            if self.scanner.eat('}') {
                break;
            }
            let at = self.scanner.at;
            let head = print(&self.scanner.until(&[':', ';', '}'])?);
            if !self.scanner.eat(':') {
                return failure(at, "@property is not closed");
            }
            let value = self.scanner.until(&[';', '}'])?;
            let place = self.place(at);
            assets::collect(name, &value, &place, &mut self.sheet.drawings);
            made.describe(&head, trimmed(&value))
                .or_else(|message| failure(at, message))?;
        }
        made.check().or_else(|message| failure(start, message))?;
        let known = (name.clone(), made, terms.clone());
        self.sheet.defined.registered.push(known);
        Ok(())
    }

    fn steps(&mut self) -> Result<Vec<(f64, Declarations)>, Failure> {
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
                if steps.len() > MAX_KEYFRAME_STEPS {
                    return failure(
                        start,
                        format!("@keyframes has at most {MAX_KEYFRAME_STEPS} steps"),
                    );
                }
            }
        }
    }
}

pub fn supports(tokens: &[Token]) -> Result<bool, String> {
    const FORMATS: &str = "collection opentype truetype woff woff2 variations features-opentype color-colrv0 color-colrv1 color-svg color-sbix color-cbdt palettes incremental";
    let leaf = |token: &Token| -> Result<Condition<()>, String> {
        Ok(Condition::Always(match token {
            Token::Group('(', inner) => match words(inner).as_slice() {
                [Token::Ident(name), Token::Colon, _, ..] => {
                    let at = inner.iter().position(|token| *token == Token::Colon);
                    let value = trimmed(&inner[at.unwrap_or(0) + 1..]);
                    let name = name.to_ascii_lowercase();
                    problem(&name, value).is_none()
                        && check(&name, value, &Context::default(), |_| {}).is_ok()
                }
                _ => false,
            },
            Token::Function(name, inner) if name == "selector" => {
                Selector::list(trimmed(inner), None).is_ok_and(|found| found.len() == 1)
            }
            Token::Function(name, inner) if name == "font-tech" || name == "font-format" => {
                FORMATS.split(' ').any(|known| known == print(inner))
            }
            Token::Function(..) => false,
            other => return Err(format!("@supports cannot read {other}")),
        }))
    };
    Ok(Condition::read(tokens, &leaf)?.holds(&|()| false))
}

pub fn aligns_heading(value: &[Token]) -> bool {
    matches!(value, [Token::Ident(word)] if word == "-liquid-heading")
}

pub fn is_wide(value: &[Token]) -> Option<&str> {
    let [Token::Ident(word)] = value else {
        return None;
    };
    ["inherit", "initial", "unset", "revert", "revert-layer"]
        .into_iter()
        .find(|wide| word.eq_ignore_ascii_case(wide))
}

fn is_void(name: &str, value: &[Token]) -> bool {
    let whole = is_wide(trimmed(value)).is_some();
    let named = split(value, &Token::Comma).into_iter().any(|family| {
        let last = words(family).last().copied();
        last.is_some_and(|last| is_wide(std::slice::from_ref(last)).is_some())
    });
    matches!(name, "font" | "font-family") && !whole && named
}

pub fn problem(name: &str, value: &[Token]) -> Option<String> {
    let value = trimmed(value);
    let personal = name.starts_with("--") || uses_variable(value) || is_wide(value).is_some();
    if personal && (name.starts_with("--") || longhands(name).is_some()) {
        return None;
    }
    is_invalid(name, value).then(|| {
        let found = check(name, value, &Context::default(), |_| {}).err();
        found.unwrap_or_else(|| format!("{name}: {} is not valid", print(value)))
    })
}

pub fn skipped(problem: &str) -> String {
    format!("{problem}; this is not CSS, so it is left out as in a browser")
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
        return longhands(name).map(|_| ()).ok_or_else(|| unknown(name));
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

pub fn step_ease(declarations: &[Rc<Declaration>]) -> Option<Json> {
    let found = declarations
        .iter()
        .find(|held| held.name == "animation-timing-function")?;
    ease(&found.value, &Context::default()).ok()
}
