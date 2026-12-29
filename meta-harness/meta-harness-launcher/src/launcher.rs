use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::time::timeout;

use crate::copies;
use crate::home;
use crate::installation::{
    Before, Held, Installation, Locked, Outcome, Phase, State, Update, version_of,
};
use crate::message::{FromVersion, ToVersion};

const INTERRUPTED: &str = "The update was interrupted.";
pub(crate) const AS_BEFORE: &str = " The databases are as they were before the update.";
const HOME_TRIES: Duration = Duration::from_millis(50);
const LAST_WORDS: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub stop: Duration,
    pub settle: Duration,
    pub trial: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            stop: Duration::from_secs(25),
            settle: Duration::from_secs(60),
            trial: Duration::from_secs(300),
        }
    }
}

pub struct Launcher<C> {
    pub installation: Installation,
    pub command: C,
    pub limits: Limits,
}

impl<C: Fn(&str, &str) -> Result<Command, String>> Launcher<C> {
    pub async fn run(&self, stop: impl Future<Output = ()>) -> Result<i32, String> {
        let mut stop = std::pin::pin!(stop);
        let mut version = tokio::select! {
            () = &mut stop => return Ok(0),
            started = self.recover() => started?,
        };
        loop {
            let heard = tokio::select! {
                () = &mut stop => {
                    version.stop(self.limits.stop).await;
                    return Ok(0);
                }
                heard = version.next() => heard,
            };
            let begun = match heard {
                Heard::Said(FromVersion::Update {
                    to,
                    home,
                    databases,
                }) => self.begin(to, home, databases),
                Heard::Said(FromVersion::Back { home }) => self.begin_back(&home),
                Heard::Said(_) => continue,
                Heard::Ended(code) => return Ok(code),
            };
            match begun {
                Err(reason) => version.say(&ToVersion::Refused { reason }).await,
                Ok((held, state)) => {
                    version.stop(self.limits.stop).await;
                    version = match self.change(&held, state, stop.as_mut()).await? {
                        Some(version) => version,
                        None => return Ok(0),
                    };
                }
            }
        }
    }

    async fn recover(&self) -> Result<Running, String> {
        let mut state = self.state()?;
        if state.update.is_some() {
            let held = Arc::new(self.installation.hold()?);
            state = self.state()?;
            self.go_back(&held, &mut state, INTERRUPTED.to_owned())
                .await?;
            return self.start_and_clear(&held, &state);
        }
        self.start(&state.current, "serve")
    }

    fn state(&self) -> Result<State, String> {
        self.installation
            .state()?
            .ok_or_else(|| "No Meta-Harness version is installed. Install it again.".to_owned())
    }

    fn start(&self, folder: &str, verb: &str) -> Result<Running, String> {
        let folder_lock = self.installation.running(folder)?;
        Running::start((self.command)(folder, verb)?, folder_lock)
            .map_err(|e| format!("Could not start Meta-Harness {}: {e}", version_of(folder)))
    }

    fn begin(
        &self,
        to: String,
        home: PathBuf,
        databases: Vec<PathBuf>,
    ) -> Result<(Arc<Held>, State), String> {
        let held = self.installation.hold()?;
        let mut state = self.state()?;
        held.check_version(&to)?;
        if to == state.current {
            return Err(format!("Meta-Harness {} runs already.", version_of(&to)));
        }
        for folder in databases.iter().chain([&home]) {
            copies::check(folder)?;
        }
        home::check_home(&home)?;
        let databases = copies::once_each(databases);
        if !databases.contains(&home) {
            return Err("The backup must include the service home.".to_owned());
        }
        state.update = Some(Update {
            to,
            home,
            databases,
            phase: Phase::Copying,
            copied: Vec::new(),
            returning: 0,
            failed: None,
            stuck: None,
        });
        state.last = None;
        state.before = None;
        held.record(&state)?;
        Ok((Arc::new(held), state))
    }

