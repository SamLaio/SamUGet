use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::{Parser, Subcommand};
use reqwest::{Url, blocking::Client};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

mod aria2;
mod aria2_rpc;
mod browser_inbox;
mod desktop;
mod destination;
#[cfg(windows)]
mod drop_target;
mod filename;
mod floating;
mod toolbar;
#[cfg(windows)]
mod tray;

#[derive(Parser)]
#[command(version = env!("CARGO_PKG_VERSION").trim_end_matches(".0"), about = "SamUGet 下載管理器")]
struct Args {
    #[arg(long, global = true, help = "任務資料目錄")]
    data_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 將 HTTP 或 HTTPS 網址加入佇列
    Add {
        url: Url,
        output: PathBuf,
        #[arg(skip)]
        name_from_response: bool,
        #[arg(skip)]
        referer: Option<String>,
        #[arg(long, help = "建立後立即下載")]
        start: bool,
        #[arg(long, conflicts_with = "start")]
        queue: bool,
    },
    /// 依來源檔名建立下載任務，支援磁力連結與種子檔
    AddTo {
        url: Url,
        folder: PathBuf,
        #[arg(long, help = "從實際下載回應取得檔名")]
        name_from_response: bool,
        #[arg(skip)]
        referer: Option<String>,
        #[arg(long, help = "建立後立即下載")]
        start: bool,
        #[arg(long, conflicts_with = "start")]
        queue: bool,
    },
    /// 列出任務與狀態
    List,
    /// 清除已完成任務的紀錄，保留下載檔案
    ClearCompleted,
    /// 刪除單一任務的紀錄與它的未完成暫存檔。
    Delete { id: usize },
    #[command(skip)]
    Resolve {
        conflict: destination::Conflict,
        choice: destination::Choice,
    },
    /// 將待下載任務排入桌面程式的自動下載佇列
    Queue { id: usize },
    /// 移動排隊中的任務到另一個任務之前或之後
    Reorder {
        id: usize,
        target: usize,
        #[arg(long)]
        after: bool,
    },
    /// 下載指定任務
    Run { id: usize },
}

#[derive(Clone, Deserialize, Serialize)]
struct Task {
    url: String,
    output: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    referer: Option<String>,
    completed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    name_from_response: bool,
    #[serde(default)]
    external: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queued_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    staging: Option<String>,
    #[serde(default)]
    staged: bool,
    #[serde(default)]
    overwrite: bool,
    #[serde(default)]
    deleted: bool,
}

pub fn run_desktop(data_dir: Option<PathBuf>) -> Result<()> {
    run_desktop_with_source(data_dir, None)
}

pub fn run_desktop_with_source(data_dir: Option<PathBuf>, source: Option<String>) -> Result<()> {
    desktop::open(data_directory(data_dir)?, source)
}

pub fn validate_download_address(source: &str) -> Result<()> {
    let url = reqwest::Url::parse(source)?;
    anyhow::ensure!(
        !source.chars().any(char::is_control)
            && matches!(url.scheme(), "http" | "https" | "ftp" | "sftp" | "magnet"),
        "不支援此下載網址"
    );
    Ok(())
}

fn data_directory(path: Option<PathBuf>) -> Result<PathBuf> {
    let directory = path
        .map_or_else(
            || dirs::data_local_dir().map(|path| path.join("SamUGet")),
            Some,
        )
        .context("找不到本機應用程式資料目錄，請指定 --data-dir")?;
    fs::create_dir_all(&directory)?;
    Ok(directory)
}

pub fn run_cli() -> Result<()> {
    let Args { data_dir, command } = Args::parse();
    let directory = data_directory(data_dir)?;
    let state = directory.join("tasks.json");
    if matches!(command, Command::List) {
        for (index, task) in load(&state)?.iter().enumerate() {
            if task.deleted {
                continue;
            }
            let status = if task.completed {
                "已完成"
            } else if task.queued_at.is_some() {
                "排隊中"
            } else {
                "待下載"
            };
            println!("{}\t{status}\t{}", index + 1, task.output.display());
        }
        return Ok(());
    }
    println!("{}", execute(&directory, command, None)?);
    Ok(())
}

#[derive(Default)]
struct TransferControl {
    browser_headers: Option<(String, reqwest::header::HeaderMap)>,
    task_id: AtomicUsize,
    paused: AtomicBool,
    pause_acknowledged: AtomicBool,
    cancelled: AtomicBool,
    percent: AtomicU8,
}

