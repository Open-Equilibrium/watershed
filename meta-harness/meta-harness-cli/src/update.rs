use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use meta_harness_core::release::{ReleaseSource, Version};
use meta_harness_core::{UpdateStep, UpdateSteps, UpdateTo, Updates, remote};
use meta_harness_launcher::{
    FromVersion, Installation, State, check_space, size_of_databases, this_program, version_of,
};
use tokio::sync::{Mutex, mpsc};
use tokio::time::{sleep, timeout};

use crate::install::{check_served, this_platform};
use crate::{USAGE, guard, launched, login};

const BACK: &str = "back";
const WAY_BACK: &str = "`meta update back` returns to the version and the databases from before; \
     what they got since the update is then lost.";
const FIRST_START: Duration = Duration::from_secs(60);
const ANSWER: Duration = Duration::from_secs(60);
const BEGINS_TRIAL: &str = "Asking the service launcher to start it on trial. That interrupts running threads; they \
     continue afterwards.";
const BEGINS_BACK: &str =
    "Asking the service launcher to go back. That interrupts running threads.";
const LOOK: Duration = Duration::from_millis(500);
const LONGEST: Duration = Duration::from_secs(20 * 60);

pub(crate) type Refusals = mpsc::UnboundedReceiver<String>;

struct Downloads(PathBuf);

impl Downloads {
    fn of(home: &Path) -> Self {
        Self(home.join(".meta-update"))
    }
}

impl Drop for Downloads {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Updater {
    installation: Installation,
    home: PathBuf,
    refusals: Mutex<Refusals>,
}

pub(crate) fn updates(home: PathBuf, refusals: Refusals) -> Result<Updates, String> {
    drop(Downloads::of(&home));
    let updater = Arc::new(Updater {
        installation: Installation::of_version(&this_program()?)?,
        home,
        refusals: Mutex::new(refusals),
    });
    Ok(Updates {
        installation: updater.installation.prefix().to_owned(),
        run: Box::new(move |to, steps| {
            let updater = updater.clone();
            Box::pin(async move { updater.run(to, steps).await })
        }),
    })
}

impl Updater {
    async fn run(&self, to: UpdateTo, steps: UpdateSteps) -> Result<(), String> {
        let mut refusals = self
            .refusals
            .try_lock()
            .map_err(|_| "Another update runs already. Wait until it has ended.")?;
        let (installation, home) = (self.installation.clone(), self.home.clone());
        tokio::task::spawn_blocking(move || {
            check_served(&login::Manager::current()?, &installation, &home)
        })
        .await
        .map_err(|e| e.to_string())??;
        let wanted = match to {
            UpdateTo::Newest => None,
            UpdateTo::Version(version) => Some(version.parse()?),
            UpdateTo::BackFrom(version) => {
                let running = self.state()?;
                if running.version() != version {
                    return Err(format!(
                        "Nothing was changed: the service runs Meta-Harness {} and not {version}.",
                        running.version()
                    ));
                }
                let back = FromVersion::Back {
                    home: self.home.clone(),
                };
                return hand_over(back, BEGINS_BACK, &steps, &mut refusals).await;
            }
        };
        let Some(folder) = self.place(wanted, &steps).await? else {
            return Ok(());
        };
        let update = FromVersion::Update {
            to: folder.clone(),
            home: self.home.clone(),
            databases: self.databases().into(),
        };
        let refused = hand_over(update, BEGINS_TRIAL, &steps, &mut refusals).await;
        self.discard(&folder);
        refused
    }

    fn state(&self) -> Result<State, String> {
        let state = self.installation.state()?;
        state.ok_or_else(|| "No Meta-Harness version is installed. Install it again.".to_owned())
    }

    fn databases(&self) -> [PathBuf; 2] {
        launched::databases(&self.home)
    }

    fn discard(&self, folder: &str) {
        if let Ok(held) = self.installation.hold() {
            held.discard(&self.installation.versions().join(folder));
        }
    }

    async fn place(
        &self,
        wanted: Option<Version>,
        steps: &UpdateSteps,
    ) -> Result<Option<String>, String> {
        let source = ReleaseSource::built_in()?;
        let held = self.installation.hold()?;
        held.clear("");
        let installed: Version = self.state()?.version().parse()?;
        let statement = source.statement(&self.home, wanted).await?;
        let version = statement.version;
        if wanted.is_none() && version <= installed {
            says(steps, format!("Meta-Harness {installed} is up to date."));
            return Ok(None);
        }
        let platform = this_platform()?;
        let file = statement.newer_file(installed, platform)?.clone();
        let versions = self.installation.versions();
        let mut needs = vec![(self.home.clone(), file.size), (versions, file.unpacked)];
        for folder in self.databases() {
            let size = size_of_databases(&folder)?;
            needs.push((folder, size));
        }
        let needs: Vec<_> = needs
            .iter()
            .map(|(at, size)| (at.as_path(), *size))
            .collect();
        check_space(&needs)?;
        let size = file.size.div_ceil(1_000_000);
        says(
            steps,
            format!("Downloading Meta-Harness {version} ({size} MB)."),
        );
        let downloads = Downloads::of(&self.home);
        let mut archive = source.download(version, &file, &downloads.0).await?;
        says(steps, "Checking and unpacking it.".to_owned());
        let unpack = move || {
            let placed = held.place_with(&version.to_string(), |place| {
                statement.unpack(platform, &mut archive, &place.join("unpacked"))
            });
            drop((archive, downloads));
            placed
        };
        let folder = tokio::task::spawn_blocking(unpack)
            .await
            .map_err(|e| e.to_string())??;
        if let Err(error) = self.starts(&folder, version).await {
            self.discard(&folder);
            return Err(error);
        }
        Ok(Some(folder))
    }

