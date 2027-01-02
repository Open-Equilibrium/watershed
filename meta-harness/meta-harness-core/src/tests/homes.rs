use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::{Dir, put, read};
use crate::config::kept::answered;
use crate::config::{
    ApplyReport, BlockState, Blocks, Change, Choices, Homes, McpServer, provider_instances,
    sign_out_codex,
};

fn blocks() -> Blocks {
    Blocks {
        instructions: BTreeMap::from([
            ("Code style".to_owned(), "Write short sentences.".to_owned()),
            ("Code review".to_owned(), "Run the tests.".to_owned()),
        ]),
        skills: BTreeMap::from([(
            "review".to_owned(),
            BTreeMap::from([
                ("SKILL.md".to_owned(), "---\nname: review\n---\n".to_owned()),
                ("scripts/check.sh".to_owned(), "echo ok\n".to_owned()),
            ]),
        )]),
        mcp_servers: BTreeMap::from([
            (
                "docs".to_owned(),
                McpServer::Command {
                    command: "/opt/docs \"mcp\"".to_owned(),
                    args: vec!["--root".to_owned(), "C:\\docs\nx".to_owned()],
                    env: keys(&["TOKEN_FILE", "UNSET"]),
                },
            ),
            (
                "web".to_owned(),
                McpServer::Url {
                    url: "https://mcp.example.com/".to_owned(),
                    headers: keys(&["Authorization", "X-Unset"]),
                },
            ),
        ]),
    }
}

fn keys(names: &[&str]) -> std::collections::BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn skill(name: &str, files: &[(&str, &str)]) -> Blocks {
    let files = files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect();
    Blocks {
        skills: BTreeMap::from([(name.to_owned(), files)]),
        ..Blocks::default()
    }
}

fn write(homes: &Homes, blocks: &Blocks, dir: &Dir) {
    homes.write(blocks, &dir.join("person")).unwrap();
}

#[test]
fn the_homes_hold_instructions_and_skills_but_no_mcp_server_or_value() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    write(&homes, &blocks(), &dir);
    assert_eq!(
        read(&homes.claude.join("CLAUDE.md")),
        "Run the tests.\n\nWrite short sentences.\n"
    );
    assert!(!homes.claude.join("Code review").exists());
    for home in [&homes.claude, &homes.codex] {
        assert!(home.join("skills/review/SKILL.md").exists());
        assert!(!home.join("mcp.json").exists() && !home.join("config.toml").exists());
    }
}

#[test]
fn t3_runs_claude_code_and_codex_in_the_homes_and_keeps_its_other_settings() {
    let homes = Homes::under(Path::new("/m"));
    let stored = json!({
        "claudeAgent": {"driver": "claudeAgent", "enabled": true,
                        "environment": [{"name": "HTTPS_PROXY", "value": "p", "sensitive": false},
                                        {"name": "CLAUDE_SECURESTORAGE_CONFIG_DIR", "value": "old",
                                         "sensitive": false}],
                        "config": {"binaryPath": "/bin/claude"}},
        "scripted": {"driver": "acpRegistry", "config": {"commandPath": "/x"}},
    });
    let patched = provider_instances(&stored, &homes, None).unwrap();
    assert_eq!(
        patched,
        json!({
            "claudeAgent": {"driver": "claudeAgent", "enabled": true,
                            "environment": [
                                {"name": "HTTPS_PROXY", "value": "p", "sensitive": false},
                                {"name": "CLAUDE_SECURESTORAGE_CONFIG_DIR", "value": "",
                                 "sensitive": false}],
                            "config": {"binaryPath": "/bin/claude", "homePath": homes.claude}},
            "codex": {"driver": "codex", "config": {"homePath": homes.codex}},
            "scripted": {"driver": "acpRegistry", "config": {"commandPath": "/x"}},
        })
    );
    let own = provider_instances(&json!(null), &homes, Some("/Users/p/.claude-work")).unwrap();
    assert_eq!(
        own["claudeAgent"]["environment"],
        json!([{"name": "CLAUDE_SECURESTORAGE_CONFIG_DIR", "value": "/Users/p/.claude-work",
                "sensitive": false}])
    );
    let args =
        json!({"claudeAgent": {"driver": "claudeAgent", "config": {"launchArgs": "--chrome"}}});
    let kept = provider_instances(&args, &homes, None).unwrap();
    assert_eq!(kept["claudeAgent"]["config"]["launchArgs"], "--chrome");
    for stored in [json!({"codex": false}), json!({"claudeAgent": "on"})] {
        assert!(provider_instances(&stored, &Homes::under(Path::new("/m")), None).is_err());
    }
}

