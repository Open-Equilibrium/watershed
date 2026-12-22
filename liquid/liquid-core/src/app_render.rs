use std::io;

use base64::{Engine, engine::general_purpose::STANDARD};
use liquid_app_runtime::{AppError, AppWorker};
use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::app_copy::AppCopy;
use crate::{AppBlock, AppRuntime, Error};

const VIEW: u64 = 1;

pub struct AppRender {
    copy: AppCopy,
    app: AppBlock,
    runtime: AppRuntime,
}

fn failed(error: impl std::fmt::Display) -> Failure {
    Failure::new("failed", error.to_string())
}

fn refused(error: &AppError) -> Failure {
    Failure::new("app", error.message())
}

impl AppRender {
    pub(crate) fn new(mut copy: AppCopy) -> Result<Self, Error> {
        let (runtime, app) = copy.runtime_and_app()?;
        Ok(Self { copy, app, runtime })
    }

    pub fn open(mut self) -> Result<OpenRender, Failure> {
        let (mut worker, declaration) =
            self.runtime.load(&self.app.entry, self.app.files.clone())?;
        self.copy.reconcile(declaration)?;
        let tree = worker.open_view(VIEW, &mut self.copy);
        let tree = tree.map_err(|error| refused(&error))?;
        Ok(OpenRender {
            render: self,
            worker,
            tree,
            refreshed: 0,
        })
    }
}

pub struct OpenRender {
    render: AppRender,
    worker: AppWorker,
    tree: Value,
    refreshed: usize,
}

impl OpenRender {
    pub fn serve(
        mut self,
        lines: impl Iterator<Item = io::Result<String>>,
        mut say: impl FnMut(&str, &str) -> io::Result<()>,
    ) -> Result<Option<Value>, Failure> {
        let files = json!({"files": self.render.app.files}).to_string();
        say("files", &files).map_err(failed)?;
        let opened = Ok(self.tree.take());
        self.answer(opened, &mut say).map_err(failed)?;
        for line in lines {
            let asked: Value = serde_json::from_str(&line.map_err(failed)?).map_err(failed)?;
            if asked.is_object() {
                return Ok(Some(asked));
            }
            let (handler, value) = (asked[0].as_u64().unwrap_or(0), asked[1].clone());
            if value["op"] == "fonts" {
                say("fonts", &self.fonts(&value)?).map_err(failed)?;
                continue;
            }
            let copy = &mut self.render.copy;
            let answer = self.worker.view_event(VIEW, handler, value, copy);
            self.answer(answer, &mut say).map_err(failed)?;
        }
        Ok(None)
    }

    fn fonts(&self, asked: &Value) -> Result<String, Failure> {
        let names = |name: &str| -> Vec<String> {
            let names = asked[name].as_array().into_iter().flatten();
            names.filter_map(Value::as_str).map(str::to_owned).collect()
        };
        let AppRender { app, runtime, .. } = &self.render;
        let family = runtime.font_family(app, &names("files"), &names("held"));
        let family = family.map_err(|error| refused(&error))?;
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
        let mut tell = |answer: Result<Value, AppError>| match answer {
            Ok(tree) if tree["type"] == "same" => Ok(()),
            Ok(tree) => say("tree", &tree.to_string()),
            Err(error) => say("crashed", error.message()),
        };
        tell(answer)?;
        let copy = &mut self.render.copy;
        while self.refreshed != copy.actions {
            self.refreshed = copy.actions;
            for (slot, (name, args)) in copy.watched.clone() {
                tell(match copy.query(&name, args) {
                    Ok(value) => self.worker.view_push(VIEW, slot, value, copy),
                    Err(error) => self.worker.view_fail(VIEW, slot, error.message(), copy),
                })?;
            }
        }
        Ok(())
    }
}