    async fn starts(&self, folder: &str, version: Version) -> Result<(), String> {
        let failed = |why: String| {
            format!(
                "Nothing was changed: Meta-Harness {version} does not run on this computer. {why}"
            )
        };
        let asked = tokio::process::Command::new(self.installation.program(folder, "meta")?)
            .arg("--version")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let told = timeout(FIRST_START, asked).await;
        let told = told
            .map_err(|_| failed("It did not answer in time.".to_owned()))?
            .map_err(|e| failed(e.to_string()))?;
        let answer = String::from_utf8_lossy(&told.stdout);
        if !told.status.success() || answer.trim() != format!("meta {version}") {
            let error = String::from_utf8_lossy(&told.stderr);
            return Err(failed(format!("{} {}", answer.trim(), error.trim())));
        }
        Ok(())
    }
}

fn says(steps: &UpdateSteps, text: String) {
    let _ = steps.send(UpdateStep::Says(text));
}

async fn hand_over(
    message: FromVersion,
    begins: &str,
    steps: &UpdateSteps,
    refusals: &mut Refusals,
) -> Result<(), String> {
    while refusals.try_recv().is_ok() {}
    says(steps, begins.to_owned());
    launched::say(&message);
    match timeout(ANSWER, refusals.recv()).await {
        Ok(Some(reason)) => Err(reason),
        Ok(None) => std::future::pending().await,
        Err(_) => Err(
            "Nothing was changed: the service launcher of this installation does not know this \
             request. Install the newest release by hand once; it brings a new one."
                .to_owned(),
        ),
    }
}

pub(crate) async fn update(home: &Path, args: &[&str]) -> Result<(), String> {
    let to = match args {
        [] => UpdateTo::Newest,
        [BACK] => return back(home).await,
        [version] if !version.starts_with('-') => {
            let version: Version = version.parse()?;
            UpdateTo::Version(version.to_string())
        }
        _ => return Err(format!("unknown update command\n{USAGE}")),
    };
    follow(&guard::person(home).await?, to, None).await
}

async fn back(home: &Path) -> Result<(), String> {
    let host = match guard::person(home).await {
        Ok(host) => Some(host),
        Err(error) if remote::connection_lost(&error) => None,
        Err(error) => return Err(error),
    };
    let installation = Installation::of_version(&this_program()?)?;
    let state = installation.state()?.unwrap_or_default();
    let (version, before) = (state.version(), version_of(state.way_back(home)?.1));
    print!(
        "This goes back from Meta-Harness {version} to {before} and puts the databases in {} back \
         as they were before the update.\nWhat they got since then is lost: threads, messages, \
         tasks and the configuration of Meta-Harness. Settings files of T3 and of your providers, \
         the memory of agents and your projects are files, so they stay as they are now.\nType \
         yes to go back: ",
        home.display()
    );
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    if answer.trim() != "yes" {
        return Err("Nothing was changed.".to_owned());
    }
    if let Some(host) = host {
        let to = UpdateTo::BackFrom(version.to_owned());
        return follow(&host, to, Some(state)).await;
    }
    check_served(&login::Manager::current()?, &installation, home)?;
    installation.go_back_at_the_next_start(home)?;
    println!(
        "Meta-Harness goes back to {before} at its next start. If the login service does not start \
         it by itself, run `meta serve`."
    );
    Ok(())
}

async fn follow(host: &remote::Host, to: UpdateTo, shown: Option<State>) -> Result<(), String> {
    let goes_back = matches!(to, UpdateTo::BackFrom(_));
    let (installation, mut steps) = host.update(to).await?;
    let installation = Installation::at(installation);
    let state = || Ok::<_, String>(installation.state()?.unwrap_or_default());
    let before = shown.map_or_else(state, Ok)?;
    let ended = loop {
        match steps.recv().await {
            Ok(Some(UpdateStep::Says(text))) => println!("{text}"),
            Ok(Some(UpdateStep::Refused(reason))) => return Err(reason),
            Ok(None) => break Ok(()),
            Err(error) => break Err(format!("{error}. Nothing was changed. Try again.")),
        }
    };
    if state()? == before {
        return ended;
    }
    let settled = async {
        loop {
            let state = state()?;
            if let Some(reason) = state.stuck() {
                return Err(reason.to_owned());
            }
            if !state.is_updating() {
                return Ok::<_, String>(state);
            }
            sleep(LOOK).await;
        }
    };
    let state = timeout(LONGEST, settled).await.map_err(|_| {
        "The change of version has not ended. The next start carries it on; `meta status` says \
         whether Meta-Harness runs, and `service.log` in its data folder says why not."
    })??;
    told(&state, goes_back)
}

fn told(state: &State, goes_back: bool) -> Result<(), String> {
    let current = state.version();
    let Some(last) = state.last.clone() else {
        return Ok(());
    };
    let version = last.to;
    let reason = last.failed.unwrap_or_default();
    if !last.kept {
        let ended = format!("{reason} Meta-Harness {current} is in use again and starts now.");
        if !goes_back {
            return Err(format!(
                "{ended} Version {version} is not tried again unless you ask for it."
            ));
        }
        println!("{ended}");
    } else if !state.has_way_back() {
        return Err(reason);
    } else if !reason.is_empty() {
        return Err(format!(
            "{reason} Its threads may already have begun, so Meta-Harness {version} and its data \
             stay. {WAY_BACK}"
        ));
    } else {
        println!("Meta-Harness {version} runs. {WAY_BACK}");
    }
    Ok(())
}
