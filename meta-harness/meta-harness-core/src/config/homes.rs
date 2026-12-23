use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};

use super::Blocks;
use super::instance_homes::{Harness, InstanceHome, point_claude_login};
use crate::util::lock;

const MANAGED: &str = ".meta-harness-skills.json";

const OLD_CONFIG: &[u8] = b"# Written by Meta-Harness from its central configuration;";

pub(super) const CODEX_LOGIN: [&str; 2] = ["auth.json", "auth.lock"];

pub(crate) struct Homes {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub(super) instances: PathBuf,
    pub(super) shadows: PathBuf,
    pub(super) added: Mutex<Vec<InstanceHome>>,
    pub(super) left: Mutex<BTreeMap<PathBuf, String>>,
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
        if !home.join(MANAGED).exists() {
            return Ok(());
        }
        if !is_link(&home.join("skills")) {
            write_skills(home, &BTreeMap::new())?;
        }
        remove(&home.join(harness.instructions()))?;
        remove(&home.join(MANAGED))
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
        let texts: Vec<&str> = blocks.instructions.values().map(|t| t.trim_end()).collect();
        let instructions = home.join(harness.instructions());
        for folder in [self.claude.parent().expect("a home has a folder"), home] {
            real_folder(folder)?;
        }
        if texts.is_empty() {
            remove(&instructions)?;
        } else {
            write(&instructions, &format!("{}\n", texts.join("\n\n")))?;
        }
        if harness == Harness::Claude {
            return write_skills(home, &blocks.skills);
        }
        let mut codex = blocks.skills.clone();
        for (name, files) in &blocks.skills {
            if let Some((path, text)) = super::by_name::codex_file(files) {
                let held = codex.get_mut(name).expect("the same skills");
                held.insert(path.to_owned(), text);
            }
        }
        write_skills(home, &codex)
    }

    pub fn retire_servers(&self) -> Result<(), String> {
        remove(&self.claude.join("mcp.json"))?;
        let config = self.codex.join("config.toml");
        match std::fs::read(&config) {
            Ok(text) if text.starts_with(OLD_CONFIG) => remove(&config),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(&config, &e)),
            _ => Ok(()),
        }
    }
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
    let config = claude["config"].as_object_mut().expect("a config object");
    let old = |args: &str| {
        args.starts_with("--mcp-config \"") && args.ends_with("/harness/claude/mcp.json\"")
    };
    if config
        .get("launchArgs")
        .and_then(Value::as_str)
        .is_some_and(old)
    {
        config.remove("launchArgs");
    }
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
) -> Result<(), String> {
    let manifest = home.join(MANAGED);
    let managed: BTreeSet<String> = match std::fs::read_to_string(&manifest) {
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
    let pending: BTreeSet<&String> = managed.iter().chain(skills.keys()).collect();
    write(
        &manifest,
        &serde_json::to_string(&pending).expect("names serialize"),
    )?;
    for name in pending.iter().filter(|name| !skills.contains_key(**name)) {
        remove_folder(&root.join(name))?;
    }
    for (name, files) in skills {
        let folder = root.join(name);
        if holds(&folder, files) {
            continue;
        }
        remove_folder(&folder)?;
        for (path, text) in files {
            write(&folder.join(path), text)?;
        }
    }
    let names: Vec<&String> = skills.keys().collect();
    write(
        &manifest,
        &serde_json::to_string(&names).expect("names serialize"),
    )
}

fn holds(folder: &Path, files: &BTreeMap<String, String>) -> bool {
    let mut found = 0;
    let mut folders = vec![folder.to_path_buf()];
    while let Some(current) = folders.pop() {
        if !std::fs::symlink_metadata(&current).is_ok_and(|meta| meta.is_dir()) {
            return false;
        }
        let Ok(entries) = std::fs::read_dir(&current) else {
            return false;
        };
        for entry in entries {
            let Ok(path) = entry.map(|entry| entry.path()) else {
                return false;
            };
            let parts = path.strip_prefix(folder).unwrap_or(&path).iter();
            let name: Option<Vec<&str>> = parts.map(|part| part.to_str()).collect();
            let name = name.map(|name| name.join("/"));
            if path.is_dir() {
                let named = |name: String| {
                    let within = name + "/";
                    files.keys().any(|file| file.starts_with(&within))
                };
                if !name.is_some_and(named) {
                    return false;
                }
                folders.push(path);
                continue;
            }
            let wanted = name.and_then(|name| files.get(&name));
            if !wanted.is_some_and(|text| holds_text(&path, text)) {
                return false;
            }
            found += 1;
        }
    }
    found == files.len()
}

fn holds_text(path: &Path, text: &str) -> bool {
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

fn remove_folder(path: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(path, &e)),
        _ => Ok(()),
    }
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
