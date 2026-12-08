use std::path::{Path, PathBuf};

use super::{Dir, put, read};
use crate::AcpAgent;
use crate::host::{Catalog, ProviderSkill, SlashCommand, catalog_of, write_settings};

fn home() -> Dir {
    let home = Dir::new();
    std::fs::create_dir(home.join("userdata")).unwrap();
    home
}

fn settings(home: &Path) -> PathBuf {
    home.join("userdata").join("settings.json")
}

fn agent() -> AcpAgent {
    AcpAgent {
        id: "scripted".to_owned(),
        command: PathBuf::from("/usr/bin/python3"),
        args: vec!["agent.py".to_owned()],
        models: vec!["scripted".to_owned()],
    }
}

#[test]
fn an_unreadable_settings_file_is_kept_and_reported() {
    for text in [
        "{not json",
        "[]",
        "null",
        r#"{"providerInstances":[]}"#,
        r#"{"providerInstances":"x"}"#,
    ] {
        let home = home();
        put(settings(&home), text);
        assert!(write_settings(&home, &[agent()]).is_err(), "{text}");
        assert_eq!(read(&settings(&home)), text);
    }
}

#[cfg(unix)]
#[test]
fn a_replaced_settings_file_stays_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let home = home();
    std::fs::write(settings(&home), r#"{"theme":"dark"}"#).unwrap();
    std::fs::set_permissions(settings(&home), std::fs::Permissions::from_mode(0o600)).unwrap();
    write_settings(&home, &[agent()]).unwrap();
    let mode = std::fs::metadata(settings(&home))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_provider_offers_the_commands_and_enabled_skills_of_the_folder_it_is_asked_about() {
    let config = serde_json::json!({"providers": [{
        "instanceId": "claudeAgent",
        "slashCommands": [{"name": "machine-wide"}],
        "skills": [],
        "workspaceSnapshots": [
            {"cwd": "/work/other", "slashCommands": [{"name": "elsewhere"}], "skills": []},
            {
                "cwd": "/work/app",
                "slashCommands": [{"name": "review", "description": "Review the diff"}],
                "skills": [
                    {"name": "deploy", "description": "Ship it", "path": "/skills/deploy", "enabled": true},
                    {"name": "retired", "path": "/skills/retired", "enabled": false},
                ],
            },
        ],
    }]});
    assert_eq!(
        catalog_of(&config, "/work/app", "claudeAgent"),
        Catalog {
            commands: vec![SlashCommand {
                name: "review".to_owned(),
                description: "Review the diff".to_owned(),
            }],
            skills: vec![ProviderSkill {
                name: "deploy".to_owned(),
                description: "Ship it".to_owned(),
            }],
        }
    );
    assert_eq!(
        catalog_of(&config, "/work/app", "otherAgent"),
        Catalog::default()
    );
}