impl TransferControl {
    fn percent(&self) -> Option<u8> {
        self.percent.load(Ordering::Relaxed).checked_sub(1)
    }

    fn report_progress(&self, completed: u64, total: u64) {
        if total > 0 {
            let percent = ((u128::from(completed) * 100 / u128::from(total)).min(99)) as u8;
            self.percent.store(percent + 1, Ordering::Relaxed);
        }
    }
    fn task_id(&self) -> Option<usize> {
        let id = self.task_id.load(Ordering::Relaxed);
        (id != 0).then_some(id)
    }
    fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }
    fn pause(&self, paused: bool) {
        if !paused {
            self.pause_acknowledged.store(false, Ordering::Relaxed);
        }
        self.paused.store(paused, Ordering::Relaxed);
    }
    fn acknowledge_pause(&self, paused: bool) {
        self.pause_acknowledged.store(paused, Ordering::Relaxed);
    }
    fn holds_slot(&self) -> bool {
        !self.paused() || !self.pause_acknowledged.load(Ordering::Relaxed)
    }
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    fn wait_until_running(&self) -> Result<()> {
        while self.paused() && !self.cancelled() {
            self.acknowledge_pause(true);
            std::thread::sleep(Duration::from_millis(80));
        }
        ensure!(!self.cancelled(), "下載已停止");
        Ok(())
    }
}

