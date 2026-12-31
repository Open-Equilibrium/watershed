use meta_harness_core::{NewAgent, Permissions, remote};

use crate::args::{folder, given, model, permissions};
use crate::{USAGE, print};

pub async fn agent(host: &remote::Host, args: &[&str]) -> Result<(), String> {
    match args {
        ["list"] => print(&host.agents().await?),
        ["create", name, rest @ ..] => {
            let agent = host.agent_create(new_agent(name, rest)?).await?;
            println!(
                "Created agent {}; its memory folder is {}.",
                agent.name,
                agent.memory.display()
            );
            Ok(())
        }
        ["remove", name] => {
            let memory = host.agent_remove(name).await?;
            println!(
                "Removed agent {name} and its Automations; its memory stays in {}.",
                memory.display()
            );
            Ok(())
        }
        _ => Err(format!("unknown agent command\n{USAGE}")),
    }
}

fn new_agent(name: &str, args: &[&str]) -> Result<NewAgent, String> {
    let valued = ["--project", "--model", "--permissions", "--instructions"];
    let given = given("meta agent create", args, &valued, &[])?;
    let [] = given.words("takes one name")?;
    let root = given.one("--project")?.map(folder).transpose()?;
    let model = given.one("--model")?.map(model).transpose()?;
    Ok(NewAgent {
        name: Some(name.to_owned()),
        root: root.ok_or("meta agent create needs --project PATH")?,
        model: model.ok_or("meta agent create needs --model INSTANCE/MODEL")?,
        permissions: given
            .one("--permissions")?
            .map_or(Ok(Permissions::Supervised), permissions)?,
        instructions: given.one("--instructions")?.unwrap_or_default().to_owned(),
        request: None,
        thread: None,
        set: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use meta_harness_core::Permissions;

    use super::new_agent;

    #[test]
    fn an_agent_needs_a_project_and_a_model_and_asks_for_approval_by_default() {
        let project = std::env::temp_dir();
        let project = project.to_str().unwrap();
        let agent = new_agent("bot", &["--project", project, "--model", "codex/gpt-6.1"]).unwrap();
        assert_eq!(agent.permissions, Permissions::Supervised);
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        for wrong in [
            &["--model", "codex/gpt-6.1"][..],
            &["--project", project, "--model", "gpt"],
            &["--project", file, "--model", "codex/gpt-6.1"],
            &["--project"],
            &[
                "--project",
                "/nonexistent-folder",
                "--model",
                "codex/gpt-6.1",
            ],
            &[
                "--project",
                project,
                "--model",
                "codex/gpt-6.1",
                "--permissions",
                "root",
            ],
            &["--bogus"],
        ] {
            assert!(new_agent("bot", wrong).is_err(), "{wrong:?}");
        }
        for (flag, diagnostic) in [
            (
                "--project",
                "meta agent create misses a value after --project",
            ),
            ("--bogus", "meta agent create does not take --bogus"),
        ] {
            let error = new_agent("bot", &[flag]).unwrap_err();
            assert!(error.starts_with(diagnostic), "{error}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_project_whose_real_path_is_not_utf8_is_refused() {
        let dir = crate::testing::Dir::new();
        let odd = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"odd-\xff");
        std::fs::create_dir(dir.join(odd)).unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(dir.join(odd), &link).unwrap();
        let args = [
            "--project",
            link.to_str().unwrap(),
            "--model",
            "codex/gpt-6.1",
        ];
        let error = new_agent("bot", &args).unwrap_err();
        assert!(error.contains("UTF-8"), "{error}");
    }
}
