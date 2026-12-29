use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use meta_harness_core::release::{ReleaseSource, Version};
use meta_harness_core::{UpdateStep, UpdateSteps, UpdateTo, Updates, remote};
use meta_harness_launcher::{
    FromVersion, Installation, State, check_space, size_of_databases, this_program,
};
use tokio::sync::{Mutex, mpsc};
use tokio::time::{sleep, timeout};

use crate::install::this_platform;
use crate::{USAGE, guard, launched};

const BACK: &str = "back";
const GO_BACK: &str = "meta update back";
const FIRST_START: Duration = Duration::from_secs(60);
const ANSWER: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_millis(500);
const LONGEST: Duration = Duration::from_secs(20 * 60);

pub(crate) type Refusals = mpsc::UnboundedReceiver<String>;

struct Updater {
    installation: Installation,
    home: PathBuf,
    refusals: Mutex<Refusals>,
}

pub(crate) fn updates(home: PathBuf, refusals: Refusals) -> Result<Updates, String> {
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
                return hand_over(FromVersion::Back, &steps, &mut refusals).await;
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
        let refused = hand_over(update, &steps, &mut refusals).await;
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
        if self.installation.is_managed() {
            return Err(format!(
                "Nothing was changed: you cannot write to {}, so your organization updates this \
                 Meta-Harness.",
                self.installation.prefix().display()
            ));
        }
        let held = self.installation.hold()?;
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
        let downloads = self.home.join("update");
        let placed = async {
            let mut archive = source.download(version, &file, &downloads).await?;
            says(steps, "Checking and unpacking it.".to_owned());
            let unpack = move || {
                let name = version.to_string();
                held.place_with(&name, |place| {
                    statement.unpack(platform, &mut archive, &place.join("unpacked"))
                })
            };
            tokio::task::spawn_blocking(unpack)
                .await
                .map_err(|e| e.to_string())?
        }
        .await;
        let _ = std::fs::remove_dir_all(&downloads);
        let folder = placed?;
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
    steps: &UpdateSteps,
    refusals: &mut Refusals,
) -> Result<(), String> {
    while refusals.try_recv().is_ok() {}
    says(
        steps,
        "Stopping Meta-Harness. Running threads are interrupted and continue afterwards."
            .to_owned(),
    );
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
    let (version, before) = (state.version(), state.way_back()?);
    print!(
        "This goes back from Meta-Harness {version} to {before} and puts its data back as it was \
         before the update.\nEverything since then is lost: threads, messages, tasks and settings. \
         Files in your projects stay as they are.\nType yes to go back: "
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
    installation.go_back_at_the_next_start()?;
    println!(
        "Meta-Harness goes back to {before} at its next start. The login service starts it by \
         itself; without that service, run `meta serve`."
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
            Err(error) => break Err(format!("{error}. Nothing was changed. Update again.")),
        }
    };
    if state()? == before {
        return ended;
    }
    let settled = async {
        loop {
            let state = state()?;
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
    if goes_back && !last.kept {
        println!("Meta-Harness {current} runs again, with its data from before the update.");
    } else if !last.kept {
        return Err(format!(
            "{reason} Meta-Harness {current} runs again with its data, and nothing was lost. \
             Version {version} is not tried again unless you ask for it."
        ));
    } else if !reason.is_empty() {
        return Err(format!(
            "{reason} Its threads may already have begun, so Meta-Harness {version} and its data \
             stay. `{GO_BACK}` returns to the version before and loses everything since the update."
        ));
    } else {
        println!(
            "Meta-Harness {version} runs. `{GO_BACK}` returns to the version before and loses \
             everything since this update."
        );
    }
    Ok(())
}
