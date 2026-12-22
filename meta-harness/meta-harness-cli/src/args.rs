use std::path::Path;

use meta_harness_core::{ModelChoice, Permissions};

use crate::USAGE;

#[derive(Debug)]
pub(crate) struct Given<'a> {
    command: &'static str,
    pub words: Vec<&'a str>,
    values: Vec<(&'a str, &'a str)>,
    switches: Vec<&'a str>,
}

pub(crate) fn given<'a>(
    command: &'static str,
    mut args: &[&'a str],
    valued: &[&str],
    switches: &[&str],
) -> Result<Given<'a>, String> {
    let mut given = Given {
        command,
        words: Vec::new(),
        values: Vec::new(),
        switches: Vec::new(),
    };
    while let [first, rest @ ..] = args {
        args = rest;
        if *first == "--" {
            given.words.extend(rest);
            break;
        }
        if !first.starts_with("--") {
            given.words.push(first);
        } else if switches.contains(first) {
            given.switches.push(first);
        } else if valued.contains(first) {
            let [value, rest @ ..] = args else {
                return Err(format!("{command} misses a value after {first}"));
            };
            given.values.push((first, value));
            args = rest;
        } else {
            return Err(format!("{command} does not take {first}\n{USAGE}"));
        }
    }
    Ok(given)
}

impl<'a> Given<'a> {
    pub fn all(&self, flag: &str) -> impl Iterator<Item = &'a str> {
        self.values
            .iter()
            .filter(move |(name, _)| *name == flag)
            .map(|(_, value)| *value)
    }

    pub fn one(&self, flag: &str) -> Result<Option<&'a str>, String> {
        let mut values = self.all(flag);
        let value = values.next();
        match values.next() {
            Some(_) => Err(format!("{} takes {flag} once", self.command)),
            None => Ok(value),
        }
    }

    pub fn is(&self, switch: &str) -> bool {
        self.switches.contains(&switch)
    }

    pub fn words<const N: usize>(&self, what: &str) -> Result<[&'a str; N], String> {
        <[&str; N]>::try_from(&self.words[..]).map_err(|_| format!("{} {what}", self.command))
    }
}

pub(crate) fn folder(text: &str) -> Result<String, String> {
    let path = std::fs::canonicalize(Path::new(text))
        .map_err(|e| format!("The project {text} is not readable: {e}"))?;
    if !path.is_dir() {
        return Err(format!("The project {text} is not a folder."));
    }
    path.into_os_string().into_string().map(plain).map_err(|_| {
        format!(
            "The project {text} resolves to a path that is not valid UTF-8; use a folder whose \
             real path is UTF-8."
        )
    })
}

fn plain(path: String) -> String {
    match path.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => rest.to_owned(),
        },
        None => path,
    }
}

pub(crate) fn model(text: &str) -> Result<ModelChoice, String> {
    let (instance, model) = text
        .split_once('/')
        .ok_or_else(|| format!("{text:?} is no INSTANCE/MODEL, such as codex/gpt-6.1."))?;
    Ok(ModelChoice {
        instance: instance.to_owned(),
        model: model.to_owned(),
        options: Vec::new(),
    })
}

pub(crate) fn permissions(text: &str) -> Result<Permissions, String> {
    Permissions::from_mode(text).ok_or_else(|| {
        format!(
            "{text:?} is no permission mode: approval-required, auto-accept-edits, auto or \
             full-access."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_named_as_the_service_knows_it() {
        for (resolved, named) in [
            (r"\\?\C:\code\app", r"C:\code\app"),
            (r"\\?\UNC\files\code", r"\\files\code"),
            ("/code/app", "/code/app"),
        ] {
            assert_eq!(plain(resolved.to_owned()), named);
        }
    }

    #[test]
    fn flags_may_stand_anywhere_and_text_after_two_dashes_is_never_a_flag() {
        let args = ["Fix it", "--option", "a=1", "--json", "--option", "b=true"];
        let read = given("meta run", &args, &["--option"], &["--json"]).unwrap();
        assert_eq!(
            (&read.words[..], read.is("--json")),
            (&["Fix it"][..], true)
        );
        assert_eq!(read.all("--option").collect::<Vec<_>>(), ["a=1", "b=true"]);
        assert!(read.one("--option").is_err());
        let args = ["--", "--json", "-"];
        let read = given("meta run", &args, &[], &["--json"]).unwrap();
        assert_eq!(
            (&read.words[..], read.is("--json")),
            (&["--json", "-"][..], false)
        );
        for (args, told) in [
            (&["--option"][..], "meta run misses a value after --option"),
            (&["--bogus"], "meta run does not take --bogus"),
        ] {
            let error = given("meta run", args, &["--option"], &[]).unwrap_err();
            assert!(error.starts_with(told), "{error}");
        }
    }
}
