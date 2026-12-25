mod paths;
mod skills;
mod tools;

pub mod skill_file;

pub use paths::Paths;
pub use skills::{LIQUID_SKILLS, SkillNames, check_skill, check_together, is_liquid_skill};
pub use tools::{MAX_TOOLS, ToolChoice, is_tool_name};

pub const SKILL_FILE: &str = "SKILL.md";
pub const MAX_NAME: usize = 64;
pub const MAX_SERVER_NAME: usize = 48;
pub const MAX_ENTRIES: usize = 256;
pub const MAX_TEXT: usize = 256 * 1024;

const T3_SERVERS: [&str; 2] = ["t3-code", "t3-code-direct"];
const MAX_DESCRIPTION: usize = 1024;
const MIB: usize = 1024 * 1024;
const MAX_TOTAL: usize = 8 * MIB;

pub fn check_name(name: &str) -> Result<(), String> {
    let fine = (1..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    if fine {
        Ok(())
    } else {
        Err(format!(
            "The name {name:?} must be 1 to {MAX_NAME} letters, digits, - or _."
        ))
    }
}

pub fn check_server_name(name: &str) -> Result<(), String> {
    let fine = name.len() <= MAX_SERVER_NAME
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b));
    if !fine {
        Err(format!(
            "An MCP server's name is 1 to {MAX_SERVER_NAME} lowercase letters, digits, - or _, and \
             starts with a letter; rename {name}."
        ))
    } else if T3_SERVERS.contains(&name) {
        Err(format!(
            "T3 keeps the name {name} for its own MCP server; rename this one."
        ))
    } else {
        Ok(())
    }
}

pub fn check_text(what: &str, text: &str) -> Result<(), String> {
    if text.contains('\0') {
        Err(format!("{what} holds a NUL character."))
    } else if text.len() > MAX_TEXT {
        Err(format!(
            "{what} is too large: a text holds at most {} KiB.",
            MAX_TEXT / 1024
        ))
    } else {
        Ok(())
    }
}

pub fn check_description(word: &str, text: &str) -> Result<(), String> {
    if text.chars().count() > MAX_DESCRIPTION || text.contains(['\n', '\r', '\0']) {
        Err(format!(
            "A {word}'s description is one line of at most {MAX_DESCRIPTION} characters."
        ))
    } else {
        Ok(())
    }
}

pub fn check_count(words: &str, count: usize) -> Result<(), String> {
    if count > MAX_ENTRIES {
        Err(format!("There can be at most {MAX_ENTRIES} {words}."))
    } else {
        Ok(())
    }
}

pub struct Room(usize);

impl Default for Room {
    fn default() -> Self {
        Self(MAX_TOTAL)
    }
}

impl Room {
    pub fn of(bytes: usize) -> Self {
        Self(bytes)
    }

    pub fn take(&mut self, text: &str) -> Result<(), String> {
        self.0 = self.0.checked_sub(text.len()).ok_or_else(|| {
            format!(
                "All instructions, skills, MCP servers and capability sets hold at most {} MiB together.",
                MAX_TOTAL / MIB
            )
        })?;
        Ok(())
    }
}
