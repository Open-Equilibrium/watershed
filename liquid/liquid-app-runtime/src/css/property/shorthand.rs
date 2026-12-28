use super::aliases::canonical;
use super::names::{all_names, row};

pub fn is_shorthand(name: &str) -> bool {
    let name = canonical(name);
    let parts = row(name).and_then(|row| row.longhands());
    name == "all" || (parts.is_some() && !name.contains("-position-"))
}

pub fn longhands(name: &str) -> Option<Vec<&'static str>> {
    if name == "all" {
        let is_single = |name: &&str| row(name).is_some_and(|row| row.longhands().is_none());
        return Some(
            all_names()
                .filter(|name| *name == "font-size" || is_single(name))
                .collect(),
        );
    }
    let row = row(canonical(name))?;
    match row.longhands() {
        Some(parts) => Some(parts.split(' ').collect()),
        None if row.is_idle() => Some(Vec::new()),
        None => row.is_built().then(|| vec![row.name]),
    }
}
