use std::collections::BTreeSet;

use crate::Error;

pub(crate) const SKILL_FILE: &str = "SKILL.md";
pub(crate) const MAX_NAME: usize = 64;
const MAX_MCP_NAME: usize = 48;
const MAX_TEXT: usize = 256 * 1024;
const MAX_PATH: usize = 255;
const MAX_DESCRIPTION: usize = 1024;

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

pub(crate) fn check_host_name(name: &str) -> Result<(), Error> {
    check_name(
        name,
        |b| b.is_ascii_alphanumeric() || b"-_".contains(&b),
        "A name is 1 to 64 letters, digits, - or _.",
    )
}

pub(crate) fn check_mcp_server(name: &str) -> Result<(), Error> {
    let fine = name.len() <= MAX_MCP_NAME
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b));
    if fine {
        Ok(())
    } else {
        Err(refused(
            "An MCP server's name is 1 to 48 lowercase letters, digits, - or _, and starts with a letter.",
        ))
    }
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

pub(crate) fn check_description(word: &str, text: &str) -> Result<(), Error> {
    if text.chars().count() > MAX_DESCRIPTION || text.contains(['\n', '\r', '\0']) {
        Err(refused(&format!(
            "A {word}'s description is one line of at most {MAX_DESCRIPTION} characters."
        )))
    } else {
        Ok(())
    }
}

pub(crate) fn check_text(text: &str) -> Result<(), Error> {
    if text.len() > MAX_TEXT || text.contains('\0') {
        Err(Error::TooLarge)
    } else {
        Ok(())
    }
}

pub(crate) fn is_page_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".md")
}

pub(crate) fn check_path<'a>(
    path: &str,
    others: impl IntoIterator<Item = &'a str>,
) -> Result<(), Error> {
    let fine = path.len() <= MAX_PATH
        && path.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        });
    if !fine {
        return Err(refused(
            "A file's path is relative, of letters, digits, -, _ and ., without empty or hidden parts.",
        ));
    }
    let folded = path.to_ascii_lowercase();
    let mut taken: BTreeSet<String> = others.into_iter().map(str::to_ascii_lowercase).collect();
    taken.insert(SKILL_FILE.to_ascii_lowercase());
    let clash = taken.contains(&folded)
        || taken.iter().any(|other| {
            other.starts_with(&format!("{folded}/")) || folded.starts_with(&format!("{other}/"))
        });
    if clash {
        return Err(refused(
            "That path is taken in this skill, or names one of its files as a folder.",
        ));
    }
    Ok(())
}
