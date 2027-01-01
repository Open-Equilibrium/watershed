use std::{
    io,
    sync::{Arc, Weak},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use liquid_app_runtime::{AppError, AppWorker, SentTree};
use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::app_check::{ENDLESS, MAX_LAYOUTS};
use crate::app_checks::ended;
use crate::app_copy::{AppCopy, CopySource, ON_COPY};
use crate::{AppAsset, AppBlock, AppRuntime, Error};

const VIEW: u64 = 1;

pub type ReadAsset = Box<dyn Fn(&AppAsset) -> Result<Vec<u8>, Error> + Send>;

pub struct AppRender {
    source: CopySource,
    granted: Weak<()>,
    given: Vec<Vec<u8>>,
}

fn failed(error: impl std::fmt::Display) -> Failure {
    Failure::new("failed", error.to_string())
}

fn refused(error: &AppError) -> Failure {
    Failure::new("app", error.message())
}

impl AppRender {
    pub(crate) fn new(source: CopySource, granted: Weak<()>) -> Self {
        Self {
            source,
            granted,
            given: Vec::new(),
        }
    }

    pub fn ended(&self) -> impl Fn() -> bool + Clone + Send + Sync + 'static {
        ended(self.granted.clone())
    }

    pub fn give(&mut self, files: Vec<Vec<u8>>) {
        self.given = files;
    }

    pub fn open(self, read: ReadAsset) -> Result<OpenRender, Failure> {
        let mut copy = self.source.open()?;
        let (runtime, app) = copy.runtime_and_app()?;
        let (mut worker, report) = runtime.load(&app.entry, app.files.source())?;
        copy.reconcile(report.declaration)?;
        let tree = worker.open_view(VIEW, &mut copy);
        let tree = tree.map_err(|error| refused(&error))?;
        Ok(OpenRender {
            copy,
            app,
            read,
            runtime,
            given: self.given,
            worker,
            tree,
            sent: SentTree::default(),
            refreshed: 0,
        })
    }
}

pub struct OpenRender {
    copy: AppCopy,
    app: AppBlock,
    read: ReadAsset,
    runtime: AppRuntime,
    given: Vec<Vec<u8>>,
    worker: AppWorker,
    tree: Value,
    sent: SentTree,
    refreshed: usize,
}

impl OpenRender {
    pub fn serve(
        mut self,
        lines: impl Iterator<Item = io::Result<String>>,
        mut say: impl FnMut(&str, &str) -> io::Result<()>,
    ) -> Result<Option<Value>, Failure> {
        for file in std::mem::take(&mut self.given) {
            say("file", &STANDARD.encode(file)).map_err(failed)?;
        }
        let opened = Ok(self.tree.take());
        self.answer(opened, &mut say).map_err(failed)?;
        for line in lines {
            let mut asked: Value = serde_json::from_str(&line.map_err(failed)?).map_err(failed)?;
            if asked.is_object() {
                asked["on"] = json!(ON_COPY);
                return Ok(Some(asked));
            }
            let (handler, value) = (asked[0].as_u64().unwrap_or(0), asked[1].clone());
            if value["op"] == "fonts" {
                say("fonts", &self.fonts(&value)?).map_err(failed)?;
                continue;
            }
            if value["op"] == "picture" {
                let name = value["file"].as_str().unwrap_or_default();
                say("picture", &self.picture(name)?).map_err(failed)?;
                continue;
            }
            let copy = &mut self.copy;
            let answer = self.worker.view_event(VIEW, handler, value, copy);
            self.answer(answer, &mut say).map_err(failed)?;
        }
        Ok(None)
    }

    fn picture(&self, name: &str) -> Result<String, Failure> {
        let Some((asset, (width, height))) = self.app.files.picture(name) else {
            return Ok(Value::Null.to_string());
        };
        let bytes = STANDARD.encode((self.read)(asset)?);
        Ok(json!({"bytes": bytes, "width": width, "height": height}).to_string())
    }

    fn fonts(&self, asked: &Value) -> Result<String, Failure> {
        let names = |name: &str| -> Vec<String> {
            let names = asked[name].as_array().into_iter().flatten();
            names.filter_map(Value::as_str).map(str::to_owned).collect()
        };
        let Self { app, runtime, .. } = self;
        let family = runtime.font_family(app, &names("files"), &names("held"), |font| {
            (self.read)(font)
        })?;
        let fonts: Vec<String> = family
            .fonts
            .iter()
            .map(|font| STANDARD.encode(font))
            .collect();
        Ok(json!({"key": family.key, "fonts": fonts}).to_string())
    }

    fn answer(
        &mut self,
        answer: Result<Value, AppError>,
        say: &mut impl FnMut(&str, &str) -> io::Result<()>,
    ) -> io::Result<()> {
        let sent = &mut self.sent;
        let mut tell = |answer: Result<Value, AppError>| match answer {
            Ok(tree) if tree["type"] == "same" => Ok(()),
            Ok(tree) => say("tree", &sent.text(&Arc::new(tree))),
            Err(error) => say("crashed", error.message()),
        };
        tell(answer)?;
        let copy = &mut self.copy;
        for _ in 0..MAX_LAYOUTS {
            if self.refreshed == copy.actions {
                return Ok(());
            }
            self.refreshed = copy.actions;
            for (slot, (name, args)) in copy.watched.clone() {
                tell(match copy.query(&name, args) {
                    Ok(value) => self.worker.view_push(VIEW, slot, value, copy),
                    Err(error) => self.worker.view_fail(VIEW, slot, error.message(), copy),
                })?;
            }
        }
        say("crashed", ENDLESS)
    }
}
