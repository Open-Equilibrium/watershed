use std::io::BufRead;

use liquid_channel::{Failure, MAX_FONT_BYTES, MAX_PICTURE_BYTES, RENDER_WAIT, is_font};
use liquid_core::{AppAsset, Error};
use serde_json::Value;

use crate::api::replica::LiquidWorkspace;
use crate::channel::Who;
use crate::life::Life;
use crate::render::{in_time, received};
use crate::state::Door;

fn sized(path: &str, args: &Value) -> Result<u64, Failure> {
    let (name, most) = match is_font(path) {
        true => ("MAX_FONT_BYTES", MAX_FONT_BYTES),
        false => ("MAX_PICTURE_BYTES", MAX_PICTURE_BYTES),
    };
    let size = args["size"].as_u64();
    let size = size.ok_or_else(|| Failure::new("usage", "liq sends the size of the file."))?;
    if size > most as u64 {
        let text = format!("{path} is over {most} bytes, the most an App takes ({name}).");
        return Err(Failure::limit("limit", text, most, Some("app draft write")));
    }
    Ok(size)
}

impl LiquidWorkspace {
    pub(crate) fn asset_bytes(&self, asset: &AppAsset) -> Result<Vec<u8>, Error> {
        let mut state = self.state().map_err(Error::Storage)?;
        state.workspace.asset_bytes(asset)
    }
}

impl Door {
    pub(crate) fn write_asset_for(
        &self,
        who: &Who<'_>,
        args: &Value,
        reader: &mut dyn BufRead,
        life: &Life,
    ) -> Result<Value, Failure> {
        let (path, runtime) = self.step(who, |inner, actor| {
            let path = inner.workspace.asset_target(&actor, args)?;
            Ok((path, inner.workspace.app_runtime()?))
        })?;
        let size = sized(&path, args)?;
        let bytes = received(reader, &[size], in_time(life, RENDER_WAIT))?.concat();
        let facts = runtime.inspect(&path, &bytes)?;
        self.step(who, |inner, actor| {
            let asset = inner.workspace.keep_asset(facts, &bytes)?;
            let (value, changed) = inner.workspace.write_asset(&actor, args, asset)?;
            inner.notify(&changed);
            Ok(value)
        })
    }
}
