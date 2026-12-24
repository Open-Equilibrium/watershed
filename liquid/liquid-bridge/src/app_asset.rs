use std::io::BufRead;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use liquid_channel::{CLIENT_WAIT, Failure, MAX_FONT_BYTES, MAX_PICTURE_BYTES, is_font};
use liquid_core::{Actor, AppAsset, Error};
use serde_json::Value;

use crate::api::replica::LiquidWorkspace;
use crate::render::received;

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

    pub(crate) fn write_asset_for(
        &self,
        actor: &Actor,
        args: &Value,
        reader: &mut dyn BufRead,
        stop: &AtomicBool,
    ) -> Result<Value, Failure> {
        let stopped = |error| Failure::new("stopped", error);
        let (path, runtime) = {
            let mut inner = self.state().map_err(stopped)?;
            let path = inner.workspace.asset_target(actor, args)?;
            (path, inner.workspace.app_runtime()?)
        };
        let size = sized(&path, args)?;
        let since = Instant::now();
        let cut = || stop.load(Ordering::SeqCst) || since.elapsed() > CLIENT_WAIT;
        let bytes = received(reader, &[size], cut)?.concat();
        let facts = runtime.inspect(&path, &bytes)?;
        let mut inner = self.state().map_err(stopped)?;
        let asset = inner.workspace.keep_asset(facts, &bytes)?;
        let (value, changed) = inner.workspace.write_asset(actor, args, asset)?;
        inner.notify(&changed);
        inner.release_unfollowed();
        Ok(value)
    }
}
