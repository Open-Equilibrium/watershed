use std::sync::Arc;

use futures_util::future::BoxFuture;
use reqwest::header::CONTENT_TYPE;
use reqwest::redirect::Policy;
use reqwest::{StatusCode, Url};
use tokio::sync::Mutex;

use crate::util::TIMEOUT;

pub(crate) type Issue = Arc<dyn Fn() -> BoxFuture<'static, Result<String, String>> + Send + Sync>;

const MAX_BYTES: usize = 50 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fetched {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

pub(crate) struct Http {
    origin: Url,
    issue: Issue,
    token: Mutex<Option<String>>,
    client: reqwest::Client,
}

impl Http {
    pub fn new(origin: &str, issue: Issue) -> Result<Self, String> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let origin = Url::parse(origin).map_err(|e| format!("T3's address is not a URL: {e}"))?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| format!("Could not set up the connection to T3: {e}"))?;
        Ok(Self {
            origin,
            issue,
            token: Mutex::new(None),
            client,
        })
    }

    pub async fn get(&self, path: &str) -> Result<Fetched, String> {
        let url = self.route(path)?;
        let token = self.bearer().await?;
        let mut response = self
            .client
            .get(url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| format!("T3 did not answer: {}", e.without_url()))?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED {
            *self.token.lock().await = None;
        }
        if !status.is_success() {
            return Err(format!("T3 answered {status}"));
        }
        let mime_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_owned();
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| format!("T3 stopped answering: {}", e.without_url()))?
        {
            if bytes.len() + chunk.len() > MAX_BYTES {
                return Err("T3 answered with more than 50 MB".to_owned());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Fetched { mime_type, bytes })
    }

    fn route(&self, path: &str) -> Result<Url, String> {
        let refused = || "Meta-Harness reads only T3's own /api routes".to_owned();
        if !path.starts_with("/api/") {
            return Err(refused());
        }
        let url = self.origin.join(path).map_err(|_| refused())?;
        if url.origin() != self.origin.origin() || !url.path().starts_with("/api/") {
            return Err(refused());
        }
        Ok(url)
    }

    async fn bearer(&self) -> Result<String, String> {
        let mut token = self.token.lock().await;
        if let Some(current) = token.as_ref() {
            return Ok(current.clone());
        }
        let fresh = (self.issue)().await?;
        *token = Some(fresh.clone());
        Ok(fresh)
    }
}
