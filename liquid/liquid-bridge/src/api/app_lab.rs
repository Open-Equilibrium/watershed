use std::collections::BTreeMap;
use std::path::Path;

use liquid_core::{Actor, Created, Mutation, Origin, PageId, Request};

use crate::api::replica::{LiquidWorkspace, state_of};
use crate::api::workspace::message;
use crate::keys::LabKeys;

pub fn open_lab(dir: String) -> Result<LiquidWorkspace, String> {
    LiquidWorkspace::open_with(Path::new(&dir), &LabKeys)
}

pub fn add_lab_app(
    workspace: &LiquidWorkspace,
    page: String,
    name: String,
    files: String,
) -> Result<String, String> {
    let files: BTreeMap<String, String> =
        serde_json::from_str(&files).map_err(|error| error.to_string())?;
    let mut inner = state_of(&workspace.inner)?;
    let actor = Actor::Person(inner.workspace.owner().clone());
    let applied = inner
        .workspace
        .apply(Request {
            actor,
            origin: Origin::Ui,
            mutation: Mutation::CreateApp {
                page: PageId::parse(&page).ok_or("the Page id is not readable")?,
                after: None,
                name,
                entry: "app.ts".into(),
                files,
            },
        })
        .map_err(message)?;
    match applied.created {
        Some(Created::Block { block, .. }) => Ok(block.to_string()),
        _ => Err("the App was not created".into()),
    }
}
