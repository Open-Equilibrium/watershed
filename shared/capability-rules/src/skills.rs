use std::collections::BTreeMap;

use crate::skill_file::parse;
use crate::{Paths, Room, SKILL_FILE, check_count, check_description, check_name, check_text};

pub const LIQUID_SKILLS: [&str; 3] = ["liquid-apps", "liquid-tables", "liquid-workspace"];

pub fn is_liquid_skill(name: &str) -> bool {
    LIQUID_SKILLS
        .iter()
        .any(|own| own.eq_ignore_ascii_case(name))
}

#[derive(Default)]
pub struct SkillNames(BTreeMap<String, String>);

impl SkillNames {
    pub fn add(&mut self, folder: &str, named: Option<&str>) -> Result<(), String> {
        if let Some(other) = self.0.get(&folder.to_ascii_lowercase()) {
            return Err(clash(other, folder, folder));
        }
        for name in std::iter::once(folder).chain(named) {
            let owner = self.0.insert(name.to_ascii_lowercase(), folder.to_owned());
            if let Some(other) = owner.filter(|other| other != folder) {
                return Err(clash(&other, folder, name));
            }
        }
        Ok(())
    }
}

fn clash(other: &str, folder: &str, name: &str) -> String {
    if other == folder {
        format!("Two skills have the name {name}; rename or delete one.")
    } else {
        let how = if other.eq_ignore_ascii_case(folder) {
            "differ only in case".to_owned()
        } else {
            format!("share the name {name}")
        };
        format!(
            "The skills {other} and {folder} {how}, so an agent host could not tell them apart; \
             rename or delete one."
        )
    }
}

pub fn check_skill(name: &str, files: &BTreeMap<String, String>) -> Result<(), String> {
    check_name(name)?;
    check_files(files).map_err(|refused| format!("In the skill {name}: {refused}"))
}

fn check_files(files: &BTreeMap<String, String>) -> Result<(), String> {
    let Some(text) = files.get(SKILL_FILE) else {
        return Err(format!("A skill needs a {SKILL_FILE}."));
    };
    check_count("files in a skill", files.len())?;
    let mut paths = Paths::default();
    for (path, text) in files {
        paths.add(path)?;
        check_text(&format!("The file {path}"), text)?;
    }
    let read = parse(text);
    read.name.as_deref().map_or(Ok(()), check_name)?;
    check_description("skill", &read.description)
}

pub fn check_together<'a>(
    skills: impl Iterator<Item = (&'a str, &'a BTreeMap<String, String>)> + Clone,
    room: &mut Room,
) -> Result<(), String> {
    let mut names = SkillNames::default();
    let mut liquids = Room::for_liquids_skills();
    let counted = skills.clone().filter(|(name, _)| !is_liquid_skill(name));
    check_count("skills", counted.count())?;
    for (name, files) in skills {
        let named = files.get(SKILL_FILE).and_then(|text| parse(text).name);
        names.add(name, named.as_deref())?;
        let room = if is_liquid_skill(name) {
            &mut liquids
        } else {
            &mut *room
        };
        room.take(&name)?;
        files.iter().try_for_each(|file| room.take(&file))?;
    }
    Ok(())
}