#[test]
fn explicit_false_keeps_implicit_skill_invocation_available() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let mut restricted = Vec::new();
    for value in [" false", "\n  false", " >-\n  false", " false\t# mine"] {
        let md = format!(
            "---\nname: ship\ndescription: Ships it.\ndisable-model-invocation:{value}\n---\n"
        );
        write(&homes, &skill("ship", &[("SKILL.md", &md)]), &dir);
        let policy = homes.codex.join("skills/ship/agents/openai.yaml");
        if policy.exists() {
            restricted.push((value, read(&policy)));
        }
    }
    assert!(restricted.is_empty(), "{restricted:?}");
}

#[test]
fn only_codex_gets_a_file_that_keeps_a_skill_called_by_name_from_being_loaded() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let by_name = "---\nname: ship\ndisable-model-invocation: true # mine\n---\n";
    let file = |home: &Path| home.join("skills/ship/agents/openai.yaml");
    let held = |own: Option<&str>| {
        let mut files = vec![("SKILL.md", by_name)];
        files.extend(own.map(|text| ("agents/openai.yaml", text)));
        write(&homes, &skill("ship", &files), &dir);
        let claude = std::fs::read_to_string(file(&homes.claude)).ok();
        assert_eq!(claude.as_deref(), own);
        read(&file(&homes.codex))
    };
    let alone = "policy:\n  allow_implicit_invocation: false\n";
    assert_eq!(held(None), alone);
    for (own, merged) in [
        ("", alone.to_owned()),
        (
            "interface:\n  display_name: Ship\n",
            format!("interface:\n  display_name: Ship\n{alone}"),
        ),
        (
            "policy: # mine\n    # why\n    products: [chat]\n\nother: 1\n",
            "policy: # mine\n    allow_implicit_invocation: false\n    # why\n    products: [chat]\n\nother: 1\n"
                .to_owned(),
        ),
        (
            "policy:\n  products: [chat]\n  allow_implicit_invocation: true\nother: 1\n",
            "policy:\n  products: [chat]\n  allow_implicit_invocation: false\nother: 1\n".to_owned(),
        ),
        ("policy: null\n", alone.to_owned()),
        (
            "policy:\n  allow_implicit_invocation:\n    true\n",
            alone.to_owned(),
        ),
        ("policy: {}\n", alone.to_owned()),
        (
            "policy: {\n  allow_implicit_invocation: true\n}\nother: 1\n",
            format!("{alone}other: 1\n"),
        ),
        (
            "policy:\n  { allow_implicit_invocation: true }\nother: 1\n",
            format!("{alone}other: 1\n"),
        ),
        (
            "policy: &all\n  allow_implicit_invocation: true\n",
            alone.to_owned(),
        ),
        (
            "{policy: {allow_implicit_invocation: true}}",
            alone.to_owned(),
        ),
    ] {
        assert_eq!(held(Some(own)), merged, "{own}");
    }
    let json: serde_json::Value =
        serde_json::from_str(&held(Some("{\"interface\": {\"display_name\": \"Ship\"}}"))).unwrap();
    assert_eq!(
        json,
        json!({"interface": {"display_name": "Ship"},
               "policy": {"allow_implicit_invocation": false}})
    );

    for (value, restricted) in [
        (">-\r\n  true", true),
        ("\"yes\"", true),
        ("false\r\ndisable-model-invocation: on", true),
        ("true\r\ndisable-model-invocation: false", true),
        ("", true),
        ("unknown", true),
        ("false\r\n  more", true),
        ("false", false),
        ("'No' # mine", false),
        ("\"OFF\"", false),
        ("n", false),
        ("0", false),
    ] {
        let md = format!("---\r\nname: ship\r\n'disable-model-invocation': {value}\r\n---\r\n");
        write(&homes, &skill("ship", &[("SKILL.md", &md)]), &dir);
        assert_eq!(file(&homes.codex).exists(), restricted, "{value}");
    }
    let incomplete = "---\nname: ship\ndisable-model-invocation: true";
    write(&homes, &skill("ship", &[("SKILL.md", incomplete)]), &dir);
    assert_eq!(read(&file(&homes.codex)), alone);
    write(
        &homes,
        &skill("ship", &[("SKILL.md", by_name), ("agents", "a file")]),
        &dir,
    );
    assert_eq!(read(&homes.codex.join("skills/ship/agents")), "a file");
}