fn execute(
    directory: &Path,
    command: Command,
    control: Option<&TransferControl>,
) -> Result<String> {
    let command = match command {
        Command::AddTo {
            url,
            folder,
            name_from_response,
            referer,
            start,
            queue,
        } => {
            ensure!(
                !name_from_response || matches!(url.scheme(), "http" | "https"),
                "只有 HTTP／HTTPS 支援從下載回應取得檔名"
            );
            let name = match url.scheme() {
                "http" | "https" if name_from_response => filename::suggested_name(None, &url),
                "http" | "https" => filename::resolve(&url)?,
                "magnet" => url
                    .query_pairs()
                    .find(|(key, _)| key == "dn")
                    .and_then(|(_, name)| filename::safe_name(&name))
                    .unwrap_or_else(|| "磁力連結".into()),
                "file" | "ftp" | "sftp" => filename::suggested_name(None, &url),
                _ => bail!("下載來源類型不支援"),
            };
            Command::Add {
                url,
                output: folder.join(name),
                name_from_response,
                referer,
                start,
                queue,
            }
        }
        command => command,
    };
    let state = directory.join("tasks.json");
    let state_lock_path = directory.join("tasks.lock");
    let lock = lock_file(&state_lock_path)?;
    lock.lock()?;
    let mut tasks = load(&state)?;
    let id = match command {
        Command::Add {
            url,
            output,
            name_from_response,
            referer,
            start,
            queue,
        } => {
            let external = !name_from_response && aria2::required(&url, &output)?;
            let check_name = !external || matches!(url.scheme(), "ftp" | "sftp");
            let output = std::path::absolute(output)?;
            ensure!(output.file_name().is_some(), "請指定輸出檔名");
            let request = destination::Source::Add {
                url: url.into(),
                referer,
                start,
                queue,
            };
            let output = if name_from_response {
                destination::choose(&tasks, output, request.clone(), None, true).or_else(
                    |error| match error.downcast::<destination::Conflict>() {
                        Ok(conflict) => destination::choose(
                            &tasks,
                            conflict.path,
                            request.clone(),
                            Some(&destination::Choice::Number),
                            true,
                        ),
                        Err(error) => Err(error),
                    },
                )?
            } else {
                destination::choose(&tasks, output, request.clone(), None, check_name)?
            };
            remember_download_folder(directory, &tasks, &output)?;
            let mut task = new_task(request, output, external, &tasks, false);
            task.name_from_response = name_from_response;
            tasks.push(task);
            save(&state, &tasks)?;
            if queue {
                return Ok(format!("任務 {} 已排入下載佇列", tasks.len()));
            }
            if !start {
                return Ok(format!("已建立任務 {}", tasks.len()));
            }
            tasks.len()
        }
        Command::ClearCompleted => {
            let transfers = lock_file(&directory.join("transfers.lock"))?;
            transfers
                .try_lock()
                .context("請等下載任務停止後再清除已完成任務")?;
            let folder_file = directory.join("last-download-folder.json");
            if !folder_file.exists()
                && let Some(folder) = tasks.last().and_then(|task| task.output.parent())
            {
                save(&folder_file, folder)?;
            }
            let removed = tasks.iter().filter(|task| task.completed).count();
            let count = tasks.len();
            tasks.retain(|task| !task.completed && !task.deleted);
            if tasks.len() != count {
                save(&state, &tasks)?;
            }
            return Ok(format!("已清除 {removed} 個已完成任務"));
        }
        Command::Delete { id } => {
            let task = tasks
                .get_mut(id.checked_sub(1).context("找不到指定的任務")?)
                .filter(|task| !task.deleted)
                .context("找不到指定的任務")?;
            let lease = output_lease(directory, &task.output)?;
            if !task.completed {
                destination::remove_staging(task)?;
            }
            *task = Task::removed();
            save(&state, &tasks)?;
            drop(lease);
            return Ok(format!("已刪除任務 {id}"));
        }
        Command::Resolve { conflict, choice } => match conflict.source {
            source @ destination::Source::Add { .. } => {
                let output = destination::choose(
                    &tasks,
                    conflict.path,
                    source.clone(),
                    Some(&choice),
                    true,
                )?;
                let destination::Source::Add {
                    url, start, queue, ..
                } = &source
                else {
                    unreachable!()
                };
                let external = matches!(Url::parse(url)?.scheme(), "ftp" | "sftp");
                let queue = *queue;
                let start = *start;
                remember_download_folder(directory, &tasks, &output)?;
                tasks.push(new_task(
                    source,
                    output,
                    external,
                    &tasks,
                    choice.replaces(),
                ));
                save(&state, &tasks)?;
                if !start {
                    return Ok(added_message(tasks.len(), queue));
                }
                tasks.len()
            }
            destination::Source::Run { id } => {
                let task = tasks
                    .get(id - 1)
                    .filter(|task| !task.deleted && !task.completed)
                    .context("找不到指定的任務")?;
                let _lease = output_lease(directory, &task.output)?;
                let output = destination::choose(
                    &tasks,
                    conflict.path,
                    destination::Source::Run { id },
                    Some(&choice),
                    true,
                )?;
                tasks[id - 1].output = output;
                tasks[id - 1].overwrite = choice.replaces();
                if !tasks[id - 1].staged {
                    tasks[id - 1].queued_at = Some(next_queue_position(&tasks));
                    save(&state, &tasks)?;
                    return Ok(format!("任務 {id} 已更新檔名並排入下載佇列"));
                }
                save(&state, &tasks)?;
                id
            }
            destination::Source::Publish { id, entry } => {
                let task = tasks
                    .get(id - 1)
                    .filter(|task| !task.deleted && !task.completed && task.staged)
                    .context("找不到待儲存的下載資料")?;
                let _lease = output_lease(directory, &task.output)?;
                let output = destination::choose(
                    &tasks,
                    conflict.path,
                    destination::Source::Publish {
                        id,
                        entry: entry.clone(),
                    },
                    Some(&choice),
                    true,
                )?;
                destination::publish_entry(task, &entry, &output, choice.replaces())?;
                id
            }
        },
        Command::Run { id } => id,
        Command::Queue { id } => {
            let position = next_queue_position(&tasks);
            let task = id
                .checked_sub(1)
                .and_then(|index| tasks.get_mut(index))
                .filter(|task| !task.deleted)
                .context("找不到指定的任務")?;
            ensure!(!task.completed, "任務已完成");
            if task.queued_at.is_none() {
                task.queued_at = Some(position);
                save(&state, &tasks)?;
            }
            return Ok(format!("任務 {id} 已排入下載佇列"));
        }
        Command::Reorder { id, target, after } => {
            if id == target {
                return Ok("下載順序維持原狀".into());
            }
            let mut queued: Vec<_> = tasks
                .iter()
                .enumerate()
                .filter_map(|(index, task)| (!task.completed).then_some((task.queued_at?, index)))
                .collect();
            queued.sort_unstable();
            let from = queued
                .iter()
                .position(|&(_, index)| index + 1 == id)
                .context("只能移動排隊中的任務")?;
            let moved = queued.remove(from);
            let to = queued
                .iter()
                .position(|&(_, index)| index + 1 == target)
                .context("目標任務已離開佇列，請在清單更新後再調整")?;
            queued.insert(to + usize::from(after), moved);
            for (order, (_, index)) in queued.into_iter().enumerate() {
                tasks[index].queued_at = Some(order as u64 + 1);
            }
            save(&state, &tasks)?;
            return Ok("已更新下載順序".into());
        }
        Command::List | Command::AddTo { .. } => unreachable!(),
    };
    let task = id
        .checked_sub(1)
        .and_then(|index| tasks.get_mut(index))
        .filter(|task| !task.deleted)
        .context("找不到指定的任務")?;
    ensure!(!task.completed, "任務已完成");
    let was_queued = task.queued_at.take().is_some();
    let task = task.clone();
    if was_queued {
        save(&state, &tasks)?;
    }
    let transfers = lock_file(&directory.join("transfers.lock"))?;
    transfers.try_lock_shared().context("目前無法開始下載")?;
    let _output_lock = output_lease(directory, &task.output)?;
    if destination::single_file(&task)
        && !task.name_from_response
        && !task.overwrite
        && destination::exists(&task.output)
    {
        return Err(destination::Conflict {
            path: task.output,
            source: destination::Source::Run { id },
        }
        .into());
    }
    let mut task = task;
    let stage = destination::prepare_staging(&mut task)?;
    tasks[id - 1].staging.clone_from(&task.staging);
    save(&state, &tasks)?;
    drop(lock);
    if let Some(control) = control {
        control.wait_until_running()?;
        control.task_id.store(id, Ordering::Relaxed);
    }
    let resolved_name = if task.staged {
        None
    } else {
        let transfer = if task.external {
            aria2::download(&task, &stage, directory, id, control).map(|()| None)
        } else {
            download(&task, &stage, control)
        };
        transfer.map_err(|error| anyhow!("任務 {id} 已保留，下載失敗：{error}"))?
    };
    if let Some(control) = control {
        control.wait_until_running()?;
    }
    let lock = lock_file(&state_lock_path)?;
    lock.lock()?;
    let mut tasks = load(&state)?;
    let record = tasks.get_mut(id - 1).context("找不到下載完成的任務")?;
    ensure!(
        record.url == task.url && record.output == task.output,
        "任務已變更，無法更新狀態"
    );
    record.staged = true;
    if let Some(name) = resolved_name {
        record.output.set_file_name(name);
        record.name_from_response = false;
    }
    save(&state, &tasks)?;
    let record = &tasks[id - 1];
    let _resolved_lock = (!same_download_folder(&record.output, &task.output))
        .then(|| output_lease(directory, &record.output))
        .transpose()?;
    if destination::single_file(record) && !record.overwrite {
        destination::choose(
            &tasks,
            record.output.clone(),
            destination::Source::Run { id },
            None,
            true,
        )?;
    }
    let record = &mut tasks[id - 1];
    destination::publish(record, id)?;
    record.completed = true;
    record.staged = false;
    record.staging = None;
    save(&state, &tasks)?;
    let _ = fs::remove_dir(stage);
    Ok(format!("任務 {id} 已完成"))
}