    fn begin_back(&self, home: &Path) -> Result<(Arc<Held>, State), String> {
        let held = self.installation.hold()?;
        let state = held.begin_back(home)?;
        Ok((Arc::new(held), state))
    }

    async fn change(
        &self,
        held: &Arc<Held>,
        mut state: State,
        mut stop: Pin<&mut impl Future<Output = ()>>,
    ) -> Result<Option<Running>, String> {
        let mut trial = None;
        let tried = tokio::select! {
            () = &mut stop => None,
            tried = self.try_out(held, &mut state, &mut trial) => Some(tried),
        };
        if tried == Some(Ok(())) {
            held.clear("");
            return Ok(trial);
        }
        if let Some(version) = trial {
            version.stop(self.limits.stop).await;
        }
        let Some(Err(failed)) = tried else {
            return Ok(None);
        };
        tokio::select! {
            () = &mut stop => return Ok(None),
            back = self.go_back(held, &mut state, failed) => back?,
        }
        self.start_and_clear(held, &state).map(Some)
    }

    fn start_and_clear(&self, held: &Held, state: &State) -> Result<Running, String> {
        let version = self.start(&state.current, "serve")?;
        held.clear("");
        Ok(version)
    }

    async fn try_out(
        &self,
        held: &Arc<Held>,
        state: &mut State,
        trial: &mut Option<Running>,
    ) -> Result<(), String> {
        let new = state.update.as_ref();
        new.filter(|update| update.phase == Phase::Copying)
            .ok_or(INTERRUPTED)?;
        self.settle(state).await?;
        let update = state.update.as_mut().ok_or(INTERRUPTED)?;
        let folders = update.databases.clone();
        let home = update.home.clone();
        let home_lock = self.hold_home(&home).await?;
        self.installation.reserve(&home, &[])?;
        let prefix = self.installation.prefix().to_owned();
        let copy = move || copies::copy(&folders, &prefix).map(|copied| (copied, home_lock));
        let (copied, home_lock) = holding(held, copy).await?;
        update.copied = copied;
        update.phase = Phase::Trying;
        let to = update.to.clone();
        held.record(state)?;
        drop(home_lock);
        let version = trial.insert(self.start(&to, "try")?);
        let mut makes = Vec::new();
        let tried = async {
            version.until(&FromVersion::Prepared).await?;
            let update = state.update.as_ref().ok_or(INTERRUPTED)?;
            let reservation = self.installation.reserved(&update.home)?;
            makes = reservation.map_or_else(Vec::new, |reservation| reservation.makes);
            if makes.is_empty() {
                return Err("it did not say which databases it changes.".to_owned());
            }
            enter(held, state, Phase::Begun)?;
            version.say(&ToVersion::Open).await;
            version.until(&FromVersion::Ready).await
        };
        let named = version_of(&to);
        timeout(self.limits.trial, tried)
            .await
            .map_err(|_| format!("Meta-Harness {named} did not start in time."))?
            .map_err(|reason| format!("Meta-Harness {named} did not start: {reason}"))?;
        let home = state.update.as_ref().ok_or(INTERRUPTED)?.home.clone();
        end(held, state, Some(makes), None)?;
        let _ = home::release(&home);
        Ok(())
    }

    async fn go_back(
        &self,
        held: &Arc<Held>,
        state: &mut State,
        failed: String,
    ) -> Result<(), String> {
        let back = self.put_back(held, state, failed).await;
        if let Err(reason) = &back
            && let Ok(mut noted) = self.state()
            && let Some(update) = &mut noted.update
        {
            update.stuck = Some(reason.clone());
            let _ = held.record(&noted);
        }
        back
    }

