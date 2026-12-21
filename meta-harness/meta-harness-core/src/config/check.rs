use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use super::{MAX_TEXT, McpServer, check_server};

const OUTPUT: u64 = 64 * 1024;
const MAX_DIAGNOSTICS: usize = 100;

const PYTHON: &str = "import json, sys
source = sys.stdin.buffer.read()
try:
    compile(source, sys.argv[1], 'exec', dont_inherit=True)
except SyntaxError as error:
    print(json.dumps({'line': error.lineno or 1, 'column': error.offset, 'message': error.msg}))
except Exception as error:
    print(json.dumps({'line': 1, 'column': None, 'message': str(error)}))
";

const POWERSHELL: &str = "$errors = $null
$null = [System.Management.Automation.Language.Parser]::ParseInput([Console]::In.ReadToEnd(), [ref]$null, [ref]$errors)
foreach ($e in $errors) { [Console]::Out.WriteLine((@{line = $e.Extent.StartLineNumber; column = $e.Extent.StartColumnNumber; message = $e.Message} | ConvertTo-Json -Compress)) }
";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: u32,
    pub column: Option<u32>,
    pub message: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyntaxCheck {
    Checked(Vec<Diagnostic>),
    NotChecked(String),
}

#[derive(Clone)]
pub(crate) struct Checker {
    pub path: Option<OsString>,
    pub timeout: Duration,
}

pub(crate) struct Ran {
    pub success: bool,
    pub stdout: String,
    stderr: String,
}

impl Ran {
    fn or_failure(&self, program: &str, found: Vec<Diagnostic>) -> Vec<Diagnostic> {
        if self.success || !found.is_empty() {
            return found;
        }
        let message = self
            .stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .map_or_else(|| format!("{program} reported an error."), str::to_owned);
        vec![Diagnostic {
            line: 1,
            column: None,
            message,
        }]
    }
}

impl Checker {
    pub fn from_env() -> Self {
        Self {
            path: std::env::var_os("PATH"),
            timeout: Duration::from_secs(10),
        }
    }

    pub async fn check(&self, file: &str, text: &str, mcp_server: bool) -> SyntaxCheck {
        if text.len() > MAX_TEXT || text.contains('\0') {
            return SyntaxCheck::NotChecked(format!(
                "Meta-Harness checks text of at most {MAX_TEXT} bytes without NUL characters."
            ));
        }
        let extension = Path::new(file)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let checked = match extension.as_str() {
            "json" if mcp_server => Ok(mcp(text)),
            "json" => Ok(json(text)),
            "py" => self.python(file, text).await,
            "js" => self.javascript(text, &["commonjs", "module"]).await,
            "cjs" => self.javascript(text, &["commonjs"]).await,
            "mjs" => self.javascript(text, &["module"]).await,
            "sh" | "bash" => self.shell(text).await,
            "ps1" => self.powershell(text).await,
            _ => Err(
                "Meta-Harness checks Python, JavaScript, shell, PowerShell and JSON files."
                    .to_owned(),
            ),
        };
        match checked {
            Ok(mut diagnostics) => {
                diagnostics.truncate(MAX_DIAGNOSTICS);
                SyntaxCheck::Checked(diagnostics)
            }
            Err(reason) => SyntaxCheck::NotChecked(reason),
        }
    }

    async fn python(&self, file: &str, text: &str) -> Result<Vec<Diagnostic>, String> {
        let name = Path::new(file)
            .file_name()
            .map_or_else(|| file.to_owned(), |n| n.to_string_lossy().into_owned());
        let ran = self
            .run("python3", &["-I", "-S", "-B", "-c", PYTHON, &name], text)
            .await?;
        Ok(ran.or_failure("python3", json_lines(&ran.stdout)))
    }

    async fn javascript(&self, text: &str, kinds: &[&str]) -> Result<Vec<Diagnostic>, String> {
        let mut reports = Vec::new();
        for kind in kinds {
            let input = format!("--input-type={kind}");
            let ran = self.run("node", &["--check", &input], text).await?;
            let found = ran.or_failure("node", node(&ran.stderr));
            if found.is_empty() {
                return Ok(found);
            }
            reports.push(found);
        }
        let outside =
            |found: &&Vec<Diagnostic>| found.iter().any(|d| d.message.contains("outside a module"));
        Ok(reports
            .iter()
            .find(|found| !outside(found))
            .or(reports.first())
            .cloned()
            .unwrap_or_default())
    }

    async fn shell(&self, text: &str) -> Result<Vec<Diagnostic>, String> {
        let ran = self.run("bash", &["-n"], text).await?;
        let found = ran
            .stderr
            .lines()
            .filter_map(|line| {
                let (_, rest) = line.split_once(": line ")?;
                let (number, message) = rest.split_once(": ")?;
                Some(Diagnostic {
                    line: number.parse().ok()?,
                    column: None,
                    message: message.to_owned(),
                })
            })
            .collect();
        Ok(ran.or_failure("bash", found))
    }