#[test]
fn a_tampered_skill_list_never_removes_folders_outside_the_skills() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    write(&homes, &Blocks::default(), &dir);
    let (relative, absolute) = (dir.join("meta/harness/keep"), dir.join("absolute"));
    for folder in [&relative, &absolute] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let names = serde_json::to_string(&["../../keep", &absolute.to_string_lossy(), ".."]).unwrap();
    for home in [&homes.claude, &homes.codex] {
        put(home.join(".meta-harness-skills.json"), &names);
    }
    write(&homes, &Blocks::default(), &dir);
    assert!(relative.is_dir() && absolute.is_dir());
}

#[test]
fn a_failed_write_leaves_nothing_behind() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let broken = skill("review", &[("a", "a file"), ("a/b", "under a file")]);
    assert!(homes.write(&broken, &dir.join("person")).is_err());
    write(&homes, &Blocks::default(), &dir);
    assert!(!homes.claude.join("skills/review").exists());

    let homes = Homes::under(&dir.join("other"));
    std::fs::create_dir_all(homes.claude.join("CLAUDE.md")).unwrap();
    assert!(homes.write(&blocks(), &dir.join("person")).is_err());
    let temporary = |path: &PathBuf| path.to_string_lossy().ends_with(".meta-harness-tmp");
    assert!(!listing(&homes.claude).iter().any(temporary));
}

#[test]
fn an_edit_writes_only_the_skill_it_changes_and_mends_what_was_changed_by_hand() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let mut wanted = blocks();
    for name in ["first", "second", "third"] {
        let text = format!("---\nname: {name}\ndisable-model-invocation: true\n---\n");
        let files = [
            ("SKILL.md".to_owned(), text),
            ("notes/a.md".to_owned(), "a".to_owned()),
        ];
        wanted.skills.insert(name.to_owned(), files.into());
    }
    let root = dir.join("meta/harness");
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1);
    let rewritten = |blocks: &Blocks| {
        let files = |root: &Path| {
            let all = listing(root).into_iter().map(|path| root.join(path));
            all.filter(|path| path.is_file()).collect::<Vec<_>>()
        };
        for file in files(&root) {
            let file = std::fs::File::options().write(true).open(file).unwrap();
            file.set_modified(old).unwrap();
        }
        write(&homes, blocks, &dir);
        let new = |path: &PathBuf| path.metadata().unwrap().modified().unwrap() != old;
        let new = files(&root).into_iter().filter(new);
        new.map(|path| path.strip_prefix(&root).unwrap().to_path_buf())
            .collect::<Vec<_>>()
    };
    write(&homes, &wanted, &dir);
    assert!(rewritten(&wanted).is_empty());

    let edited = wanted.skills.get_mut("second").unwrap();
    edited.insert("notes/a.md".to_owned(), "b".to_owned());
    let changed = rewritten(&wanted);
    for home in [&homes.claude, &homes.codex] {
        assert_eq!(read(&home.join("skills/second/notes/a.md")), "b");
    }
    for path in &changed {
        assert!(
            path.starts_with("claude/skills/second") || path.starts_with("codex/skills/second")
        );
    }

    let first = homes.codex.join("skills/first");
    put(first.join("notes/a.md"), "by hand");
    put(homes.claude.join("skills/first/extra.md"), "by hand");
    let left = homes.claude.join("skills/second/scripts/old");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::remove_dir_all(homes.claude.join("skills/third")).unwrap();
    write(&homes, &wanted, &dir);
    assert_eq!(read(&first.join("notes/a.md")), "a");
    assert!(first.join("agents/openai.yaml").exists());
    assert!(homes.claude.join("skills/first/extra.md").exists() && left.exists());
    assert_eq!(read(&homes.claude.join("skills/third/notes/a.md")), "a");

    wanted.skills.remove("third");
    assert_eq!(rewritten(&wanted).len(), 4);
    for home in [&homes.claude, &homes.codex] {
        assert!(!home.join("skills/third").exists());
    }
}

