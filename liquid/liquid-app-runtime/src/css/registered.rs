use super::colour;
use super::property::{Props, declare};
use super::tokens::{Token, print, split, trimmed};
use super::value::{Context, Expr, Quantity, evaluate};
use std::rc::Rc;

#[derive(Clone, Debug, Default)]
pub struct Registered {
    syntax: Vec<(String, char)>,
    any: bool,
    pub inherits: bool,
    pub initial: Option<Rc<Vec<Token>>>,
}

const KINDS: [&str; 12] = [
    "<length>",
    "<number>",
    "<percentage>",
    "<length-percentage>",
    "<color>",
    "<image>",
    "<url>",
    "<integer>",
    "<angle>",
    "<time>",
    "<resolution>",
    "<custom-ident>",
];

impl Registered {
    pub fn describe(&mut self, name: &str, value: &[Token]) -> Result<(), String> {
        match (name, value) {
            ("syntax", [Token::Text(syntax)]) => {
                self.syntax.clear();
                self.any = syntax.trim() == "*";
                for part in syntax.split('|').map(str::trim).filter(|_| !self.any) {
                    let (kind, many) = match part.strip_suffix(['+', '#']) {
                        Some(kind) => (kind, part.chars().last().unwrap_or(' ')),
                        None => (part, ' '),
                    };
                    let known = KINDS.contains(&kind)
                        || matches!(
                            kind,
                            "<transform-function>" | "<transform-list>" | "<string>"
                        )
                        || !kind.starts_with('<');
                    if !known || kind.is_empty() {
                        return Err(format!("the syntax {part} is not supported; use \"*\""));
                    }
                    self.syntax.push((kind.to_owned(), many));
                }
            }
            ("inherits", [Token::Ident(word)]) if word == "true" || word == "false" => {
                self.inherits = word == "true";
            }
            ("initial-value", value) => self.initial = Some(Rc::new(value.to_vec())),
            _ => {
                return Err(format!(
                    "{name}: {} is not a part of @property; it has syntax, inherits and initial-value",
                    print(value)
                ));
            }
        }
        Ok(())
    }

    pub fn check(&mut self) -> Result<(), String> {
        if self.syntax.is_empty() && !self.any {
            return Err("@property needs syntax, for example \"<length>\"".into());
        }
        if self.any {
            return Ok(());
        }
        let Some(initial) = &self.initial else {
            return Err("@property needs an initial-value".into());
        };
        match self.computed(initial, &Context::default()) {
            Some(value) => {
                self.initial = Some(Rc::new(value));
                Ok(())
            }
            None => Err(format!(
                "initial-value: {} does not fit the syntax",
                print(initial)
            )),
        }
    }

    pub fn settled(
        &self,
        value: Option<Vec<Token>>,
        above: Option<&Rc<Vec<Token>>>,
        context: &Context,
    ) -> Option<Rc<Vec<Token>>> {
        if self.any {
            return value.map(Rc::new);
        }
        let fitting = value.and_then(|value| self.computed(&value, context));
        fitting.map(Rc::new).or_else(|| self.unset(above))
    }

    pub fn unset(&self, above: Option<&Rc<Vec<Token>>>) -> Option<Rc<Vec<Token>>> {
        let above = above.filter(|_| self.inherits);
        above.or(self.initial.as_ref()).cloned()
    }

    pub fn is_typed(&self) -> bool {
        !self.any
    }

    pub fn computed(&self, value: &[Token], context: &Context) -> Option<Vec<Token>> {
        if self.any {
            return Some(value.to_vec());
        }
        self.syntax.iter().find_map(|(kind, many)| {
            let parts: Vec<&[Token]> = match many {
                '#' => split(value, &Token::Comma),
                '+' => value.split(|token| *token == Token::Space).collect(),
                _ => vec![trimmed(value)],
            };
            let mut made = Vec::new();
            for (index, part) in parts.into_iter().enumerate() {
                match (index, many) {
                    (0, _) => {}
                    (_, '#') => made.push(Token::Comma),
                    _ => made.push(Token::Space),
                }
                made.extend(fitted(kind, part, context)?);
            }
            Some(made)
        })
    }
}

fn fitted(kind: &str, value: &[Token], context: &Context) -> Option<Vec<Token>> {
    if kind == "<transform-list>" {
        let is_none = matches!(value, [Token::Ident(none)] if none == "none");
        return (is_none || drawn("transform", value, context)).then(|| value.to_vec());
    }
    let [token] = value else { return None };
    let found = fitted_one(kind, token, context)?;
    Some(vec![found])
}

fn drawn(name: &str, value: &[Token], context: &Context) -> bool {
    let is_none = matches!(value, [Token::Ident(_)]);
    !is_none && declare(name, value, context, &mut Props::new()).is_ok()
}

fn fitted_one(kind: &str, token: &Token, context: &Context) -> Option<Token> {
    let value = std::slice::from_ref(token);
    let px = |value: f64| Token::Dimension(value, "px".into());
    if kind == "<color>" {
        let [r, g, b, alpha] = colour::parse(token, context).ok()?;
        let parts = [Token::Ident("srgb".into())]
            .into_iter()
            .chain([r, g, b].map(Token::Number))
            .chain([Token::Delim('/'), Token::Number(alpha)]);
        return Some(Token::Function("color".into(), parts.collect()));
    }
    if kind == "<resolution>" {
        let Token::Dimension(value, unit) = token else {
            return None;
        };
        let dots = match unit.as_str() {
            "dppx" | "x" => *value,
            "dpi" => value / 96.0,
            "dpcm" => value * 2.54 / 96.0,
            _ => return None,
        };
        return Some(Token::Dimension(dots, "dppx".into()));
    }
    let is_kept = match kind {
        "<url>" => Some(matches!(token, Token::Url(_))),
        "<image>" => Some(drawn("background-image", value, context)),
        "<transform-function>" => Some(drawn("transform", value, context)),
        _ => None,
    };
    if let Some(kept) = is_kept {
        return kept.then(|| token.clone());
    }
    if kind == "<string>" {
        return matches!(token, Token::Text(_)).then(|| token.clone());
    }
    if !kind.starts_with('<') || kind == "<custom-ident>" {
        let fits = |word: &String| kind == "<custom-ident>" || word == kind;
        return matches!(token, Token::Ident(word) if fits(word)).then(|| token.clone());
    }
    Some(match (kind, evaluate(value, context).ok()?) {
        ("<number>", Quantity::Number(number)) => Token::Number(number),
        ("<integer>", Quantity::Number(number)) => match token {
            Token::Number(_) if number.fract() != 0.0 => return None,
            _ => Token::Number((number + 0.5).floor()),
        },
        ("<percentage>" | "<length-percentage>", Quantity::Percent(share)) => Token::Percent(share),
        ("<angle>", Quantity::Angle(degrees)) => Token::Dimension(degrees, "deg".into()),
        ("<time>", Quantity::Time(seconds)) => Token::Dimension(seconds, "s".into()),
        ("<length>" | "<length-percentage>", Quantity::Number(0.0)) => px(0.0),
        ("<length>", Quantity::Length(Expr::Linear(plain, 0.0))) => px(plain / context.zoom),
        ("<length-percentage>", Quantity::Length(Expr::Linear(plain, 0.0))) => {
            px(plain / context.zoom)
        }
        ("<length-percentage>", Quantity::Length(_)) => token.clone(),
        _ => return None,
    })
}