    async fn put_back(
        &self,
        held: &Arc<Held>,
        state: &mut State,
        failed: String,
    ) -> Result<(), String> {
        let update = state.update.as_mut().ok_or(INTERRUPTED)?;
        let failed = Some(update.failed.get_or_insert(failed).clone());
        let Some(mut reservation) = self.installation.reserved(&update.home)? else {
            if update.phase == Phase::Copying {
                let failed = failed.map(|failed| format!("{failed}{AS_BEFORE}"));
                return end(held, state, None, failed);
            }
            let trial = home::reservation_file(&update.home);
            let (to, before) = (version_of(&update.to), version_of(&state.current));
            let untouched = update.returning == 0
                || copies::check_owner(&update.databases, self.installation.prefix())
                    .and_then(|()| copies::check_whole(&update.copied, 0))
                    .is_ok();
            if !untouched {
                return Err(format!(
                    "{} no longer names this installation, and some databases may already be those \
                     from before the update, so nothing was changed or started. Copy {} to a safe \
                     place, run `meta uninstall`, which keeps the data, and install Meta-Harness \
                     {to} again, or {before} if {to} refuses the data.",
                    trial.display(),
                    update.home.display()
                ));
            }
            let failed = failed.map(|failed| {
                format!(
                    "{failed} {} no longer names this installation, so nothing was put back: the \
                     databases stay as they are, and Meta-Harness {to} stays with them. If it \
                     refuses them, run `meta uninstall`, which keeps the data, and install \
                     {before} again.",
                    trial.display()
                )
            });
            return end(held, state, Some(Vec::new()), failed);
        };
        let returned = failed.as_ref().map(|failed| format!("{failed}{AS_BEFORE}"));
        let update = update.clone();
        let trial = home::reservation_file(&update.home);
        let advise = |reason| {
            format!(
                "{reason} Nothing starts until the data is back, and each start tries again. If \
                 this cannot be solved, delete {}: then nothing more is put back, and the next \
                 start goes on with the databases as they are or says what to do.",
                trial.display()
            )
        };
        let mut opened = update.phase != Phase::Copying;
        let mut home_lock = None;
        if update.phase == Phase::Trying {
            home_lock = Some(self.hold_home(&update.home).await?);
            reservation = self
                .installation
                .reserved(&update.home)?
                .unwrap_or(reservation);
            opened = !reservation.makes.is_empty();
        }
        if !opened {
            for folder in &update.databases {
                let _ = copies::discard(folder);
            }
            home::release(&update.home)?;
            return end(held, state, None, returned);
        }
        if update.phase == Phase::Begun {
            held.record(state)?;
            if self.ask(&update.to, "undo", &update.home).await.is_err() {
                return end(held, state, Some(reservation.makes), failed);
            }
        }
        let mut copied = update.copied.clone();
        copied.retain(|file| copies::is_made(&update.home, file, &reservation.makes));
        if update.phase != Phase::GoingBack {
            copies::check_whole(&copied, 0).map_err(advise)?;
            enter(held, state, Phase::GoingBack)?;
        }
        drop(home_lock);
        self.settle(state).await?;
        let home = update.home.clone();
        let home_lock = self.hold_home(&home).await?;
        let (notes, mut noted) = (Arc::clone(held), state.clone());
        let _home_lock = holding(held, move || {
            copies::put_back(
                &update.home,
                &update.databases,
                &copied,
                &reservation.makes,
                update.returning,
                |returning| {
                    noted.update.as_mut().ok_or(INTERRUPTED)?.returning = returning;
                    notes.record(&noted)
                },
            )
            .map(|()| home_lock)
        })
        .await
        .map_err(advise)?;
        end(held, state, None, returned)?;
        home::release(&home)
    }

    async fn hold_home(&self, home: &Path) -> Result<Locked, String> {
        let limit = Instant::now() + self.limits.settle;
        loop {
            if let Some(lock) = home::hold(home)? {
                return Ok(lock);
            }
            if Instant::now() >= limit {
                return Err(format!(
                    "Another Meta-Harness service runs on {}. Stop it, then start this one again.",
                    home.display()
                ));
            }
            tokio::time::sleep(HOME_TRIES).await;
        }
    }

