use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};
use reqwest::Url;

use crate::{Task, TransferControl};

const ENGINE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/aria2-engine.bin"));

pub(super) fn required(url: &Url, output: &Path) -> Result<bool> {
    match url.scheme() {
        "http" | "https" => Ok(has_suffix(output, &["torrent", "metalink", "meta4"])),
        "ftp" | "sftp" => Ok(true),
        "magnet" => {
            ensure!(
                url.query_pairs()
                    .any(|(key, value)| key == "xt" && value.starts_with("urn:btih:")),
                "無效的 BT 磁力連結"
            );
            Ok(true)
        }
        "file" => {
            let source = url.to_file_path().ok().context("種子檔路徑無效")?;
            ensure!(
                has_suffix(&source, &["torrent", "metalink", "meta4"]) && source.is_file(),
                "請選擇存在的種子或 Metalink 檔案"
            );
            Ok(true)
        }
        _ => bail!("下載來源類型不支援"),
    }
}

pub(super) fn has_suffix(path: &Path, suffixes: &[&str]) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| {
            suffixes
                .iter()
                .any(|suffix| ext.eq_ignore_ascii_case(suffix))
        })
}

pub(super) fn download(
    task: &Task,
    folder: &Path,
    data: &Path,
    id: usize,
    control: Option<&TransferControl>,
) -> Result<()> {
    let url = Url::parse(&task.url)?;
    std::fs::create_dir_all(folder)?;
    let bundled = std::env::current_exe()?.with_file_name("aria2c.exe");
    let extracted = if ENGINE.is_empty() {
        None
    } else {
        let location = tempfile::Builder::new()
            .prefix("samuget-aria2-")
            .tempdir_in(data)?;
        std::fs::write(location.path().join("aria2c.exe"), ENGINE)?;
        Some(location)
    };
    let executable = if let Some(location) = &extracted {
        std::path::absolute(location.path().join("aria2c.exe"))?
    } else if bundled.is_file() {
        bundled
    } else {
        PathBuf::from("aria2c")
    };
    let mut command = Command::new(executable);
    command
        .args([
            "--no-conf",
            "--seed-time=0",
            "--bt-stop-timeout=120",
            "--summary-interval=0",
            "--console-log-level=error",
            "--auto-file-renaming=false",
            "--allow-overwrite=false",
            "--check-integrity=true",
            "--follow-torrent=mem",
            "--follow-metalink=mem",
        ])
        .arg("--dht-file-path")
        .arg(std::path::absolute(data.join(format!("dht-{id}.dat")))?)
        .arg("--dht-file-path6")
        .arg(std::path::absolute(data.join(format!("dht6-{id}.dat")))?)
        .arg("--dir")
        .arg(folder)
        .stdin(Stdio::null());
    if matches!(url.scheme(), "ftp" | "sftp") {
        command.arg("--out").arg(crate::destination::PAYLOAD);
    }
    let rpc = control
        .map(|_| super::aria2_rpc::Rpc::configure(&mut command))
        .transpose()?;
    command.arg("--");
    if url.scheme() == "file" {
        command.arg(url.to_file_path().ok().context("種子檔路徑無效")?);
    } else {
        command.arg(url.as_str());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    if let (Some(rpc), Some(control)) = (rpc, control) {
        return rpc.run(command, control);
    }
    let result = command.output().context("無法啟動 aria2 下載引擎")?;
    ensure!(
        result.status.success(),
        "aria2 下載失敗（{}）",
        result.status
    );
    Ok(())
}
