use std::{
    io::Write,
    time::{Duration, Instant},
};

use reqwest::{Client, Response, StatusCode, header, redirect::Policy};

use crate::file::Store;

const CONNECT: Duration = Duration::from_secs(30);
const SILENCE: Duration = Duration::from_secs(60);
const GLANCE: Duration = Duration::from_millis(250);
const TOLD_EVERY: Duration = Duration::from_millis(500);
const REDIRECTS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Loaded {
    Whole,
    Ended,
    Interrupted,
}

pub(crate) struct Told {
    pub(crate) loaded: u64,
    pub(crate) seconds_left: Option<u64>,
}

struct Speed {
    began: Instant,
    from: u64,
    told: Option<Instant>,
}

impl Speed {
    fn told(&mut self, loaded: u64, total: u64) -> Option<Told> {
        if self.told.is_some_and(|told| told.elapsed() < TOLD_EVERY) {
            return None;
        }
        self.told = Some(Instant::now());
        let seconds = self.began.elapsed().as_secs_f64();
        let speed = (loaded - self.from) as f64 / seconds.max(0.001);
        let left = total.saturating_sub(loaded) as f64 / speed;
        Some(Told {
            loaded,
            seconds_left: (seconds > 2.0 && left.is_finite()).then_some(left.ceil() as u64),
        })
    }
}

fn client(only_https: bool) -> Option<Client> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    Client::builder()
        .https_only(only_https)
        .redirect(Policy::limited(REDIRECTS))
        .referer(false)
        .connect_timeout(CONNECT)
        .build()
        .ok()
}

fn begins_at(response: &Response, loaded: u64, total: u64) -> bool {
    let range = response.headers().get(header::CONTENT_RANGE);
    let range = range.and_then(|range| range.to_str().ok());
    range == Some(&format!("bytes {loaded}-{}/{total}", total - 1))
}

async fn load(
    store: &Store,
    only_https: bool,
    ended: &dyn Fn() -> bool,
    tell: &dyn Fn(Told),
) -> Option<Loaded> {
    let source = store.source();
    let (mut file, mut loaded) = store.append().ok()?;
    if loaded > source.bytes {
        file.set_len(0).ok()?;
        loaded = 0;
    }
    if loaded == source.bytes {
        return Some(Loaded::Whole);
    }
    let mut request = client(only_https)?.get(&source.url);
    if loaded > 0 {
        request = request.header(header::RANGE, format!("bytes={loaded}-"));
    }
    let mut asked = std::pin::pin!(request.send());
    let mut response = loop {
        match tokio::time::timeout(GLANCE, &mut asked).await {
            Ok(response) => break response.ok()?,
            Err(_) if ended() => return Some(Loaded::Ended),
            Err(_) => {}
        }
    };
    match response.status() {
        StatusCode::PARTIAL_CONTENT if begins_at(&response, loaded, source.bytes) => {}
        StatusCode::OK => {
            file.set_len(0).ok()?;
            loaded = 0;
        }
        _ => return None,
    }
    let mut speed = Speed {
        began: Instant::now(),
        from: loaded,
        told: None,
    };
    let mut heard = Instant::now();
    loop {
        if ended() {
            return Some(Loaded::Ended);
        }
        let Ok(chunk) = tokio::time::timeout(GLANCE, response.chunk()).await else {
            if heard.elapsed() > SILENCE {
                return None;
            }
            continue;
        };
        let Some(chunk) = chunk.ok()? else {
            break;
        };
        heard = Instant::now();
        loaded += chunk.len() as u64;
        if loaded > source.bytes {
            store.drop_part();
            return None;
        }
        file.write_all(&chunk).ok()?;
        if let Some(told) = speed.told(loaded, source.bytes) {
            tell(told);
        }
    }
    (loaded == source.bytes).then_some(Loaded::Whole)
}

pub(crate) fn download(
    store: &Store,
    only_https: bool,
    ended: &dyn Fn() -> bool,
    tell: &dyn Fn(Told),
) -> Loaded {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    runtime
        .ok()
        .and_then(|runtime| runtime.block_on(load(store, only_https, ended, tell)))
        .unwrap_or(Loaded::Interrupted)
}
