use std::sync::Arc;

use futures_util::future::BoxFuture;
use reqwest::header::CONTENT_TYPE;
use reqwest::redirect::Policy;
use reqwest::{Method, Response, StatusCode, Url};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::Response as WsResponse;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::util::TIMEOUT;

pub(crate) type Issue = Arc<dyn Fn() -> BoxFuture<'static, Result<String, String>> + Send + Sync>;

pub(crate) type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

const MAX_BYTES: usize = 50 * 1024 * 1024;
const MAX_REFUSAL_BYTES: usize = 4096;
const TUNNEL_DISABLED: &str = "x-t3-tunnel-disabled";
const TUNNEL_PORT_REFUSED: &str = "x-t3-tunnel-port-refused";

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
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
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
        let response = self.request(Method::GET, path, None).await?;
        let mime_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_owned();
        let bytes = read_capped(response, MAX_BYTES).await?;
        Ok(Fetched { mime_type, bytes })
    }

    pub async fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let response = self.request(Method::POST, path, Some(body)).await?;
        let bytes = read_capped(response, MAX_BYTES).await?;
        serde_json::from_slice(&bytes).map_err(|e| format!("T3 answered with no JSON: {e}"))
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Response, String> {
        let url = self.route(path)?;
        let token = self.bearer().await?;
        let mut response = self.send(&method, &url, body, &token).await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            let token = self.bearer_after(&token).await?;
            response = self.send(&method, &url, body, &token).await?;
        }
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        Err(format!(
            "T3 answered {status}: {}",
            read_refusal(response).await
        ))
    }

    async fn send(
        &self,
        method: &Method,
        url: &Url,
        body: Option<&Value>,
        token: &str,
    ) -> Result<Response, String> {
        let mut request = self
            .client
            .request(method.clone(), url.clone())
            .bearer_auth(token);
        if let Some(body) = body {
            request = request.json(body);
        }
        request
            .send()
            .await
            .map_err(|e| format!("T3 did not answer: {}", e.without_url()))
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

    pub async fn tunnel(&self, port: u16) -> Result<Socket, String> {
        self.socket(&format!("/api/preview/tunnel?port={port}"))
            .await?
            .map_err(|refusal| tunnel_refusal(port, &refusal))
    }

    pub async fn browser_view(
        &self,
        thread: &str,
        tab: &str,
        width: u16,
        height: u16,
    ) -> Result<Socket, String> {
        let mut url = self.route("/api/preview-stream/ws")?;
        url.query_pairs_mut()
            .append_pair("threadId", thread)
            .append_pair("tabId", tab)
            .append_pair("maxWidth", &width.to_string())
            .append_pair("maxHeight", &height.to_string());
        let path = format!("{}?{}", url.path(), url.query().unwrap_or_default());
        self.socket(&path).await?.map_err(|refusal| {
            format!(
                "T3 refused to show the server browser tab: {}",
                refusal.status()
            )
        })
    }

    async fn socket(
        &self,
        path: &str,
    ) -> Result<Result<Socket, Box<WsResponse<Option<Vec<u8>>>>>, String> {
        let mut url = self.route(path)?;
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme)
            .map_err(|()| "T3's address cannot carry a WebSocket.".to_owned())?;
        let token = self.bearer().await?;
        let opened = open_tunnel(&url, &token).await?;
        if matches!(&opened, Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED) {
            let token = self.bearer_after(&token).await?;
            return open_tunnel(&url, &token).await;
        }
        Ok(opened)
    }

    async fn bearer_after(&self, refused: &str) -> Result<String, String> {
        self.token
            .lock()
            .await
            .take_if(|current| current.as_str() == refused);
        self.bearer().await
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

async fn open_tunnel(
    url: &Url,
    token: &str,
) -> Result<Result<Socket, Box<WsResponse<Option<Vec<u8>>>>>, String> {
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|e| format!("T3's preview tunnel address is not valid: {e}"))?;
    request.headers_mut().insert(
        "authorization",
        format!("Bearer {token}")
            .parse()
            .map_err(|_| "The T3 token is no header value.".to_owned())?,
    );
    match tokio::time::timeout(TIMEOUT, tokio_tungstenite::connect_async(request)).await {
        Err(_) => Err("T3 did not open the preview tunnel in time.".to_owned()),
        Ok(Ok((socket, _))) => Ok(Ok(socket)),
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(response))) => Ok(Err(response)),
        Ok(Err(error)) => Err(format!("T3 did not open the preview tunnel: {error}")),
    }
}