#[test]
fn what_a_script_leaves_in_a_skill_stays_until_the_skill_goes_and_is_then_moved_aside() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let first = [("SKILL.md", "first"), ("scripts/old.py", "old")];
    write(&homes, &skill("review", &first), &dir);
    let folder = homes.claude.join("skills/review");
    put(folder.join("scripts/cache/run.pyc"), "made by the script");
    put(folder.join("SKILL.md"), "changed in place");
    put(folder.join("node_modules/other/SKILL.md"), "another skill");
    put(folder.join("node_modules/other/index.js"), "code");

    let second = [("SKILL.md", "second"), ("scripts/new.py", "new")];
    write(&homes, &skill("review", &second), &dir);
    assert_eq!(read(&folder.join("SKILL.md")), "second");
    assert_eq!(read(&folder.join("scripts/new.py")), "new");
    assert!(!folder.join("scripts/old.py").exists());
    assert_eq!(
        read(&folder.join("scripts/cache/run.pyc")),
        "made by the script"
    );
    assert!(folder.join("node_modules/other/index.js").exists());
    assert!(!folder.join("node_modules/other/SKILL.md").exists());

    write(&homes, &Blocks::default(), &dir);
    assert_eq!(listing(&homes.claude.join("skills")), Vec::<PathBuf>::new());
    let kept = texts(&homes.claude.join("kept"));
    let mut expected = ["another skill", "code", "made by the script"];
    expected.sort_unstable();
    assert_eq!(kept, expected);
    assert!(!homes.codex.join("skills/review").exists() && !homes.codex.join("kept").exists());
}

#[cfg(unix)]
#[test]
fn a_link_in_a_skill_stays_unless_it_leads_to_another_skill() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let blocks = skill("review", &[("SKILL.md", "ours"), ("scripts/run.sh", "run")]);
    write(&homes, &blocks, &dir);
    put(dir.join("data/table.csv"), "data");
    put(dir.join("others/deep/SKILL.md"), "another skill");
    let folder = homes.claude.join("skills/review");
    for name in ["data", "others"] {
        std::os::unix::fs::symlink(dir.join(name), folder.join(name)).unwrap();
    }
    put(dir.join("outside/run.sh"), "not ours");
    std::fs::remove_dir_all(folder.join("scripts")).unwrap();
    std::os::unix::fs::symlink(dir.join("outside"), folder.join("scripts")).unwrap();

    write(&homes, &blocks, &dir);
    assert!(folder.join("data/table.csv").exists() && !folder.join("others").exists());
    assert_eq!(read(&folder.join("scripts/run.sh")), "run");
    assert_eq!(read(&dir.join("outside/run.sh")), "not ours");
    assert_eq!(read(&dir.join("others/deep/SKILL.md")), "another skill");

    std::fs::remove_dir_all(folder.join("scripts")).unwrap();
    std::os::unix::fs::symlink(dir.join("outside"), folder.join("scripts")).unwrap();
    write(&homes, &Blocks::default(), &dir);
    assert!(!folder.exists());
    assert_eq!(read(&dir.join("outside/run.sh")), "not ours");
}

#[test]
fn a_tampered_file_list_never_removes_files_outside_the_skill() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    write(&homes, &skill("review", &[("SKILL.md", "ours")]), &dir);
    let (near, far) = (homes.claude.join("settings.json"), dir.join("far"));
    put(&near, "keep");
    put(&far, "keep");
    let files = json!({"instructions": [], "skills": {
        "review": ["../../settings.json", far, "", "..", "SKILL.md"]}});
    put(
        homes.claude.join(".meta-harness-files.json"),
        files.to_string(),
    );
    write(&homes, &Blocks::default(), &dir);
    assert_eq!(
        (read(&near), read(&far)),
        ("keep".to_owned(), "keep".to_owned())
    );
}

#[test]
fn a_folder_someone_made_is_never_replaced_by_a_skill_of_its_name() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let own = homes.claude.join("skills/review");
    put(own.join("SKILL.md"), "my own");
    put(own.join("notes.md"), "mine");
    let mut wanted = skill("review", &[("SKILL.md", "ours")]);
    wanted
        .skills
        .extend(skill("ship", &[("SKILL.md", "ship")]).skills);
    write(&homes, &wanted, &dir);
    assert_eq!(read(&own.join("SKILL.md")), "my own");
    assert_eq!(read(&homes.claude.join("skills/ship/SKILL.md")), "ship");
    assert_eq!(read(&homes.codex.join("skills/review/SKILL.md")), "ours");
    assert!(homes.refused_skills().keys().eq(["review"]));

    write(&homes, &Blocks::default(), &dir);
    assert_eq!(read(&own.join("notes.md")), "mine");
    assert!(homes.refused_skills().is_empty());

    put(own.join("SKILL.md"), "ours");
    write(&homes, &wanted, &dir);
    assert!(homes.refused_skills().is_empty());
    assert_eq!(read(&own.join("notes.md")), "mine");
}