    async fn settle(&self, state: &State) -> Result<(), String> {
        let folder = &state.current;
        let home = &state.update.as_ref().ok_or(INTERRUPTED)?.home;
        self.ask(folder, "settle", home).await.map_err(|()| {
            format!(
                "Meta-Harness {} did not stop completely. End its T3 or restart the computer.",
                version_of(folder)
            )
        })
    }

    async fn ask(&self, folder: &str, verb: &str, home: &Path) -> Result<(), ()> {
        let ended = (self.command)(folder, verb)
            .map_err(drop)?
            .arg("--home")
            .arg(home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .kill_on_drop(true)
            .status();
        match timeout(self.limits.settle, ended).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            _ => Err(()),
        }
    }
}

fn enter(held: &Held, state: &mut State, phase: Phase) -> Result<(), String> {
    state.update.as_mut().ok_or(INTERRUPTED)?.phase = phase;
    held.record(state)
}

fn end(
    held: &Held,
    state: &mut State,
    kept: Option<Vec<String>>,
    failed: Option<String>,
) -> Result<(), String> {
    let mut ended = state.clone();
    let update = ended.update.take().ok_or(INTERRUPTED)?;
    ended.last = Some(Outcome {
        to: version_of(&update.to).to_owned(),
        kept: kept.is_some(),
        failed,
    });
    if let Some(makes) = kept {
        ended.previous = Some(std::mem::replace(&mut ended.current, update.to));
        ended.before = (!makes.is_empty()).then_some(Before {
            home: update.home,
            databases: update.databases,
            copied: update.copied,
            makes,
        });
    }
    held.record(&ended)?;
    *state = ended;
    Ok(())
}

pub(crate) async fn holding<T: Send + 'static>(
    held: &Arc<Held>,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let held = Arc::clone(held);
    tokio::task::spawn_blocking(move || {
        let done = work();
        drop(held);
        done
    })
    .await
    .map_err(|e| e.to_string())?
}

enum Heard {
    Said(FromVersion),
    Ended(i32),
}

pub(crate) struct Running {
    child: Child,
    input: Option<ChildStdin>,
    output: Lines<BufReader<ChildStdout>>,
    _folder: Locked,
}

impl Running {
    pub(crate) fn start(mut command: Command, folder: Locked) -> std::io::Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take();
        let output = child.stdout.take().expect("the output is a pipe");
        Ok(Self {
            child,
            input,
            output: BufReader::new(output).lines(),
            _folder: folder,
        })
    }

    async fn next(&mut self) -> Heard {
        loop {
            let line = tokio::select! {
                line = self.output.next_line() => line,
                _ = self.child.wait() => {
                    let last = timeout(LAST_WORDS, self.output.next_line()).await;
                    last.unwrap_or(Ok(None))
                }
            };
            let Ok(Some(line)) = line else {
                return Heard::Ended(self.ended().await);
            };
            if let Ok(said) = serde_json::from_str(&line) {
                return Heard::Said(said);
            }
        }
    }

    async fn ended(&mut self) -> i32 {
        let status = self.child.wait().await;
        status.ok().and_then(|status| status.code()).unwrap_or(1)
    }

    pub(crate) async fn until(&mut self, expected: &FromVersion) -> Result<(), String> {
        loop {
            match self.next().await {
                Heard::Said(said) if said == *expected => return Ok(()),
                Heard::Said(FromVersion::Failed { reason }) => return Err(reason),
                Heard::Said(_) => {}
                Heard::Ended(code) => return Err(format!("it ended with exit code {code}.")),
            }
        }
    }

    async fn say(&mut self, message: &ToVersion) {
        let mut line = serde_json::to_vec(message).expect("messages serialize");
        line.push(b'\n');
        if let Some(input) = &mut self.input {
            let _ = input.write_all(&line).await;
            let _ = input.flush().await;
        }
    }

    async fn stop(mut self, limit: Duration) {
        self.input = None;
        if timeout(limit, self.child.wait()).await.is_err() {
            let _ = self.child.kill().await;
        }
    }
}