fn tunnel_refusal(port: u16, response: &WsResponse<Option<Vec<u8>>>) -> String {
    if response.headers().contains_key(TUNNEL_DISABLED) {
        "The preview tunnel is turned off on this T3 Code server.".to_owned()
    } else if response.headers().contains_key(TUNNEL_PORT_REFUSED) {
        format!("Nothing listens on loopback port {port} of this host.")
    } else {
        format!("T3 refused the preview tunnel: {}", response.status())
    }
}

async fn read_refusal(mut response: Response) -> String {
    let mut bytes = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        let room = MAX_REFUSAL_BYTES - bytes.len();
        bytes.extend_from_slice(&chunk[..room.min(chunk.len())]);
        if bytes.len() == MAX_REFUSAL_BYTES {
            break;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

async fn read_capped(mut response: Response, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("T3 stopped answering: {}", e.without_url()))?
    {
        if bytes.len() + chunk.len() > limit {
            return Err(format!("T3 answered with more than {limit} bytes"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::{Http, Issue};

    #[tokio::test]
    async fn a_refused_session_is_replaced_once_and_the_request_repeats() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let mut bearers = Vec::new();
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = vec![0u8; 16384];
                let read = socket.read(&mut request).await.unwrap();
                let text = String::from_utf8_lossy(&request[..read]).into_owned();
                let prefix = "authorization: bearer ";
                let bearer = text
                    .lines()
                    .find(|line| line.to_ascii_lowercase().starts_with(prefix))
                    .map(|line| line[prefix.len()..].trim().to_owned())
                    .unwrap_or_default();
                let reply = if bearer == "fresh" {
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}"
                } else {
                    "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                };
                socket.write_all(reply.as_bytes()).await.unwrap();
                bearers.push(bearer);
            }
            bearers
        });
        let issued = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&issued);
        let issue: Issue = Arc::new(move || {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(if n == 0 { "stale" } else { "fresh" }.to_owned()) })
        });
        let http = Http::new(&origin, issue).unwrap();
        let answer = http.post("/api/ping", &json!({})).await.unwrap();
        assert_eq!(answer, json!({}));
        assert_eq!(server.await.unwrap(), ["stale", "fresh"]);
        assert_eq!(issued.load(Ordering::SeqCst), 2);
    }

    const REFUSED: &str =
        "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
    const ANSWERED: &str = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";

    fn numbered_sessions() -> (Arc<AtomicUsize>, Issue) {
        let issued = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&issued);
        let issue: Issue = Arc::new(move || {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(format!("session-{n}")) })
        });
        (issued, issue)
    }

    async fn asked(listener: &tokio::net::TcpListener) -> (tokio::net::TcpStream, String) {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = vec![0u8; 16384];
        let read = socket.read(&mut request).await.unwrap();
        let text = String::from_utf8_lossy(&request[..read]).into_owned();
        (socket, text)
    }

    #[tokio::test]
    async fn a_late_refusal_of_an_old_session_keeps_the_new_one() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (issued, issue) = numbered_sessions();
        let http = Http::new(&origin, issue).unwrap();
        let server = async {
            let (mut first, _) = asked(&listener).await;
            let (mut late, _) = asked(&listener).await;
            first.write_all(REFUSED.as_bytes()).await.unwrap();
            let (mut repeated, _) = asked(&listener).await;
            repeated.write_all(ANSWERED.as_bytes()).await.unwrap();
            drop((first, repeated));
            late.write_all(REFUSED.as_bytes()).await.unwrap();
            drop(late);
            let (mut again, text) = asked(&listener).await;
            again.write_all(ANSWERED.as_bytes()).await.unwrap();
            text
        };
        let body = json!({});
        let exchange = async {
            tokio::join!(
                server,
                http.post("/api/ping", &body),
                http.post("/api/ping", &body)
            )
        };
        let (text, one, two) = tokio::time::timeout(std::time::Duration::from_secs(5), exchange)
            .await
            .expect("both requests repeat once");
        assert!(one.is_ok() && two.is_ok(), "{one:?} {two:?}");
        assert!(text.contains("Bearer session-1"), "{text}");
        assert_eq!(issued.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_preview_tunnel_whose_session_is_refused_opens_with_a_new_one() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (issued, issue) = numbered_sessions();
        let http = Http::new(&origin, issue).unwrap();
        let server = async {
            let (mut socket, _) = asked(&listener).await;
            socket.write_all(REFUSED.as_bytes()).await.unwrap();
            drop(socket);
            let (socket, _) = listener.accept().await.unwrap();
            tokio_tungstenite::accept_async(socket).await
        };
        let (served, opened) = tokio::join!(
            tokio::time::timeout(std::time::Duration::from_secs(5), server),
            http.tunnel(3000)
        );
        assert!(opened.is_ok(), "{:?}", opened.err());
        assert!(served.unwrap().is_ok());
        assert_eq!(issued.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_preview_tunnel_never_sends_its_session_in_the_clear_to_an_https_address() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("https://{}", listener.local_addr().unwrap());
        let (_, issue) = numbered_sessions();
        let http = Http::new(&origin, issue).unwrap();
        let seen = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut sent = Vec::new();
            let _ = tokio::time::timeout(
                std::time::Duration::from_millis(300),
                socket.read_to_end(&mut sent),
            )
            .await;
            String::from_utf8_lossy(&sent).into_owned()
        });
        let opened =
            tokio::time::timeout(std::time::Duration::from_secs(2), http.tunnel(3000)).await;
        assert!(!matches!(opened, Ok(Ok(_))));
        let sent = tokio::time::timeout(std::time::Duration::from_secs(2), seen).await;
        assert!(!matches!(sent, Ok(Ok(text)) if text.to_lowercase().contains("bearer")));
    }

    const KEY_SHARE_EXTENSION: u16 = 0x0033;
    const X25519MLKEM768: u16 = 0x11EC;

    #[tokio::test]
    async fn an_https_request_offers_the_hybrid_post_quantum_key_share_first() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("https://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut header = [0u8; 5];
            socket.read_exact(&mut header).await.unwrap();
            let mut handshake = vec![0u8; usize::from(u16::from_be_bytes([header[3], header[4]]))];
            socket.read_exact(&mut handshake).await.unwrap();
            handshake
        });
        let issue: Issue = Arc::new(|| Box::pin(async { Ok("token".to_owned()) }));
        let http = Http::new(&origin, issue).unwrap();
        assert!(http.post("/api/ping", &json!({})).await.is_err());
        assert_eq!(
            first_key_share_group(&server.await.unwrap()),
            Some(X25519MLKEM768)
        );
    }

    fn first_key_share_group(handshake: &[u8]) -> Option<u16> {
        let be16 = |at: usize| {
            Some(u16::from_be_bytes([
                *handshake.get(at)?,
                *handshake.get(at + 1)?,
            ]))
        };
        let mut at = 4 + 2 + 32;
        at += 1 + usize::from(*handshake.get(at)?);
        at += 2 + usize::from(be16(at)?);
        at += 1 + usize::from(*handshake.get(at)?);
        let end = at + 2 + usize::from(be16(at)?);
        at += 2;
        while at + 4 <= end {
            let (kind, len) = (be16(at)?, usize::from(be16(at + 2)?));
            if kind == KEY_SHARE_EXTENSION {
                return be16(at + 6);
            }
            at += 4 + len;
        }
        None
    }
}
