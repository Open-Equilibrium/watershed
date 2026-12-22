use serde_json::Value;

use crate::Error;

const VALUES_STAY: &str = "A value under env or headers stays on each agent host: write null here; a person sets it there with meta config mcp set-env or set-header.";

const NOT_AN_OBJECT: &str = "An MCP server is a JSON object.";

const GUARDED: [&str; 2] = ["env", "headers"];

enum Token {
    Object,
    List,
    Close,
    Colon,
    Comma,
    Text(String),
    Word(String),
}

fn tokens(text: &str) -> Vec<Token> {
    let mut found = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(next) = chars.next() {
        match next {
            '{' => found.push(Token::Object),
            '[' => found.push(Token::List),
            '}' | ']' => found.push(Token::Close),
            ':' => found.push(Token::Colon),
            ',' => found.push(Token::Comma),
            '"' => {
                let mut string = String::new();
                while let Some(char) = chars.next() {
                    match char {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('u') => {
                                let hex: String = chars.clone().take(4).collect();
                                if hex.len() == 4
                                    && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                                {
                                    chars.nth(3);
                                    string.push(
                                        u32::from_str_radix(&hex, 16)
                                            .ok()
                                            .and_then(char::from_u32)
                                            .unwrap_or(char::REPLACEMENT_CHARACTER),
                                    );
                                } else {
                                    string.push('u');
                                }
                            }
                            Some(escaped) => string.push(escaped),
                            None => {}
                        },
                        other => string.push(other),
                    }
                }
                found.push(Token::Text(string));
            }
            char if char.is_whitespace() => {}
            char => {
                let mut word = String::from(char);
                while let Some(&more) = chars.peek() {
                    if more.is_whitespace() || "{}[]:,\"".contains(more) {
                        break;
                    }
                    word.push(more);
                    chars.next();
                }
                found.push(Token::Word(word));
            }
        }
    }
    found
}

struct Frame {
    key: Option<String>,
    after_colon: bool,
    guarded: bool,
}

pub(crate) fn refuse_values(text: &str) -> Result<(), Error> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(server)) => {
            let kept = GUARDED.iter().all(|key| match server.get(*key) {
                None | Some(Value::Null) => true,
                Some(Value::Object(values)) => values.values().all(Value::is_null),
                Some(_) => false,
            });
            if kept {
                refuse_typed_values(text)
            } else {
                Err(Error::Refused(VALUES_STAY.into()))
            }
        }
        Ok(_) => Err(Error::Refused(NOT_AN_OBJECT.into())),
        Err(_) => refuse_typed_values(text),
    }
}

fn refuse_typed_values(text: &str) -> Result<(), Error> {
    let found = tokens(text);
    let last = found.len().saturating_sub(1);
    let mut stack: Vec<Frame> = Vec::new();
    for (at, token) in found.iter().enumerate() {
        let depth = stack.len();
        let value_at = stack.last().filter(|frame| frame.after_colon).map(|frame| {
            let root_key = depth == 1
                && frame
                    .key
                    .as_deref()
                    .is_some_and(|key| GUARDED.contains(&key));
            (frame.guarded, root_key)
        });
        if let Some((guarded, root_key)) = value_at {
            let null = matches!(token, Token::Word(word)
                if word == "null" || (at == last && "null".starts_with(word.as_str())));
            let opens_keys = root_key && matches!(token, Token::Object);
            let shown = matches!(
                token,
                Token::Object | Token::List | Token::Text(_) | Token::Word(_)
            );
            if shown && !null && (guarded || (root_key && !opens_keys)) {
                return Err(Error::Refused(VALUES_STAY.into()));
            }
        }
        match token {
            Token::Object | Token::List => {
                let guarded = matches!(token, Token::Object)
                    && value_at.is_some_and(|(_, root_key)| root_key);
                stack.push(Frame {
                    key: None,
                    after_colon: false,
                    guarded,
                });
            }
            Token::Close => {
                stack.pop();
                if let Some(frame) = stack.last_mut() {
                    frame.after_colon = false;
                }
            }
            Token::Colon => {
                if let Some(frame) = stack.last_mut() {
                    frame.after_colon = true;
                }
            }
            Token::Comma => {
                if let Some(frame) = stack.last_mut() {
                    frame.after_colon = false;
                    frame.key = None;
                }
            }
            Token::Text(text) => {
                if let Some(frame) = stack.last_mut() {
                    if frame.after_colon {
                        frame.after_colon = false;
                    } else {
                        frame.key = Some(text.clone());
                    }
                }
            }
            Token::Word(_) => {
                if let Some(frame) = stack.last_mut() {
                    frame.after_colon = false;
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn without_values(text: &str) -> Result<String, Error> {
    let mut value: Value = serde_json::from_str(text)
        .map_err(|_| Error::Refused("The MCP server's text is not valid JSON.".into()))?;
    let Value::Object(server) = &mut value else {
        return Err(Error::Refused(NOT_AN_OBJECT.into()));
    };
    for key in GUARDED {
        match server.get_mut(key) {
            Some(Value::Object(values)) => {
                values.values_mut().for_each(|value| *value = Value::Null)
            }
            Some(
                other @ (Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Array(_)),
            ) => {
                *other = Value::Object(serde_json::Map::new());
            }
            _ => {}
        }
    }
    serde_json::to_string_pretty(&value).map_err(|error| Error::Document(error.to_string()))
}
