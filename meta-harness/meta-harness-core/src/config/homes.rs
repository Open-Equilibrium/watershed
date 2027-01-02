use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Blocks;
use super::instance_homes::{Harness, InstanceHome, point_claude_login};
use super::kept::keep;
use super::skill_folders::{put_right, stands, take_away};
use crate::util::lock;

pub(super) const OVERRIDE: &str = "AGENTS.override.md";

const MANAGED: &str = ".meta-harness-skills.json";

const WRITTEN: &str = ".meta-harness-files.json";

#[derive(Serialize, Deserialize, Default)]
struct Written {
    instructions: BTreeSet<String>,
    skills: BTreeMap<String, BTreeSet<String>>,
}

pub(super) const CODEX_LOGIN: [&str; 2] = ["auth.json", "auth.lock"];

pub(crate) struct Homes {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub(super) instances: PathBuf,
    pub(super) shadows: PathBuf,
    pub(super) added: Mutex<Vec<InstanceHome>>,
    pub(super) left: Mutex<BTreeMap<PathBuf, String>>,
    refused: Mutex<BTreeMap<PathBuf, BTreeMap<String, String>>>,
}

impl Homes {
    pub fn under(home: &Path) -> Self {
        Self {
            claude: home.join("harness").join("claude"),
            codex: home.join("harness").join("codex"),
            instances: home.join("harness").join("instances"),
            shadows: home.join("t3/userdata/providers/codex"),
            added: Mutex::default(),
            left: Mutex::default(),
            refused: Mutex::default(),
        }
    }

    pub fn write(&self, blocks: &Blocks, person_codex: &Path) -> Result<(), String> {
        self.write_own(blocks, person_codex)?;
        for home in lock(&self.added).iter() {
            if let Err(error) = self.write_added(home, blocks) {
                eprintln!("meta: {error}");
            }
        }
        Ok(())
    }

    pub(super) fn unwrite(&self, harness: Harness, home: &Path) -> Result<(), String> {
        lock(&self.refused).remove(home);
        if !home.join(MANAGED).exists() {
            return Ok(());
        }
        let mut written = Written::of(home);
        if !is_link(&home.join("skills")) {
            write_skills(home, &BTreeMap::new(), &mut written)?;
        }
        write_instructions(home, harness, "", &mut written)?;
        remove(&home.join(WRITTEN))?;
        remove(&home.join(MANAGED))
    }

    pub fn refused_skills(&self) -> BTreeMap<String, String> {
        lock(&self.refused)
            .values()
            .flatten()
            .fold(BTreeMap::new(), |mut all, (name, reason)| {
                all.entry(name.clone()).or_insert_with(|| reason.clone());
                all
            })
    }

    pub(super) fn write_own(&self, blocks: &Blocks, person_codex: &Path) -> Result<(), String> {
        self.write_blocks(Harness::Claude, &self.claude, blocks)?;
        self.write_blocks(Harness::Codex, &self.codex, blocks)?;
        for name in CODEX_LOGIN {
            link(&self.codex.join(name), &person_codex.join(name))?;
        }
        Ok(())
    }

    pub(super) fn write_blocks(
        &self,
        harness: Harness,
        home: &Path,
        blocks: &Blocks,
    ) -> Result<(), String> {
        for folder in [self.claude.parent().expect("a home has a folder"), home] {
            real_folder(folder)?;
        }
        let mut written = Written::of(home);
        if harness == Harness::Codex && nonempty(&home.join(OVERRIDE)) {
            keep(home, &home.join(OVERRIDE))?;
        }
        write_instructions(home, harness, &instructions_of(blocks), &mut written)?;
        let mut skills = blocks.skills.clone();
        for (name, files) in blocks.skills.iter().filter(|_| harness == Harness::Codex) {
            if let Some((path, text)) = super::by_name::codex_file(files) {
                let held = skills.get_mut(name).expect("the same skills");
                held.insert(path.to_owned(), text);
            }
        }
        let refused = write_skills(home, &skills, &mut written)?;
        lock(&self.refused).insert(home.to_path_buf(), refused);
        Ok(())
    }
}