impl Task {
    fn removed() -> Self {
        Self {
            url: String::new(),
            output: PathBuf::new(),
            referer: None,
            completed: false,
            name_from_response: false,
            external: false,
            queued_at: None,
            staging: None,
            staged: false,
            overwrite: false,
            deleted: true,
        }
    }
}

fn added_message(id: usize, queue: bool) -> String {
    if queue {
        format!("任務 {id} 已排入下載佇列")
    } else {
        format!("已建立任務 {id}")
    }
}

fn new_task(
    source: destination::Source,
    output: PathBuf,
    external: bool,
    tasks: &[Task],
    overwrite: bool,
) -> Task {
    let destination::Source::Add {
        url,
        referer,
        queue,
        ..
    } = source
    else {
        unreachable!()
    };
    Task {
        url,
        output,
        referer,
        completed: false,
        name_from_response: false,
        external,
        queued_at: queue.then(|| next_queue_position(tasks)),
        staging: None,
        staged: false,
        overwrite,
        deleted: false,
    }
}

fn output_lease(directory: &Path, output: &Path) -> Result<File> {
    let mut key = DefaultHasher::new();
    if cfg!(windows) {
        output.to_string_lossy().to_lowercase().hash(&mut key);
    } else {
        output.hash(&mut key);
    }
    let lock = lock_file(&directory.join(format!("output-{:016x}.lock", key.finish())))?;
    lock.try_lock().context("已有任務正在下載到同一個位置")?;
    Ok(lock)
}

