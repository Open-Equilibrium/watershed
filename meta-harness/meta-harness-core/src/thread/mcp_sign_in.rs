use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Thread;
use super::record::mcp_sign_in;
use crate::Secret;
use crate::host::provider_setup::{pasted_back, safe_address, unsaid};
use crate::t3::millis;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct McpSignInPage {
    pub url: Option<Secret>,
    pub signed_in_ms: Option<u64>,
}

impl Thread {
    pub async fn start_mcp_sign_in(&self, server: &str) -> Result<McpSignInPage, String> {
        let asked = self.mcp_server(server)?;
        let started = self.client.call("provider.mcpSignIn.start", asked).await?;
        let page = |url| {
            safe_address(url).map(Secret::from).ok_or_else(|| {
                "This sign-in link is not a safe web address, so it is not offered.".to_owned()
            })
        };
        Ok(McpSignInPage {
            url: started["authorizationUrl"].as_str().map(page).transpose()?,
            signed_in_ms: millis(&started["signedInAt"]),
        })
    }

    pub async fn finish_mcp_sign_in(&self, server: &str, address: &Secret) -> Result<u64, String> {
        let address = pasted_back(address)?;
        let mut asked = self.mcp_server(server)?;
        asked["callbackUrl"] = json!(address);
        let done = self.client.call("provider.mcpSignIn.complete", asked).await;
        let done = done.map_err(|error| unsaid(error, address))?;
        millis(&done["signedInAt"]).ok_or_else(|| "T3 did not confirm the sign-in.".to_owned())
    }

    fn mcp_server(&self, server: &str) -> Result<Value, String> {
        let state = self.state();
        let mut items = state.projection.turn_items.iter().rev();
        let notice = items
            .find(|item| mcp_sign_in(item).is_some_and(|asked| asked.server == server))
            .ok_or_else(|| format!("This thread does not ask for a sign-in to {server}."))?;
        Ok(
            json!({"threadId": self.id, "providerThreadId": notice["providerThreadId"],
            "server": server}),
        )
    }
}