impl Written {
    fn of(home: &Path) -> Self {
        let text = std::fs::read_to_string(home.join(WRITTEN)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn save(&self, home: &Path) -> Result<(), String> {
        write(&home.join(WRITTEN), &super::json(self))
    }
}

pub(super) fn instructions_of(blocks: &Blocks) -> String {
    let texts: Vec<&str> = blocks.instructions.values().map(|t| t.trim_end()).collect();
    match texts.is_empty() {
        true => String::new(),
        false => format!("{}\n", texts.join("\n\n")),
    }
}

fn nonempty(file: &Path) -> bool {
    std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

fn write_instructions(
    home: &Path,
    harness: Harness,
    text: &str,
    written: &mut Written,
) -> Result<(), String> {
    let file = home.join(harness.instructions());
    let digest = |text: &[u8]| crate::hosts::digest(&String::from_utf8_lossy(text));
    let wanted: BTreeSet<String> = (!text.is_empty())
        .then(|| digest(text.as_bytes()))
        .into_iter()
        .collect();
    if nonempty(&file) {
        let held = std::fs::read(&file).map_err(|e| failed(&file, &e))?;
        if held != text.as_bytes() && !written.instructions.contains(&digest(&held)) {
            keep(home, &file)?;
        }
    }
    written.instructions.extend(wanted.iter().cloned());
    written.save(home)?;
    if text.is_empty() {
        remove(&file)?;
    } else {
        write(&file, text)?;
    }
    written.instructions = wanted;
    written.save(home)
}

pub(crate) async fn sign_out_codex(
    home: &Path,
    login: &Path,
    signed_out: impl Future<Output = Result<(), String>>,
) -> Result<(), String> {
    let (linked, own) = (home.join(CODEX_LOGIN[0]), login.join(CODEX_LOGIN[0]));
    let shared = links_to(&linked, &own) || crate::platform::same_file(&linked, &own);
    let done = signed_out.await;
    if shared {
        if done.is_ok() {
            remove(&own)?;
        }
        link(&linked, &own)?;
    }
    done
}

pub(crate) fn provider_instances(
    stored: &Value,
    homes: &Homes,
    claude_dir: Option<&str>,
) -> Result<Value, String> {
    let mut instances = stored.as_object().cloned().unwrap_or_default();
    instance(&mut instances, "codex")?["config"]["homePath"] = json!(homes.codex);
    let claude = instance(&mut instances, "claudeAgent")?;
    claude["config"]["homePath"] = json!(homes.claude);
    point_claude_login(claude, claude_dir.unwrap_or_default());
    Ok(Value::Object(instances))
}

fn instance<'a>(
    instances: &'a mut serde_json::Map<String, Value>,
    id: &str,
) -> Result<&'a mut Value, String> {
    let entry = instances
        .entry(id.to_owned())
        .or_insert_with(|| json!({"driver": id}));
    if !entry.is_object() {
        return Err(format!(
            "T3's provider instance {id} is not an object, so Meta-Harness cannot point it at its homes."
        ));
    }
    if !entry["config"].is_object() {
        entry["config"] = json!({});
    }
    Ok(entry)
}

fn write_skills(
    home: &Path,
    skills: &BTreeMap<String, BTreeMap<String, String>>,
    written: &mut Written,
) -> Result<BTreeMap<String, String>, String> {
    let manifest = home.join(MANAGED);
    let mut managed: BTreeSet<String> = match std::fs::read_to_string(&manifest) {
        Ok(text) => serde_json::from_str::<BTreeSet<String>>(&text)
            .map_err(|e| format!("{} is damaged: {e}", manifest.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeSet::new(),
        Err(e) => return Err(format!("Could not read {}: {e}", manifest.display())),
    }
    .into_iter()
    .filter(|name| super::check_name(name).is_ok())
    .collect();
    let root = home.join("skills");
    real_folder(&root)?;
    let none = BTreeSet::new();
    for name in managed.iter().filter(|name| !skills.contains_key(*name)) {
        take_away(home, name, written.skills.get(name).unwrap_or(&none))?;
    }
    managed.retain(|name| skills.contains_key(name));
    let mut refused = BTreeMap::new();
    for (name, files) in skills.iter().filter(|(name, _)| !managed.contains(*name)) {
        let folder = root.join(name);
        if !stands(&folder, files) {
            let reason = format!(
                "{} is not from Meta-Harness and differs from the skill {name}, so it stays and \
                 the skill is not written there. Rename the skill, or move that folder away.",
                folder.display()
            );
            refused.insert(name.clone(), reason);
        }
    }
    let ours = |name: &&String| !refused.contains_key(*name);
    managed = skills.keys().filter(ours).cloned().collect();
    written.skills.retain(|name, _| managed.contains(name));
    let before = written.skills.clone();
    for name in &managed {
        let files = written.skills.entry(name.clone()).or_default();
        files.extend(skills[name].keys().cloned());
    }
    written.save(home)?;
    write(&manifest, &super::json(&managed))?;
    for name in &managed {
        let files = &skills[name];
        put_right(home, name, files, before.get(name).unwrap_or(&none))?;
        written
            .skills
            .insert(name.clone(), files.keys().cloned().collect());
    }
    written.save(home)?;
    Ok(refused)
}

pub(super) fn holds_text(path: &Path, text: &str) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.len() == text.len() as u64)
        && std::fs::read(path).is_ok_and(|held| held == text.as_bytes())
}

pub(super) fn real_folder(path: &Path) -> Result<(), String> {
    if is_link(path) {
        remove_link(path)?;
    }
    std::fs::create_dir_all(path).map_err(|e| failed(path, &e))
}

pub(super) fn write(path: &Path, text: &str) -> Result<(), String> {
    if holds_text(path, text) {
        return Ok(());
    }
    let parent = path.parent().expect("a home file has a folder");
    std::fs::create_dir_all(parent).map_err(|e| failed(parent, &e))?;
    crate::platform::write_atomic(path, text.as_bytes(), false).map_err(|e| failed(path, &e))
}

pub(super) fn remove(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(path, &e)),
        _ => Ok(()),
    }
}

