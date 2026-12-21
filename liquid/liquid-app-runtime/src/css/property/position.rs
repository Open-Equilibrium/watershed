use super::{Outcome, expression};
use crate::css::tokens::{Token, words};
use crate::css::value::{Context, Expr};
use serde_json::{Value as Json, json};

pub fn position(value: &[Token], context: &Context) -> Outcome<Json> {
    let parts = words(value);
    let (mut x, mut y): (Option<Expr>, Option<Expr>) = (None, None);
    let mut index = 0;
    let share = |share: f64| Expr::Linear(0.0, share);
    while let Some(token) = parts.get(index) {
        index += 1;
        if let Token::Ident(word) = token {
            let offset = parts
                .get(index)
                .filter(|_| parts.len() > 2)
                .and_then(|next| expression(std::slice::from_ref(*next), true, context).ok());
            index += usize::from(offset.is_some());
            let far = |offset: Option<Expr>| match offset {
                Some(Expr::Linear(px, share)) => Expr::Linear(-px, 100.0 - share),
                _ => share(100.0),
            };
            match word.as_str() {
                "left" => x = Some(offset.unwrap_or(share(0.0))),
                "right" => x = Some(far(offset)),
                "top" => y = Some(offset.unwrap_or(share(0.0))),
                "bottom" => y = Some(far(offset)),
                "center"
                    if x.is_none()
                        && !matches!(parts.get(index), Some(Token::Ident(next)) if next == "left" || next == "right") =>
                {
                    x = Some(share(50.0))
                }
                "center" => y = Some(share(50.0)),
                _ => return Err("use left, right, top, bottom, center or lengths".into()),
            }
            continue;
        }
        let expr = expression(std::slice::from_ref(*token), true, context)?;
        match (x.is_none(), y.is_none()) {
            (true, _) => x = Some(expr),
            (false, true) => y = Some(expr),
            _ if parts.len() == 3 => {}
            _ => return Err("a position has two values".into()),
        }
    }
    let middle = share(50.0);
    Ok(json!([
        x.unwrap_or(middle.clone()).json(),
        y.unwrap_or(middle).json()
    ]))
}

pub fn centre(tokens: &[&Token], context: &Context) -> Outcome<Json> {
    if tokens.is_empty() {
        return Ok(json!([[0, 50], [0, 50]]));
    }
    let tokens: Vec<Token> = tokens.iter().map(|token| (*token).clone()).collect();
    position(&tokens, context)
}
