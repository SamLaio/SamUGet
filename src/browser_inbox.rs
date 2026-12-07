use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use tiny_http::{Method, Request, Response, Server};

const ADDRESS: &str = "127.0.0.1:37241";
const MAX_URL_BYTES: usize = 8192;

pub(super) struct BrowserInbox {
    pub code: String,
    pub urls: Receiver<String>,
    stopping: Arc<AtomicBool>,
}

impl BrowserInbox {
    pub fn open(directory: &Path, context: eframe::egui::Context) -> Result<Self> {
        let server = Server::http(ADDRESS)
            .map_err(|error| anyhow!("{error}"))
            .context("無法開啟油猴連線")?;
        let code = pairing_code(directory)?;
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
                            let status = receive(&mut request, &thread_code, &sender);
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
            stopping,
        })
    }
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

fn receive(request: &mut Request, code: &str, sender: &SyncSender<String>) -> u16 {
    if request.method() != &Method::Post || request.url() != "/download" {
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
    match sender.try_send(source) {
        Ok(()) => 202,
        Err(TrySendError::Full(_)) => 429,
        Err(TrySendError::Disconnected(_)) => 503,
    }
}
