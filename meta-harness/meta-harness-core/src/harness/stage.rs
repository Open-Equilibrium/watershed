use std::path::Path;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::there::{Asked, Staged, There, act};
use crate::service::{Service, ServiceConfig};
use crate::{remote, t3_version};

pub struct Stage {
    staged: Staged,
    service: Service,
    pages: Option<mpsc::UnboundedReceiver<Asked>>,
    waiting: Vec<Asked>,
    drops: usize,
}

fn install(folder: &Path, origin: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let binary = folder.join("t3");
    let version = t3_version();
    let script = format!(
        "#!/bin/sh\n\
         if [ \"$1\" = --version ]; then echo 't3 v{version}'; exit 0; fi\n\
         [ \"$1\" = serve ] || {{ echo token; exit 0; }}\n\
         mkdir -p \"$T3CODE_HOME/userdata\"\n\
         printf '{{\"pid\":%s,\"serverVersion\":\"{version}\",\"origin\":\"{origin}\"}}' $$ \
         > \"$T3CODE_HOME/userdata/server-runtime.json\"\n\
         exec sleep 600\n"
    );
    std::fs::write(&binary, script)
        .and_then(|()| std::fs::set_permissions(&binary, PermissionsExt::from_mode(0o755)))
        .map_err(|error| error.to_string())
}

fn shown(there: &There) -> Vec<Value> {
    let rows = there
        .visible()
        .into_iter()
        .map(|mut row| row["item"].take());
    let turn = |item: &Value| there.runs.iter().position(|run| run["id"] == item["runId"]);
    let rows = rows.map(|item| {
        let text = [&item["text"], &item["output"]];
        let text = text.into_iter().find_map(Value::as_str);
        let number = turn(&item).map_or(0, |at| at + 1);
        json!([
            item["ordinal"],
            number,
            (item["type"] == "command_execution")
                .then(|| item["input"].as_str().unwrap_or_default()),
            text.unwrap_or_default(),
            item["status"] != "running"
        ])
    });
    rows.collect()
}

fn requests(there: &There) -> Vec<Value> {
    let asked = there.requests.iter();
    let asked = asked.filter(|asked| asked["status"] == "pending");
    let mut asked: Vec<_> = asked.map(|asked| asked["id"].clone()).collect();
    asked.sort_by_key(Value::to_string);
    asked
}

impl Stage {
    pub async fn open(folder: &Path, asked: &Value) -> Result<Self, String> {
        let turns = 1 + asked["some"].as_u64().unwrap_or_default() as usize % 6;
        let mut there = There::new();
        for run in 0..turns {
            there.begin();
            for _ in 0..run {
                there.command(run, "completed");
            }
        }
        let staged = Staged::start(there).await;
        install(folder, &staged.fake.origin)?;
        let service = Service::start(ServiceConfig {
            home: folder.join("home"),
            t3: folder.join("t3"),
            relay: folder.join("relay"),
            liq: folder.join("liq"),
            acp_agents: Vec::new(),
        })
        .await?;
        Ok(Self {
            staged,
            service,
            pages: None,
            waiting: Vec::new(),
            drops: 0,
        })
    }

    pub async fn thread(&self) -> Result<remote::Thread, String> {
        let Service { url, token, .. } = &self.service;
        let host = remote::Host::connect_to(url, token, "stage").await?;
        host.project(Path::new("/repo"))
            .await?
            .open("thread-1")
            .await
    }

    pub fn ask(&mut self, asked: &Value) -> Value {
        let number = |key: &str| asked[key].as_u64().unwrap_or_default() as usize;
        let some = number("some");
        if asked["do"] == "release" {
            crate::util::lock(&self.staged.there).asked = None;
        }
        if let Some(pages) = &mut self.pages {
            self.waiting
                .extend(std::iter::from_fn(|| pages.try_recv().ok()));
        }
        let waiting = self.waiting.len();
        match asked["do"].as_str().unwrap_or_default() {
            "act" => self.staged.change(|there| act(there, number("act"), some)),
            "send" => self.staged.send(some),
            "read" if waiting > 0 => self.staged.read(&mut self.waiting[some % waiting]),
            "answer" if waiting > 0 => {
                let asked = self.waiting.swap_remove(some % waiting);
                self.staged.answer(asked);
            }
            "break" if waiting > 0 => {
                let asked = self.waiting.swap_remove(some % waiting);
                let _ = asked.answer.send(Value::Null);
            }
            "hold" => {
                assert!(
                    self.pages.is_none(),
                    "the pages of the stage are held already"
                );
                self.pages = Some(self.staged.hold_pages());
            }
            "release" => {
                self.pages = None;
                for asked in std::mem::take(&mut self.waiting) {
                    self.staged.answer(asked);
                }
            }
            "drop" if crate::util::lock(&self.staged.there).windows > self.drops => {
                self.drops += 1;
                self.staged.fake.drop_connection();
            }
            _ => {}
        }
        let there = crate::util::lock(&self.staged.there);
        let loading = self
            .waiting
            .iter()
            .filter(|asked| !asked.is_of_the_recall());
        json!({"waiting": self.waiting.len(), "loading": loading.count(),
            "reconnected": there.windows > self.drops,
            "shown": shown(&there), "requests": requests(&there)})
    }

    pub async fn stop(self) {
        self.service.stop().await;
    }
}
