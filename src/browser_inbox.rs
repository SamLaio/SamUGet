use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use tiny_http::{Method, Request, Response, Server};

const ADDRESS: &str = "127.0.0.1:37241";
const MAX_URL_BYTES: usize = 8192;

pub(super) struct BrowserInbox {
    pub code: String,
    pub urls: Receiver<BrowserDownload>,
    bypass: Arc<RwLock<Vec<String>>>,
    stopping: Arc<AtomicBool>,
}

pub(super) struct BrowserDownload {
    pub source: String,
    pub name_from_response: bool,
    pub referer: Option<String>,
    pub headers: HeaderMap,
}

impl BrowserInbox {
    pub fn open(directory: &Path, context: eframe::egui::Context) -> Result<Self> {
        let server = Server::http(ADDRESS)
            .map_err(|error| anyhow!("{error}"))
            .context("無法開啟油猴連線")?;
        let code = pairing_code(directory)?;
        let bypass = match fs::read(directory.join("browser-bypass.json")) {
            Ok(data) => serde_json::from_slice(&data).context("無法讀取下載略過清單")?,
            Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        let bypass = Arc::new(RwLock::new(bypass));
        let thread_bypass = Arc::clone(&bypass);
        let (sender, urls) = mpsc::sync_channel(8);
        let stopping = Arc::new(AtomicBool::new(false));
        let thread_code = code.clone();
        let thread_stopping = Arc::clone(&stopping);
        std::thread::Builder::new()
            .name("browser-inbox".into())
            .spawn(move || {
                while !thread_stopping.load(Ordering::Relaxed) {
                    match server.recv_timeout(Duration::from_millis(250)) {
                        Ok(Some(mut request)) => {
                            let status =
                                receive(&mut request, &thread_code, &sender, &thread_bypass);
                            if status == 202 {
                                context.request_repaint();
                            }
                            let _ = request.respond(Response::empty(status));
                        }
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
            })?;
        Ok(Self {
            code,
            urls,
            bypass,
            stopping,
        })
    }

    pub fn bypass_text(&self) -> String {
        self.bypass
            .read()
            .expect("bypass list lock poisoned")
            .join("\n")
    }

    pub fn save_bypass(&self, directory: &Path, text: &str) -> Result<()> {
        let mut rules = Vec::new();
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            let valid = if line.contains("://") {
                bypass_url(line).is_some()
            } else {
                bypass_url(&format!("https://{line}")).is_some_and(|url| {
                    url.host_str()
                        .is_some_and(|host| host.eq_ignore_ascii_case(line))
                })
            };
            anyhow::ensure!(valid, "請輸入主機名稱或不含查詢參數的 HTTP／HTTPS 網址");
            rules.push(line.to_owned());
        }
        crate::save(&directory.join("browser-bypass.json"), &rules)?;
        *self.bypass.write().expect("bypass list lock poisoned") = rules;
        Ok(())
    }
}

fn bypass_url(rule: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(rule).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

fn should_bypass(source: &reqwest::Url, rules: &[String]) -> bool {
    if !matches!(source.scheme(), "http" | "https") {
        return false;
    }
    rules.iter().any(|rule| {
        if let Some(url) = bypass_url(rule) {
            let path = url.path().trim_end_matches('/');
            source.origin() == url.origin()
                && (source.path() == path
                    || source
                        .path()
                        .strip_prefix(path)
                        .is_some_and(|suffix| suffix.starts_with('/')))
        } else {
            source
                .host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case(rule))
        }
    })
}
impl Drop for BrowserInbox {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
    }
}

fn pairing_code(directory: &Path) -> Result<String> {
    let path = directory.join("browser-pairing-code");
    match fs::read_to_string(&path) {
        Ok(code) => {
            anyhow::ensure!(
                code.len() == 32 && code.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "油猴配對碼檔案格式不符"
            );
            return Ok(code);
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|error| anyhow!("無法產生配對碼：{error}"))?;
    let code = format!("{:032x}", u128::from_ne_bytes(bytes));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(code.as_bytes())?;
    file.persist_noclobber(path)?;
    Ok(code)
}

fn receive(
    request: &mut Request,
    code: &str,
    sender: &SyncSender<BrowserDownload>,
    bypass: &RwLock<Vec<String>>,
) -> u16 {
    if request.method() != &Method::Post
        || !matches!(request.url(), "/download" | "/download-direct")
    {
        return 404;
    }
    let header = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|header| header.field.equiv(name))
            .map(|header| header.value.as_str())
    };
    if header("Host") != Some(ADDRESS) || header("Authorization") != Some(code) {
        return 403;
    }
    let referer = if let Some(value) = header("X-Samuget-Referer") {
        if value.len() > MAX_URL_BYTES || crate::referer_header(value).is_err() {
            return 400;
        }
        Some(value.to_owned())
    } else {
        None
    };
    let mut headers = HeaderMap::new();
    for (local_name, outgoing_name) in [
        ("X-Samuget-Cookie", "cookie"),
        ("X-Samuget-User-Agent", "user-agent"),
        ("X-Samuget-Accept", "accept"),
        ("X-Samuget-Accept-Language", "accept-language"),
        (
            "X-Samuget-Upgrade-Insecure-Requests",
            "upgrade-insecure-requests",
        ),
        ("X-Samuget-Sec-Fetch-Dest", "sec-fetch-dest"),
        ("X-Samuget-Sec-Fetch-Mode", "sec-fetch-mode"),
        ("X-Samuget-Sec-Fetch-Site", "sec-fetch-site"),
        ("X-Samuget-Sec-Fetch-User", "sec-fetch-user"),
    ] {
        if let Some(value) = header(local_name) {
            if value.is_empty() || value.len() > MAX_URL_BYTES {
                return 400;
            }
            let Ok(mut value) = HeaderValue::from_str(value) else {
                return 400;
            };
            value.set_sensitive(outgoing_name == "cookie");
            headers.insert(HeaderName::from_static(outgoing_name), value);
        }
    }
    let Some(length) = request
        .body_length()
        .filter(|length| (1..=MAX_URL_BYTES).contains(length))
    else {
        return 413;
    };
    let mut body = vec![0; length];
    if request.as_reader().read_exact(&mut body).is_err() {
        return 400;
    }
    let Ok(source) = String::from_utf8(body) else {
        return 400;
    };
    if crate::validate_download_address(&source).is_err() {
        return 400;
    }
    if reqwest::Url::parse(&source)
        .is_ok_and(|url| should_bypass(&url, &bypass.read().expect("bypass list lock poisoned")))
    {
        return 409;
    }
    if !headers.is_empty()
        && !reqwest::Url::parse(&source).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str() == Some("d1.wcdn.date")
                && url.port_or_known_default() == Some(443)
                && url.path() == "/download"
                && url.username().is_empty()
                && url.password().is_none()
        })
    {
        return 400;
    }
    let name_from_response = request.url() == "/download-direct";
    if name_from_response
        && !reqwest::Url::parse(&source).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
    {
        return 400;
    }
    match sender.try_send(BrowserDownload {
        source,
        name_from_response,
        referer,
        headers,
    }) {
        Ok(()) => 202,
        Err(TrySendError::Full(_)) => 429,
        Err(TrySendError::Disconnected(_)) => 503,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypasses_matching_host_and_path_without_matching_lookalikes() {
        let rules = vec![
            "https://d1.wcdn.date/download".into(),
            "downloads.example.com".into(),
        ];
        for (url, expected) in [
            ("https://d1.wcdn.date/download?sign=test", true),
            ("https://d1.wcdn.date/download/more", true),
            ("https://d1.wcdn.date/downloads", false),
            ("https://d1.wcdn.date:8443/download", false),
            ("https://d1.wcdn.date.example.org/download", false),
            ("http://downloads.example.com/a.zip", true),
            ("https://sub.downloads.example.com/a.zip", false),
        ] {
            assert_eq!(
                should_bypass(&reqwest::Url::parse(url).unwrap(), &rules),
                expected,
                "{url}"
            );
        }
    }

    #[test]
    fn matching_requests_do_not_enter_the_download_queue() {
        let server = Server::http("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/download", server.server_addr().to_ip().unwrap());
        let (sender, receiver) = mpsc::sync_channel(2);
        let thread = std::thread::spawn(move || {
            let bypass = RwLock::new(vec!["https://d1.wcdn.date/download".into()]);
            for _ in 0..2 {
                let mut request = server
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                let status = receive(&mut request, "fixture-code", &sender, &bypass);
                request.respond(Response::empty(status)).unwrap();
            }
        });
        let client = reqwest::blocking::Client::new();
        for (source, expected) in [
            ("https://d1.wcdn.date/download?sign=fixture", 409),
            ("https://example.com/file.zip", 202),
        ] {
            let response = client
                .post(&endpoint)
                .header(reqwest::header::HOST, ADDRESS)
                .header(reqwest::header::AUTHORIZATION, "fixture-code")
                .body(source)
                .send()
                .unwrap();
            assert_eq!(response.status().as_u16(), expected);
        }
        thread.join().unwrap();
        assert_eq!(
            receiver.try_recv().unwrap().source,
            "https://example.com/file.zip"
        );
        assert!(receiver.try_recv().is_err());
    }
}
