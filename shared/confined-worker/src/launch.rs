use crate::Failure;
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub(crate) const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confinement {
    Seatbelt,
    #[cfg(any(test, feature = "unconfined-for-tests"))]
    UnconfinedForTests,
}

impl Confinement {
    pub fn token(self) -> &'static str {
        match self {
            Self::Seatbelt => "seatbelt",
            #[cfg(any(test, feature = "unconfined-for-tests"))]
            Self::UnconfinedForTests => "unconfined-for-tests",
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "seatbelt" => Some(Self::Seatbelt),
            #[cfg(any(test, feature = "unconfined-for-tests"))]
            "unconfined-for-tests" => Some(Self::UnconfinedForTests),
            _ => None,
        }
    }

    pub fn from_args(args: &mut impl Iterator<Item = String>) -> Option<Self> {
        let flag = args.next();
        let token = args.next();
        token
            .filter(|_| flag.as_deref() == Some("--confinement"))
            .and_then(|token| Self::from_token(&token))
    }
}

pub struct Launch<'a> {
    pub program: &'a Path,
    pub profile: &'a str,
    pub confinement: Confinement,
    pub flag: Option<&'a str>,
    pub stderr: Stdio,
    pub max_response: usize,
}

impl Launch<'_> {
    pub(crate) fn spawn(self) -> Result<Child, Failure> {
        let program = resolved(self.program)?;
        let mut command = Command::new(&program);
        if self.confinement == Confinement::Seatbelt {
            check_launcher()?;
            let folder = program.parent().unwrap_or(Path::new("/"));
            command = Command::new(SANDBOX_EXEC);
            command
                .args(["-p", self.profile, "-D"])
                .arg(format!("WORKER={}", program.display()))
                .arg("-D")
                .arg(format!("FOLDER={}", folder.display()))
                .arg(&program);
        }
        command.arg("--confinement").arg(self.confinement.token());
        command
            .args(self.flag)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(self.stderr)
            .spawn()
            .map_err(|error| Failure::NotStarted(format!("the worker did not start: {error}")))
    }
}

pub fn shipped_program(executable: &Path, folder: &str, name: &str) -> Result<PathBuf, Failure> {
    let directory = executable.parent().unwrap_or(Path::new(""));
    let contents = directory.parent().unwrap_or(Path::new(""));
    let bundle = contents.parent();
    if directory.ends_with("Contents/MacOS")
        && bundle.and_then(Path::extension) == Some(OsStr::new("app"))
    {
        let program = contents.join(folder).join(name);
        if program.is_file() {
            return Ok(program);
        }
        let missing = format!("{name} is missing from {}", program.display());
        return Err(Failure::NotStarted(missing));
    }
    let profile = directory.parent().filter(|_| directory.ends_with("deps"));
    Ok(profile.unwrap_or(directory).join(name))
}

pub fn resolved(program: &Path) -> Result<PathBuf, Failure> {
    program
        .canonicalize()
        .map_err(|error| Failure::NotStarted(format!("the worker is unavailable: {error}")))
}

#[cfg(target_os = "macos")]
fn check_launcher() -> Result<(), Failure> {
    use std::os::unix::fs::MetadataExt;
    let refused = |reason: String| Failure::NotStarted(format!("the Seatbelt launcher {reason}"));
    let metadata = std::fs::symlink_metadata(SANDBOX_EXEC)
        .map_err(|error| refused(format!("is unavailable: {error}")))?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(refused(
            "must be a root-owned file that others cannot write".into(),
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn check_launcher() -> Result<(), Failure> {
    let missing = "Seatbelt confinement exists only on macOS";
    Err(Failure::NotStarted(missing.into()))
}

#[cfg(test)]
mod tests {
    use super::shipped_program;

    #[test]
    fn a_worker_is_found_in_its_folder_of_the_bundle_or_in_the_cargo_profile_and_never_falls_back()
    {
        let root = std::env::temp_dir().join(format!("confined-locate-{}", std::process::id()));
        let (contents, debug) = (root.join("Liquid.app/Contents"), root.join("debug"));
        let (liquid, helpers) = (contents.join("MacOS/Liquid"), contents.join("Helpers"));
        for folder in ["MacOS", "Helpers"] {
            std::fs::create_dir_all(contents.join(folder)).unwrap();
        }
        std::fs::write(contents.join("MacOS/worker"), b"").unwrap();
        assert!(shipped_program(&liquid, "Helpers", "worker").is_err());
        std::fs::write(helpers.join("worker"), b"").unwrap();
        for (executable, folder) in [
            (liquid, &helpers),
            (debug.join("deps/liquid_core-1a2b"), &debug),
            (debug.join("liquid"), &debug),
        ] {
            let found = shipped_program(&executable, "Helpers", "worker").unwrap();
            assert_eq!(found, folder.join("worker"));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
