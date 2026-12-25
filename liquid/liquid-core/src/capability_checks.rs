use capability_rules::{MAX_NAME, is_liquid_skill};

use crate::Error;

pub(crate) fn refused(text: &str) -> Error {
    Error::Refused(text.into())
}

fn check_name(name: &str, fits: impl Fn(u8) -> bool, rule: &str) -> Result<(), Error> {
    if (1..=MAX_NAME).contains(&name.len()) && name.trim() == name && name.bytes().all(fits) {
        Ok(())
    } else {
        Err(refused(rule))
    }
}

pub(crate) fn check_instruction(name: &str) -> Result<(), Error> {
    check_name(
        name,
        |b| b.is_ascii_alphanumeric() || b"-_ ".contains(&b),
        "An instruction's name is 1 to 64 letters, digits, spaces, - or _.",
    )
}

pub(crate) fn check_skill(name: &str) -> Result<(), Error> {
    check_name(
        name,
        |b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-',
        "A skill's name is 1 to 64 lowercase letters, digits or hyphens.",
    )
}

pub(crate) fn check_line(what: &str, text: &str, most: usize) -> Result<(), Error> {
    if (1..=most).contains(&text.len()) && text.trim() == text && !text.contains(char::is_control) {
        Ok(())
    } else {
        Err(refused(&format!(
            "{what} is one line of 1 to {most} bytes without spaces at its ends."
        )))
    }
}

pub(crate) fn check_label(word: &str, name: &str) -> Result<(), Error> {
    check_line(&format!("A {word}'s name"), name, MAX_NAME)
}

pub(crate) fn shared<T>(checked: Result<T, String>) -> Result<T, Error> {
    checked.map_err(Error::Refused)
}

pub(crate) fn refuse_own(skill: &str) -> Result<(), Error> {
    if is_liquid_skill(skill) {
        Err(refused(&format!("{skill} is Liquid's own skill.")))
    } else {
        Ok(())
    }
}

pub(crate) fn check_description(word: &str, text: &str) -> Result<(), Error> {
    shared(capability_rules::check_description(word, text))
}

pub(crate) fn is_page_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".md")
}
