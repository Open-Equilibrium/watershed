#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::process::Command;

struct Prefix(PathBuf);

impl Drop for Prefix {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Prefix {
    fn new() -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("meta-pass-on-{:016x}", u64::from_le_bytes(random));
        let prefix = std::env::temp_dir().join(name);
        for bin in ["bin", "versions/1.4.0_1/bin", "versions/1.5.0_1/bin"] {
            std::fs::create_dir_all(prefix.join(bin)).unwrap();
        }
        let prefix = Self(prefix.canonicalize().unwrap());
        for name in ["meta", "liq"] {
            let launcher = env!("CARGO_BIN_EXE_meta-harness-launcher");
            std::fs::copy(launcher, prefix.program("bin", name)).unwrap();
        }
        for folder in ["1.4.0_1", "1.5.0_1"] {
            std::fs::write(
                prefix.0.join("versions").join(folder).join("bundle-info"),
                "",
            )
            .unwrap();
        }
        prefix
    }

    fn program(&self, bin: &str, name: &str) -> PathBuf {
        let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        self.0.join(bin).join(name)
    }

    fn select(&self, folder: &str) {
        let state = format!(r#"{{"current":"{folder}"}}"#);
        std::fs::write(self.0.join("versions/state.json"), state).unwrap();
    }

    fn run(&self, name: &str, args: &[&str]) -> (Option<i32>, String) {
        let program = self.program("bin", name);
        let ran = Command::new(program).args(args).output().unwrap();
        let said = [ran.stdout, ran.stderr].concat();
        (ran.status.code(), String::from_utf8(said).unwrap())
    }
}

#[test]
fn a_command_goes_to_the_program_of_its_name_in_the_selected_version() {
    let prefix = Prefix::new();
    for name in ["meta", "liq"] {
        let (code, said) = prefix.run(name, &["status"]);
        assert_eq!(code, Some(1));
        assert!(said.contains("Install it again"), "{said}");
    }
    for folder in ["1.4.0_1", "1.5.0_1"] {
        for name in ["meta", "liq"] {
            let bin = format!("versions/{folder}/bin");
            std::fs::copy(prefix.program("bin", name), prefix.program(&bin, name)).unwrap();
        }
    }
    for folder in ["1.4.0_1", "1.5.0_1", "1.4.0_1"] {
        prefix.select(folder);
        for name in ["meta", "liq"] {
            let (code, said) = prefix.run(name, &["status"]);
            assert_eq!(code, Some(1));
            let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            let version: PathBuf = ["versions", folder, "bin", &file].iter().collect();
            let expected = format!("{} is not an installed", version.display());
            assert!(
                said.contains(&expected) && !said.contains(r"\\?\"),
                "{said}"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn arguments_environment_input_and_the_exit_code_pass_unchanged() {
    use std::os::unix::fs::PermissionsExt;
    let prefix = Prefix::new();
    prefix.select("1.4.0_1");
    for (name, code, input) in [("meta", 5, ""), ("liq", 6, "cat")] {
        let version = prefix.program("versions/1.4.0_1/bin", name);
        let script = format!(
            "#!/bin/sh\nprintf '%s,' {name} \"$@\" >&2\nprintf %s \"$TOLD\"\n{input}\nexit {code}\n"
        );
        std::fs::write(&version, script).unwrap();
        std::fs::set_permissions(&version, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let ran = prefix.run("meta", &["run", "two words", ""]);
    assert_eq!(ran, (Some(5), "meta,run,two words,,".to_owned()));
    let ran = prefix.run("liq", &["launch", "serve"]);
    assert_eq!(ran, (Some(6), "liq,launch,serve,".to_owned()));
    let served = (Some(5), "meta,launch,serve,".to_owned());
    assert_eq!(prefix.run("meta", &["serve"]), served);
    let asked = prefix.0.join("asked");
    std::fs::write(&asked, "first\nlast").unwrap();
    let passed = Command::new(prefix.program("bin", "liq"))
        .env("TOLD", "of the thread, ")
        .stdin(std::fs::File::open(&asked).unwrap())
        .output()
        .unwrap();
    assert_eq!(passed.stdout, b"of the thread, first\nlast");
    let state = prefix.0.join("versions/state.json");
    let interrupted = r#"{"current":"1.4.0_1",
        "update":{"to":"1.5.0_1","home":"/","databases":[],"phase":"copying"}}"#;
    std::fs::write(&state, interrupted).unwrap();
    let status = (Some(5), "meta,status,".to_owned());
    assert_eq!(prefix.run("meta", &["status"]), status);
    assert_eq!(std::fs::read_to_string(&state).unwrap(), interrupted);
    assert_eq!(prefix.run("meta", &["serve"]), served);
    let ended = std::fs::read_to_string(&state).unwrap();
    let ended: serde_json::Value = serde_json::from_str(&ended).unwrap();
    assert_eq!(
        (&ended["current"], ended.get("update")),
        (&"1.4.0_1".into(), None)
    );
    assert_eq!(prefix.run("meta", &["status"]), status);
}