#[test]
fn text_written_into_the_global_instructions_is_kept_and_shown_until_someone_answers() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    write(&homes, &blocks(), &dir);
    let file = homes.claude.join("CLAUDE.md");
    let shown = |blocks: &Blocks| {
        let mut report = ApplyReport {
            revision: 1,
            blocks: Vec::new(),
            newer: Vec::new(),
            values: BTreeMap::new(),
            deletes: BTreeMap::new(),
        };
        homes.report_written(&mut report, blocks);
        let states = report.blocks.into_iter().map(|entry| match entry.state {
            BlockState::Differs(change) => change,
            state => panic!("{state:?}"),
        });
        states.collect::<Vec<_>>()
    };
    let ours = read(&file);
    for _ in 0..2 {
        put(&file, format!("{ours}\nRemember the release day.\n"));
        write(&homes, &blocks(), &dir);
        assert_eq!(read(&file), ours);
    }
    let found = shown(&blocks());
    let [Change::Instruction { name, text }] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(text.as_deref(), Some("Remember the release day."));

    let mut taken = blocks();
    taken
        .instructions
        .insert(name.clone(), text.clone().unwrap());
    assert!(shown(&taken).is_empty());

    let mut choices = Choices {
        seen: found,
        ..Choices::default()
    };
    answered(&homes.take_answers(&mut choices, &blocks()));
    assert!(choices.seen.is_empty() && shown(&blocks()).is_empty());
    assert_eq!(texts(&homes.claude.join("kept")).len(), 1);

    let mut changed = blocks();
    changed
        .instructions
        .insert("Tone".to_owned(), "Dry.".to_owned());
    write(&homes, &changed, &dir);
    write(&homes, &Blocks::default(), &dir);
    assert!(!file.exists() && shown(&Blocks::default()).is_empty());
    put(&file, "Written while there were none.");
    write(&homes, &Blocks::default(), &dir);
    assert!(!file.exists());
    assert_eq!(shown(&Blocks::default()).len(), 1);
    let file = homes.codex.join("AGENTS.override.md");
    put(&file, "local");
    write(&homes, &blocks(), &dir);
    assert!(!file.exists());
    assert_eq!(texts(&homes.codex.join("kept")), ["local"]);
    assert!(shown(&blocks()).iter().any(|change| matches!(change,
        Change::Instruction { text: Some(text), .. } if text == "local")));
}

fn texts(root: &Path) -> Vec<String> {
    let files = listing(root).into_iter().map(|path| root.join(path));
    let mut texts: Vec<String> = files
        .filter(|path| path.is_file())
        .map(|path| read(&path))
        .collect();
    texts.sort();
    texts
}

#[test]
fn a_skill_or_file_renamed_only_in_case_is_there_under_its_new_name() {
    for (old, new, file) in [
        ("review", "Review", "notes.md"),
        ("Review", "review", "notes.md"),
        ("review", "review", "Notes.md"),
    ] {
        let dir = Dir::new();
        let homes = Homes::under(&dir.join("meta"));
        let files = |file| [("SKILL.md", "---\nname: review\n---\n"), (file, "a")];
        write(&homes, &skill(old, &files("notes.md")), &dir);
        write(&homes, &skill(new, &files(file)), &dir);
        for home in [&homes.claude, &homes.codex] {
            let there: Vec<PathBuf> = listing(&home.join("skills"));
            let wanted = [
                new.to_owned(),
                format!("{new}/SKILL.md"),
                format!("{new}/{file}"),
            ];
            let mut wanted = wanted.map(PathBuf::from).to_vec();
            wanted.sort();
            assert_eq!(there, wanted);
        }
    }
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_a_skill_or_its_file_is_replaced_by_the_real_one() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let text = "---\nname: example\n---\n";
    let blocks = skill("example", &[("SKILL.md", text)]);
    write(&homes, &blocks, &dir);
    let outside = dir.join("outside/SKILL.md");
    put(&outside, text);
    let folder = homes.claude.join("skills/example");
    for (link, target) in [
        (folder.clone(), dir.join("outside")),
        (folder.join("SKILL.md"), outside.clone()),
    ] {
        if link.is_dir() {
            std::fs::remove_dir_all(&link).unwrap();
        } else {
            std::fs::remove_file(&link).unwrap();
        }
        std::os::unix::fs::symlink(target, &link).unwrap();
        write(&homes, &blocks, &dir);
        assert!(!std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(read(&outside), text);
    }
}

fn listing(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path.clone());
            }
            found.push(path.strip_prefix(root).unwrap().to_path_buf());
        }
    }
    found.sort();
    found
}