pub(super) fn link(path: &Path, target: &Path) -> Result<(), String> {
    if is_link(path) {
        if links_to(path, target) {
            return Ok(());
        }
        remove_link(path)?;
    } else if path.exists() {
        return Ok(());
    }
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(target, path);
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(target, path)
        .or_else(|error| hard_link_or_skip(path, target, error));
    linked.map_err(|e| failed(path, &e))
}

pub(super) fn link_folder(path: &Path, target: &Path) -> Result<(), String> {
    let made = std::fs::create_dir_all(target);
    if links_to(path, target) {
        return Ok(());
    }
    made.map_err(|e| failed(target, &e))?;
    if is_link(path) {
        remove_link(path)?;
    } else if std::fs::symlink_metadata(path).is_ok() {
        std::fs::remove_dir(path).map_err(|_| {
            format!(
                "{} should lead to {}, but holds threads itself. Meta-Harness leaves them: move \
                 them there and remove the folder.",
                path.display(),
                target.display()
            )
        })?;
    }
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(target, path);
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(target, path)
        .or_else(|_| crate::platform::junction(path, target));
    linked.map_err(|e| failed(path, &e))
}

pub(super) fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

fn links_to(path: &Path, target: &Path) -> bool {
    std::fs::read_link(path).is_ok_and(|held| held == target)
}

pub(super) fn remove_link(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path)
        .or_else(|_| std::fs::remove_dir(path))
        .map_err(|e| failed(path, &e))
}

#[cfg(any(windows, test))]
fn hard_link_or_skip(path: &Path, target: &Path, error: std::io::Error) -> std::io::Result<()> {
    if target.is_file() {
        std::fs::hard_link(target, path)
    } else if target.exists() {
        Err(error)
    } else {
        Ok(())
    }
}

pub(super) fn failed(path: &Path, error: &std::io::Error) -> String {
    format!(
        "Could not write the harness home at {}: {error}",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use super::hard_link_or_skip;
    use crate::tests::Dir;

    #[test]
    fn without_symlinks_a_present_login_is_hard_linked_and_an_absent_one_waits() {
        let dir = Dir::new();
        let refused = || std::io::Error::other("no symlink privilege");
        let login = dir.join("person-auth.json");
        let linked = dir.join("harness-auth.json");
        hard_link_or_skip(&linked, &login, refused()).unwrap();
        assert!(!linked.exists());

        std::fs::write(&login, "token").unwrap();
        hard_link_or_skip(&linked, &login, refused()).unwrap();
        assert_eq!(std::fs::read_to_string(&linked).unwrap(), "token");

        let folder = dir.join("folder");
        std::fs::create_dir(&folder).unwrap();
        assert!(hard_link_or_skip(&dir.join("other"), &folder, refused()).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_leads_to_the_very_folder_whatever_its_name_says() {
        let dir = Dir::new();
        for name in ["%TEMP%", "a!PATH!b & c^d"] {
            let (target, link) = (dir.join(name), dir.join(&format!("{name} link")));
            std::fs::create_dir(&target).unwrap();
            crate::platform::junction(&link, &target).unwrap();
            std::fs::write(link.join("thread"), name).unwrap();
            assert_eq!(
                std::fs::read_to_string(target.join("thread")).unwrap(),
                name
            );
        }
    }
}