fn next_queue_position(tasks: &[Task]) -> u64 {
    tasks
        .iter()
        .filter_map(|task| task.queued_at)
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

fn lock_file(path: &Path) -> io::Result<File> {
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn load(path: &Path) -> Result<Vec<Task>> {
    match File::open(path) {
        Ok(file) => serde_json::from_reader(file).context("無法讀取任務資料"),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

const RECENT_DOWNLOAD_LIMIT: usize = 5;

#[derive(Deserialize)]
#[serde(untagged)]
enum DownloadFolderHistory {
    Recent(Vec<PathBuf>),
    Legacy(PathBuf),
}

fn recent_download_folders(directory: &Path, tasks: &[Task]) -> Vec<PathBuf> {
    let history = File::open(directory.join("last-download-folder.json"))
        .ok()
        .and_then(|file| serde_json::from_reader(file).ok());
    if let Some(DownloadFolderHistory::Recent(folders)) = history {
        return folders;
    }

    let legacy = match history {
        Some(DownloadFolderHistory::Legacy(folder)) => Some(folder),
        _ => None,
    };
    let mut recent: Vec<PathBuf> = Vec::new();
    for folder in legacy
        .iter()
        .map(PathBuf::as_path)
        .chain(tasks.iter().rev().filter_map(|task| task.output.parent()))
    {
        if !recent.iter().any(|path| same_download_folder(path, folder)) {
            recent.push(folder.to_path_buf());
            if recent.len() == RECENT_DOWNLOAD_LIMIT {
                break;
            }
        }
    }
    recent
}

fn remember_download_folder(directory: &Path, tasks: &[Task], output: &Path) -> Result<()> {
    let folder = output.parent().context("缺少儲存資料夾")?;
    let mut recent = recent_download_folders(directory, tasks);
    recent.retain(|path| !same_download_folder(path, folder));
    recent.insert(0, folder.to_path_buf());
    recent.truncate(RECENT_DOWNLOAD_LIMIT);
    save(&directory.join("last-download-folder.json"), &recent)
}

fn same_download_folder(left: &Path, right: &Path) -> bool {
    left == right || (cfg!(windows) && left.as_os_str().eq_ignore_ascii_case(right.as_os_str()))
}

fn save<T: Serialize + ?Sized>(path: &Path, data: &T) -> Result<()> {
    let mut file = NamedTempFile::new_in(path.parent().context("缺少資料目錄")?)?;
    serde_json::to_writer(file.as_file_mut(), data)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

fn referer_header(value: &str) -> Result<reqwest::header::HeaderValue> {
    let url = Url::parse(value).map_err(|_| anyhow!("Referer 格式無效"))?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        "Referer 格式無效"
    );
    Ok(reqwest::header::HeaderValue::from_str(value)?)
}

fn download_response(
    task: &Task,
    mut headers: reqwest::header::HeaderMap,
) -> Result<reqwest::blocking::Response> {
    use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE, HeaderMap, LOCATION, REFERER, USER_AGENT};

    let client = || Client::builder().connect_timeout(Duration::from_secs(15));
    if let Some(referer) = &task.referer {
        headers.insert(REFERER, referer_header(referer)?);
    }
    if headers.is_empty() {
        return Ok(client()
            .build()?
            .get(&task.url)
            .send()
            .map_err(reqwest::Error::without_url)?);
    }
    let mut redirect_headers = HeaderMap::new();
    for name in [USER_AGENT, ACCEPT, ACCEPT_LANGUAGE] {
        if let Some(value) = headers.get(&name) {
            redirect_headers.insert(name, value.clone());
        }
    }
    // The original request gets browser credentials; redirects get only client preferences.
    let response = client()
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .get(&task.url)
        .headers(headers)
        .send()
        .map_err(reqwest::Error::without_url)?;
    if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308)
        && let Some(location) = response.headers().get(LOCATION)
    {
        let target = response.url().join(location.to_str()?)?;
        ensure!(
            matches!(target.scheme(), "http" | "https"),
            "下載重新導向網址無效"
        );
        return Ok(client()
            .referer(false)
            .build()?
            .get(target)
            .headers(redirect_headers)
            .send()
            .map_err(reqwest::Error::without_url)?);
    }
    Ok(response)
}

fn download(
    task: &Task,
    stage: &Path,
    control: Option<&TransferControl>,
) -> Result<Option<String>> {
    let mut output = File::create(stage.join(destination::PAYLOAD))?;
    let headers = control
        .and_then(|control| control.browser_headers.as_ref())
        .filter(|(url, _)| *url == task.url)
        .map(|(_, headers)| headers.clone())
        .unwrap_or_default();
    let response = download_response(task, headers)?;
    if response.status() != reqwest::StatusCode::OK {
        let redirected = Url::parse(&task.url).is_ok_and(|mut url| {
            url.set_fragment(None);
            &url != response.url()
        });
        let location = if redirected {
            "轉址後"
        } else {
            "原始網址"
        };
        let host = response.url().host_str().unwrap_or("未知主機");
        bail!("{location}（{host}）回傳 HTTP {}", response.status());
    }
    let name = task.name_from_response.then(|| {
        let header = response
            .headers()
            .get(reqwest::header::CONTENT_DISPOSITION)
            .and_then(|value| value.to_str().ok());
        filename::suggested_name(header, response.url())
    });
    let mut response = response;
    let length = response.content_length();
    if let (Some(control), Some(total)) = (control, length) {
        control.report_progress(0, total);
    }
    let mut written = 0;
    let mut buffer = [0; 32 * 1024];
    loop {
        if let Some(control) = control {
            control.wait_until_running()?;
        }
        let read = response.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        output.write_all(&buffer[..read])?;
        written += read as u64;
        if let (Some(control), Some(total)) = (control, length) {
            control.report_progress(written, total);
        }
    }
    ensure!(
        length.is_none_or(|expected| expected == written),
        "下載長度不符"
    );
    output.sync_all()?;
    Ok(name)
}

#[cfg(test)]
mod browser_header_tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};

    fn request_headers(stream: &TcpStream) -> Vec<String> {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        BufReader::new(stream)
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect()
    }

    #[test]
    fn preserves_client_preferences_without_forwarding_browser_credentials_over_two_redirects() {
        let first = TcpListener::bind("127.0.0.1:0").unwrap();
        let second = TcpListener::bind("127.0.0.1:0").unwrap();
        let third = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut task = Task::removed();
        task.url = format!("http://{}/download", first.local_addr().unwrap());
        task.referer = Some("https://example.com/".into());
        let target = format!("http://{}/file", second.local_addr().unwrap());
        let final_target = format!("http://{}/file", third.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = first.accept().unwrap();
            let initial = request_headers(&stream);
            assert!(initial.iter().any(|line| line == "cookie: fixture=browser"));
            assert!(
                initial
                    .iter()
                    .any(|line| line == "user-agent: fixture-browser")
            );
            assert!(
                initial
                    .iter()
                    .any(|line| line == "sec-fetch-mode: navigate")
            );
            assert!(
                initial
                    .iter()
                    .any(|line| line == "referer: https://example.com/")
            );
            write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ).unwrap();
            let (mut stream, _) = second.accept().unwrap();
            let redirected = request_headers(&stream);
            assert!(
                redirected
                    .iter()
                    .any(|line| line == "user-agent: fixture-browser")
            );
            assert!(
                redirected
                    .iter()
                    .any(|line| line == "accept-language: zh-TW")
            );
            assert!(!redirected.iter().any(|line| line.starts_with("cookie:")
                || line.starts_with("referer:")
                || line.starts_with("sec-fetch-mode:")));
            write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: {final_target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ).unwrap();
            let (mut stream, _) = third.accept().unwrap();
            let redirected = request_headers(&stream);
            assert!(
                redirected
                    .iter()
                    .any(|line| line == "accept: application/zip")
            );
            assert!(
                redirected
                    .iter()
                    .any(|line| line == "user-agent: fixture-browser")
            );
            assert!(!redirected.iter().any(|line| line.starts_with("cookie:")
                || line.starts_with("referer:")
                || line.starts_with("sec-fetch-mode:")));
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        let mut headers = reqwest::header::HeaderMap::new();
        for (name, value) in [
            ("cookie", "fixture=browser"),
            ("user-agent", "fixture-browser"),
            ("accept", "application/zip"),
            ("accept-language", "zh-TW"),
            ("sec-fetch-mode", "navigate"),
        ] {
            headers.insert(name, reqwest::header::HeaderValue::from_static(value));
        }
        let response = download_response(&task, headers).unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        server.join().unwrap();
    }
}