#[cfg(unix)]
#[test]
fn a_linked_harness_home_or_skills_folder_is_replaced_and_nothing_outside_changes() {
    for link in ["harness", "home", "skills"] {
        let dir = Dir::new();
        let external = dir.join("external");
        put(external.join("example/sentinel"), "keep");
        let before = listing(&external);
        let homes = Homes::under(&dir.join("meta"));
        let harness = homes.claude.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(dir.join("meta")).unwrap();
        match link {
            "harness" => std::os::unix::fs::symlink(&external, &harness).unwrap(),
            "home" => {
                std::fs::create_dir(&harness).unwrap();
                std::os::unix::fs::symlink(&external, &homes.claude).unwrap();
            }
            _ => {
                std::fs::create_dir_all(&homes.claude).unwrap();
                std::os::unix::fs::symlink(&external, homes.claude.join("skills")).unwrap();
            }
        }
        let blocks = skill("example", &[("SKILL.md", "---\nname: example\n---\n")]);
        write(&homes, &blocks, &dir);

        assert_eq!(listing(&external), before, "link={link}");
        let real_folder = |path: PathBuf| std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
        assert!(
            real_folder(harness.clone())
                && real_folder(homes.claude.clone())
                && real_folder(homes.claude.join("skills"))
        );
        assert_eq!(
            read(&homes.claude.join("skills/example/SKILL.md")),
            "---\nname: example\n---\n"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_link_planted_at_the_temporary_name_is_never_written_through() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    std::fs::create_dir_all(&homes.codex).unwrap();
    let sentinel = dir.join("outside");
    put(&sentinel, "keep");
    let planted = homes.codex.join(".AGENTS.md.meta-harness-tmp");
    std::os::unix::fs::symlink(&sentinel, planted).unwrap();

    write(&homes, &blocks(), &dir);

    assert_eq!(read(&sentinel), "keep");
    assert_eq!(
        read(&homes.codex.join("AGENTS.md")),
        "Run the tests.\n\nWrite short sentences.\n"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_sign_out_of_codex_ends_the_login_it_shares_with_the_person() {
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let person = dir.join("person");
    let (own, linked) = (person.join("auth.json"), homes.codex.join("auth.json"));
    put(&own, "login");
    write(&homes, &Blocks::default(), &dir);
    let codex_signs_out = |answer: Result<(), String>| {
        let linked = linked.clone();
        async move {
            std::fs::remove_file(linked).unwrap();
            answer
        }
    };

    let failed = sign_out_codex(
        &homes.codex,
        &person,
        codex_signs_out(Err("offline".to_owned())),
    )
    .await;
    assert_eq!(failed, Err("offline".to_owned()));
    assert_eq!(read(&linked), "login");

    sign_out_codex(&homes.codex, &person, codex_signs_out(Ok(())))
        .await
        .unwrap();
    assert!(!own.exists());
    std::fs::write(&linked, "next login").unwrap();
    assert_eq!(read(&own), "next login");

    std::fs::remove_file(&linked).unwrap();
    std::fs::write(&linked, "a login of its own").unwrap();
    sign_out_codex(&homes.codex, &person, codex_signs_out(Ok(())))
        .await
        .unwrap();
    assert_eq!(read(&own), "next login");
    assert!(!linked.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn a_file_whose_name_is_no_text_does_not_stand_for_the_one_it_resembles() {
    use std::os::unix::ffi::OsStrExt;
    let dir = Dir::new();
    let homes = Homes::under(&dir.join("meta"));
    let name = "a\u{fffd}.md";
    let wanted = skill(
        "ship",
        &[("SKILL.md", "---\nname: ship\n---\n"), (name, "a")],
    );
    write(&homes, &wanted, &dir);
    let folder = homes.claude.join("skills/ship");
    let odd = folder.join(std::ffi::OsStr::from_bytes(b"a\xff.md"));
    std::fs::rename(folder.join(name), &odd).unwrap();
    write(&homes, &wanted, &dir);
    assert_eq!(read(&folder.join(name)), "a");
    assert!(odd.exists());
}
