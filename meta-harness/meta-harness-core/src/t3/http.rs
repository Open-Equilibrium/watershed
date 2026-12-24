use std::sync::Arc;

use futures_util::future::BoxFuture;
use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, RANGE};
use reqwest::redirect::Policy;
use reqwest::{Method, Response, StatusCode, Url};
use serde_json::Value;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::Response as WsResponse;

use crate::thread::Form;
use crate::util::TIMEOUT;

pub(crate) type Issue = Arc<dyn Fn() -> BoxFuture<'static, Result<String, String>> + Send + Sync>;

pub(crate) use crate::util::Socket;

const ORCHESTRATION_PROTOCOL: u32 = 2;
const PROTOCOL_HEADER: &str = "x-t3-orchestration-protocol";
const MAX_BYTES: usize = 50 * 1024 * 1024;
const MAX_REFUSAL_BYTES: usize = 4096;
const TUNNEL_DISABLED: &str = "x-t3-tunnel-disabled";
const TUNNEL_PORT_REFUSED: &str = "x-t3-tunnel-port-refused";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fetched {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FilePart {
    pub offset: u64,
    pub length: u32,
}

impl FilePart {
    fn last(self) -> u64 {
        self.offset
            .saturating_add(u64::from(self.length).saturating_sub(1))
    }

    fn answered(self, range: &str) -> Option<(u64, u64)> {
        let (unit, span) = range.split_once(' ')?;
        let (span, size) = span.split_once('/')?;
        let (first, last) = span.split_once('-')?;
        let size = size.parse::<u64>().ok()?;
        let wanted = self.last().min(size.checked_sub(1)?);
        let exact = unit.eq_ignore_ascii_case("bytes")
            && first.parse() == Ok(self.offset)
            && last.parse() == Ok(wanted);
        (exact && self.offset <= wanted).then(|| (size, wanted - self.offset + 1))
    }
}

#[derive(Clone, Copy)]
enum Body<'a> {
    Empty,
    EmptyForPart(FilePart),
    Json(&'a Value),
    Form(&'a Form),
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
        self.fetch(self.route(path)?, MAX_BYTES).await
    }

    pub async fn get_part(&self, path: &str, part: FilePart) -> Result<(u64, Vec<u8>), String> {
        let response = self
            .request(Method::GET, self.route(path)?, Body::EmptyForPart(part))
            .await?;
        let refused = || "T3 did not send the part of the file asked for.".to_owned();
        let (size, length) = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|value| part.answered(value.to_str().ok()?))
            .filter(|_| response.status() == StatusCode::PARTIAL_CONTENT)
            .ok_or_else(refused)?;
        let limit = (part.length as usize).min(MAX_BYTES);
        let bytes = read_capped(response, limit)
            .await?
            .filter(|bytes| bytes.len() as u64 == length)
            .ok_or_else(refused)?;
        Ok((size, bytes))
    }

    async fn fetch(&self, url: Url, limit: usize) -> Result<Fetched, String> {
        let response = self.request(Method::GET, url, Body::Empty).await?;
        let mime_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_owned();
        let bytes = read_capped(response, limit).await?.ok_or_else(|| {
            let limit = limit / (1024 * 1024);
            format!("This file is too large to read here: the limit is {limit} MB.")
        })?;
        Ok(Fetched { mime_type, bytes })
    }

    pub async fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.json(Method::POST, self.route(path)?, Body::Json(body))
            .await
    }

    pub async fn history(
        &self,
        thread: &str,
        cursor: &str,
        view: Option<&str>,
    ) -> Result<Value, String> {
        let mut url = self.route("/api/orchestration/threads")?;
        url.path_segments_mut()
            .map_err(|()| "T3's address has no path.".to_owned())?
            .extend([thread, "history"]);
        url.query_pairs_mut()
            .append_pair("cursor", cursor)
            .extend_pairs(view.map(|view| ("view", view)));
        self.json(Method::GET, url, Body::Empty).await
    }

    async fn json(&self, method: Method, url: Url, body: Body<'_>) -> Result<Value, String> {
        let response = self.request(method, url, body).await?;
        let bytes = read_capped(response, MAX_BYTES)
            .await?
            .ok_or_else(|| format!("T3 answered with more than {MAX_BYTES} bytes"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("T3 answered with no JSON: {e}"))
    }

    async fn request(&self, method: Method, url: Url, body: Body<'_>) -> Result<Response, String> {
        let response = self
            .authenticated(
                |token| self.send(&method, &url, body, token),
                |response| response.status() == StatusCode::UNAUTHORIZED,
            )
            .await?;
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
        body: Body<'_>,
        token: String,
    ) -> Result<Response, String> {
        let mut request = self
            .client
            .request(method.clone(), url.clone())
            .bearer_auth(token)
            .header(PROTOCOL_HEADER, ORCHESTRATION_PROTOCOL);
        request = match body {
            Body::Empty => request,
            Body::EmptyForPart(part) => {
                request.header(RANGE, format!("bytes={}-{}", part.offset, part.last()))
            }
            Body::Json(body) => request.json(body),
            Body::Form(form) => request
                .header(CONTENT_TYPE, &form.content_type)
                .body(form.body.clone()),
        };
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

    pub async fn orchestration(&self) -> Result<Socket, String> {
        let url = self
            .origin
            .join(&format!(
                "/ws?orchestrationProtocol={ORCHESTRATION_PROTOCOL}\
                 &clientCapabilities=httpUsageLimitSources"
            ))
            .map_err(|e| e.to_string())?;
        self.socket(url)
            .await?
            .map_err(|response| format!("T3 refused the connection: {}", response.status()))
    }

    pub async fn tunnel(&self, port: u16) -> Result<Socket, String> {
        self.socket(self.route(&format!("/api/preview/tunnel?port={port}"))?)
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
        let mut url = self.browser_route("ws", thread, tab)?;
        url.query_pairs_mut()
            .append_pair("maxWidth", &width.to_string())
            .append_pair("maxHeight", &height.to_string());
        self.socket(url).await?.map_err(|refusal| {
            format!(
                "T3 refused to show the server browser tab: {}",
                refusal.status()
            )
        })
    }

    fn browser_route(&self, route: &str, thread: &str, tab: &str) -> Result<Url, String> {
        let mut url = self.route(&format!("/api/preview-stream/{route}"))?;
        url.query_pairs_mut()
            .append_pair("threadId", thread)
            .append_pair("tabId", tab);
        Ok(url)
    }

    pub async fn browser_download(
        &self,
        thread: &str,
        tab: &str,
        id: &str,
        limit: usize,
    ) -> Result<Fetched, String> {
        let mut url = self.browser_route("download", thread, tab)?;
        url.query_pairs_mut().append_pair("id", id);
        self.fetch(url, limit).await
    }

    pub async fn browser_upload(
        &self,
        thread: &str,
        tab: &str,
        chooser: &str,
        form: &Form,
    ) -> Result<(), String> {
        let mut url = self.browser_route("upload", thread, tab)?;
        url.query_pairs_mut().append_pair("chooser", chooser);
        self.request(Method::POST, url, Body::Form(form))
            .await
            .map(drop)
    }

    async fn socket(
        &self,
        mut url: Url,
    ) -> Result<Result<Socket, Box<WsResponse<Option<Vec<u8>>>>>, String> {
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme)
            .map_err(|()| "T3's address cannot carry a WebSocket.".to_owned())?;
        self.authenticated(
            |token| open_socket(&url, token),
            |reply| matches!(reply, Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED),
        )
        .await
    }

    async fn authenticated<T, F: Future<Output = Result<T, String>> + Send>(
        &self,
        send: impl Fn(String) -> F,
        refused: impl Fn(&T) -> bool,
    ) -> Result<T, String> {
        let token = self.bearer().await?;
        let reply = send(token.clone()).await?;
        if !refused(&reply) {
            return Ok(reply);
        }
        drop(reply);
        self.token.lock().await.take_if(|current| *current == token);
        send(self.bearer().await?).await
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

async fn open_socket(
    url: &Url,
    token: String,
) -> Result<Result<Socket, Box<WsResponse<Option<Vec<u8>>>>>, String> {
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|e| format!("T3's WebSocket address is not valid: {e}"))?;
    request.headers_mut().insert(
        "authorization",
        format!("Bearer {token}")
            .parse()
            .map_err(|_| "The T3 token is no header value.".to_owned())?,
    );
    let opening = tokio_tungstenite::connect_async_with_config(request, None, true);
    match tokio::time::timeout(TIMEOUT, opening).await {
        Err(_) => Err("T3 did not open the WebSocket in time.".to_owned()),
        Ok(Ok((socket, _))) => Ok(Ok(socket)),
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(response))) => Ok(Err(response)),
        Ok(Err(error)) => Err(format!("T3 did not open the WebSocket: {error}")),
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

async fn read_capped(mut response: Response, limit: usize) -> Result<Option<Vec<u8>>, String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("T3 stopped answering: {}", e.without_url()))?
    {
        if bytes.len() + chunk.len() > limit {
            return Ok(None);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::{FilePart, Http, Issue};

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
    async fn an_asset_redirect_never_leaves_the_api() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http = Http::new(
            &format!("http://{}", listener.local_addr().unwrap()),
            numbered_sessions().1,
        )
        .unwrap();
        let server = async {
            let (mut client, _) = asked(&listener).await;
            client.write_all(b"HTTP/1.1 302 Found\r\nLocation: /login\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
            drop(listener);
        };
        let (reply, ()) = tokio::join!(http.get("/api/assets/test"), server);
        assert!(reply.unwrap_err().contains("302"));
    }

    #[tokio::test]
    async fn an_asset_past_the_limit_is_refused_while_it_arrives() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let http = Http::new(&origin, numbered_sessions().1).unwrap();
        let server = async {
            let (mut client, _) = asked(&listener).await;
            client
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let part = vec![0u8; 1024 * 1024];
            while client.write_all(&part).await.is_ok() {}
        };
        let (reply, ()) = tokio::join!(http.get("/api/assets/endless"), server);
        assert_eq!(
            reply.unwrap_err(),
            "This file is too large to read here: the limit is 50 MB."
        );
    }

    #[tokio::test]
    async fn a_part_of_a_file_says_how_large_the_file_is_and_a_whole_answer_is_refused() {
        const RANGES: [(&str, &str); 9] = [
            ("bytes 5-6/7", "ab"),
            ("bytes 0-2/9", "abc"),
            ("bytes 5-6/9", "ab"),
            ("bytes 5-7/9", "ab"),
            ("bytes 5-7/7", "abc"),
            ("bytes 5-4/9", ""),
            ("lines 5-7/9", "abc"),
            ("bytes */9", "abc"),
            ("bytes 5-7/*", "abc"),
        ];
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let http = Http::new(&origin, numbered_sessions().1).unwrap();
        let server = async {
            for reply in [
                "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 5-7/9000000000\r\ncontent-length: 3\r\nconnection: close\r\n\r\nabc",
                "HTTP/1.1 206 Partial Content\r\ncontent-range: Bytes 5-8/9\r\ncontent-length: 4\r\nconnection: close\r\n\r\nabcd",
                "HTTP/1.1 200 OK\r\ncontent-length: 3\r\nconnection: close\r\n\r\nabc",
            ] {
                let (mut client, request) = asked(&listener).await;
                assert!(request.contains("range: bytes=5-7\r\n"), "{request}");
                client.write_all(reply.as_bytes()).await.unwrap();
            }
            for (range, body) in RANGES {
                let (mut client, _) = asked(&listener).await;
                let length = body.len();
                let reply = format!(
                    "HTTP/1.1 206 Partial Content\r\ncontent-range: {range}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
                );
                client.write_all(reply.as_bytes()).await.unwrap();
            }
        };
        let part = FilePart {
            offset: 5,
            length: 3,
        };
        let client = async {
            assert_eq!(
                http.get_part("/api/assets/disk.dmg", part).await,
                Ok((9_000_000_000, b"abc".to_vec()))
            );
            for _ in 0..2 {
                assert!(http.get_part("/api/assets/disk.dmg", part).await.is_err());
            }
            for (at, (range, body)) in RANGES.into_iter().enumerate() {
                let read = http.get_part("/api/assets/disk.dmg", part).await;
                if at == 0 {
                    assert_eq!(read, Ok((7, body.into())), "{range}");
                } else {
                    assert!(read.is_err(), "{range}");
                }
            }
        };
        tokio::join!(client, server);
    }

    #[tokio::test]
    async fn a_late_refusal_of_an_old_session_keeps_the_new_one() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (issued, issue) = numbered_sessions();
        let http = Http::new(&origin, issue).unwrap();
        let server = async {
            let (mut first, original) = asked(&listener).await;
            assert!(original.contains("Bearer session-0"));
            let (mut late, _) = asked(&listener).await;
            first.write_all(REFUSED.as_bytes()).await.unwrap();
            let (mut repeated, refreshed) = asked(&listener).await;
            assert!(refreshed.contains("Bearer session-1"));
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
        assert_eq!(one.unwrap(), json!({}));
        assert_eq!(two.unwrap(), json!({}));
        assert!(text.contains("Bearer session-1"), "{text}");
        assert_eq!(issued.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_download_names_its_tab_and_stops_at_the_limit() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let http = Http::new(&origin, numbered_sessions().1).unwrap();
        for (limit, accepted) in [(2, true), (1, false)] {
            let server = async {
                let (mut socket, text) = asked(&listener).await;
                socket.write_all(ANSWERED.as_bytes()).await.unwrap();
                text
            };
            let (text, reply) =
                tokio::join!(server, http.browser_download("t 1", "tab&1", "d=1", limit));
            assert!(
                text.starts_with(
                    "GET /api/preview-stream/download?threadId=t+1&tabId=tab%261&id=d%3D1 "
                ),
                "{text}"
            );
            assert_eq!(reply.is_ok(), accepted);
        }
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