    async fn powershell(&self, text: &str) -> Result<Vec<Diagnostic>, String> {
        let ran = self
            .run(
                "pwsh",
                &[
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    POWERSHELL,
                ],
                text,
            )
            .await?;
        Ok(ran.or_failure("pwsh", json_lines(&ran.stdout)))
    }

    fn find(&self, program: &str) -> Option<PathBuf> {
        let name = match program {
            "npm" if cfg!(windows) => "npm.cmd".to_owned(),
            _ => format!("{program}{}", std::env::consts::EXE_SUFFIX),
        };
        std::env::split_paths(self.path.as_ref()?)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(&name))
            .find(|candidate| candidate.is_file())
    }

    pub fn command(&self, program: &str) -> Result<Command, String> {
        let binary = self
            .find(program)
            .ok_or_else(|| format!("{program} is not installed on this agent host."))?;
        let mut command = Command::new(binary);
        command.envs(self.path.as_ref().map(|path| ("PATH", path)));
        Ok(command)
    }

    async fn run(&self, program: &str, args: &[&str], text: &str) -> Result<Ran, String> {
        let mut command = self.command(program)?;
        command
            .args(args)
            .env_clear()
            .env("LC_ALL", "C")
            .current_dir(std::env::temp_dir());
        for kept in ["HOME", "SYSTEMROOT"] {
            if let Some(value) = std::env::var_os(kept) {
                command.env(kept, value);
            }
        }
        self.finish(command, program, text, OUTPUT).await
    }

    pub async fn finish(
        &self,
        mut command: Command,
        program: &str,
        text: &str,
        limit: u64,
    ) -> Result<Ran, String> {
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("Could not start {program}: {e}"))?;
        let mut running = Running::of(&child);
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(format!("Could not talk to {program}."));
        };
        let text = text.as_bytes();
        let finished = tokio::time::timeout(self.timeout, async move {
            let feed = async move {
                let _ = stdin.write_all(text).await;
                drop(stdin);
            };
            async fn read(stream: impl tokio::io::AsyncRead + Unpin, limit: u64) -> String {
                let mut bytes = Vec::new();
                let _ = stream.take(limit).read_to_end(&mut bytes).await;
                String::from_utf8_lossy(&bytes).into_owned()
            }
            let ((), stdout, stderr) = tokio::join!(feed, read(stdout, limit), read(stderr, limit));
            let success = child.wait().await.is_ok_and(|status| status.success());
            Ran {
                success,
                stdout,
                stderr,
            }
        })
        .await;
        if finished.is_ok() {
            running.pid = None;
        }
        finished.map_err(|_| {
            format!(
                "The check took longer than {} seconds and was stopped.",
                self.timeout.as_secs_f32()
            )
        })
    }
}

struct Running {
    pid: Option<u32>,
    _tree: Option<crate::platform::Tree>,
}

impl Running {
    fn of(child: &tokio::process::Child) -> Self {
        let pid = child.id();
        Self {
            pid,
            _tree: pid.and_then(crate::platform::hold_tree),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(pid) = self.pid {
            crate::platform::kill(pid);
        }
    }
}

fn json_lines(output: &str) -> Vec<Diagnostic> {
    output
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn node(stderr: &str) -> Vec<Diagnostic> {
    let lines: Vec<&str> = stderr.lines().collect();
    let Some(at) = lines.iter().position(|line| line.starts_with("[stdin]:")) else {
        return Vec::new();
    };
    let line = lines[at]
        .trim_start_matches("[stdin]:")
        .parse()
        .unwrap_or(1);
    let column = lines
        .get(at + 2)
        .and_then(|caret| caret.find('^'))
        .and_then(|index| u32::try_from(index + 1).ok());
    let message = lines
        .iter()
        .skip(at + 3)
        .find(|text| {
            text.split_once(": ")
                .is_some_and(|(name, _)| name.ends_with("Error") && !name.contains(' '))
        })
        .map_or("JavaScript could not parse this file.", |text| text.trim());
    vec![Diagnostic {
        line,
        column,
        message: message.to_owned(),
    }]
}

fn json(text: &str) -> Vec<Diagnostic> {
    match serde_json::from_str::<serde::de::IgnoredAny>(text) {
        Ok(_) => Vec::new(),
        Err(error) => vec![parse_error(&error)],
    }
}

fn mcp(text: &str) -> Vec<Diagnostic> {
    match serde_json::from_str::<McpServer>(text) {
        Ok(server) => check_server(&server)
            .err()
            .map(|message| Diagnostic {
                line: 1,
                column: None,
                message,
            })
            .into_iter()
            .collect(),
        Err(error) => vec![parse_error(&error)],
    }
}

fn parse_error(error: &serde_json::Error) -> Diagnostic {
    let line = u32::try_from(error.line()).unwrap_or(u32::MAX).max(1);
    let column = u32::try_from(error.column()).ok().filter(|c| *c > 0);
    let text = error.to_string();
    let suffix = format!(" at line {} column {}", error.line(), error.column());
    Diagnostic {
        line,
        column,
        message: text.strip_suffix(&suffix).unwrap_or(&text).to_owned(),
    }
}
