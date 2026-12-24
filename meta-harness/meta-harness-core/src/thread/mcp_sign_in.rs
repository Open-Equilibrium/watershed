use serde::{Deserialize, Serialize};
use serde_json::json;

use super::Thread;
use super::record::mcp_sign_in;
use crate::Secret;
use crate::host::provider_setup::{pasted_back, safe_address, unsaid};
use crate::t3::millis;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct McpSignInPage {
    pub provider_thread: String,
    pub url: Option<Secret>,
    pub signed_in_ms: Option<u64>,
}

const UNCONFIRMED: &str = "T3 did not confirm the sign-in.";

impl Thread {
    pub async fn start_mcp_sign_in(&self, server: &str) -> Result<McpSignInPage, String> {
        let provider_thread = self
            .mcp_sign_ins(server)
            .pop()
            .ok_or_else(|| format!("This thread does not ask for a sign-in to {server}."))?;
        let asked = json!({"threadId": self.id, "providerThreadId": provider_thread,
            "server": server});
        let using = self.using().await?;
        let started = using.call("provider.mcpSignIn.start", asked).await?;
        let page = |url| {
            safe_address(url).map(Secret::from).ok_or_else(|| {
                "This sign-in link is not a safe web address, so it is not offered.".to_owned()
            })
        };
        let url = started["authorizationUrl"].as_str().map(page).transpose()?;
        let signed_in_ms = millis(&started["signedInAt"]);
        if url.is_none() && signed_in_ms.is_none() {
            return Err(UNCONFIRMED.to_owned());
        }
        Ok(McpSignInPage {
            provider_thread,
            url,
            signed_in_ms,
        })
    }

    pub async fn finish_mcp_sign_in(
        &self,
        server: &str,
        provider_thread: &str,
        address: &Secret,
    ) -> Result<u64, String> {
        let address = pasted_back(address)?;
        if !self
            .mcp_sign_ins(server)
            .iter()
            .any(|id| id == provider_thread)
        {
            return Err("This sign-in has ended. Start it again.".to_owned());
        }
        let asked = json!({"threadId": self.id, "providerThreadId": provider_thread,
            "server": server, "callbackUrl": address});
        let done = self.client.call("provider.mcpSignIn.complete", asked).await;
        let done = done.map_err(|error| unsaid(error, address))?;
        millis(&done["signedInAt"]).ok_or_else(|| UNCONFIRMED.to_owned())
    }

    fn mcp_sign_ins(&self, server: &str) -> Vec<String> {
        let state = self.state();
        let items = state.reads.passed().chain(&state.projection.turn_items);
        let mut asked: Vec<_> = items
            .filter(|item| mcp_sign_in(item).is_some_and(|asked| asked.server == server))
            .collect();
        asked.sort_by_key(|item| (item["inherited"] != true, item["ordinal"].as_u64()));
        let threads = asked.into_iter().map(|item| &item["providerThreadId"]);
        threads
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect()
    }
}
