use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::TransferControl;

pub(super) struct Rpc {
    client: reqwest::blocking::Client,
    endpoint: String,
    token: String,
}

impl Rpc {
    pub fn configure(command: &mut Command) -> Result<Self> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| anyhow::anyhow!("無法產生 aria2 控制憑證"))?;
        let secret = format!("{:032x}", u128::from_be_bytes(random));
        command
            .args([
                "--enable-rpc=true",
                "--rpc-listen-all=false",
                "--rpc-allow-origin-all=false",
            ])
            .arg(format!("--rpc-listen-port={port}"))
            .arg(format!("--rpc-secret={secret}"));
        Ok(Self {
            client: reqwest::blocking::Client::builder()
                .no_proxy()
                .timeout(Duration::from_millis(500))
                .build()?,
            endpoint: format!("http://127.0.0.1:{port}/jsonrpc"),
            token: format!("token:{secret}"),
        })
    }

    pub fn run(self, mut command: Command, control: &TransferControl) -> Result<()> {
        let mut child = command
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("無法啟動 aria2 下載引擎")?;
        let result = self.monitor(&mut child, control);
        if child.try_wait()?.is_none() {
            let _ = self.call("aria2.shutdown", &[]);
            let deadline = Instant::now() + Duration::from_secs(3);
            while child.try_wait()?.is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(80));
            }
            if child.try_wait()?.is_none() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        result
    }

    fn call(&self, method: &str, args: &[Value]) -> Result<Value> {
        let mut params = vec![json!(self.token)];
        params.extend_from_slice(args);
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let response = self
            .client
            .post(&self.endpoint)
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()?
            .error_for_status()?;
        let mut parsed: Value = serde_json::from_reader(response)?;
        ensure!(parsed.get("result").is_some(), "aria2 控制命令失敗");
        Ok(parsed["result"].take())
    }

    fn monitor(&self, child: &mut Child, control: &TransferControl) -> Result<()> {
        let timeout = Duration::from_secs(10);
        let mut last_contact = Instant::now();
        let mut paused = false;
        loop {
            if let Some(status) = child.try_wait()? {
                bail!("aria2 提前結束（{status}）");
            }
            ensure!(!control.cancelled(), "下載已停止");
            if let Ok(state) = self.call("aria2.getGlobalStat", &[]) {
                last_contact = Instant::now();
                if state["numActive"] == "0"
                    && state["numWaiting"] == "0"
                    && state["numStopped"] != "0"
                {
                    let results = self.call(
                        "aria2.tellStopped",
                        &[0.into(), 1000.into(), json!(["status"])],
                    )?;
                    ensure!(
                        results.as_array().is_some_and(|results| !results.is_empty()
                            && results.iter().all(|item| item["status"] == "complete")),
                        "aria2 下載失敗"
                    );
                    return Ok(());
                }
                let requested = control.paused();
                if paused != requested {
                    let method = if requested {
                        "aria2.forcePauseAll"
                    } else {
                        "aria2.unpauseAll"
                    };
                    self.call(method, &[])?;
                    paused = requested;
                    control.acknowledge_pause(paused);
                }
                if !paused
                    && state["numActive"] != "0"
                    && let Ok(active) = self.call(
                        "aria2.tellActive",
                        &[json!(["totalLength", "completedLength", "followedBy"])],
                    )
                    && let Some(active) = active.as_array()
                {
                    let (completed, total) =
                        active
                            .iter()
                            .fold((0_u64, 0_u64), |(completed, total), task| {
                                if task["followedBy"]
                                    .as_array()
                                    .is_some_and(|next| !next.is_empty())
                                {
                                    return (completed, total);
                                }
                                let bytes = |key| {
                                    task[key]
                                        .as_str()
                                        .and_then(|value| value.parse::<u64>().ok())
                                        .unwrap_or(0)
                                };
                                (
                                    completed.saturating_add(bytes("completedLength")),
                                    total.saturating_add(bytes("totalLength")),
                                )
                            });
                    control.report_progress(completed, total);
                }
            }
            ensure!(
                last_contact.elapsed() < timeout,
                "無法連線到 aria2 控制服務"
            );
            std::thread::sleep(Duration::from_millis(180));
        }
    }
}
