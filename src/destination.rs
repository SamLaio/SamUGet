use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::{Task, filename};

pub(super) const PAYLOAD: &str = "payload";
const STAGING_PREFIX: &str = ".samuget-partial-";

#[derive(Clone, Debug)]
pub(super) enum Source {
    Add {
        url: String,
        referer: Option<String>,
        start: bool,
        queue: bool,
    },
    Run {
        id: usize,
    },
    Publish {
        id: usize,
        entry: OsString,
    },
}

#[derive(Clone, Debug)]
pub(super) struct Conflict {
    pub path: PathBuf,
    pub source: Source,
}

impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "輸出路徑已存在或已由其他任務使用：{}",
            self.path.display()
        )
    }
}

impl std::error::Error for Conflict {}

#[derive(Debug)]
pub(super) enum Choice {
    Replace,
    Rename(String),
    Number,
}

impl Choice {
    pub fn replaces(&self) -> bool {
        matches!(self, Self::Replace)
    }
}

pub(super) fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

pub(super) fn single_file(task: &Task) -> bool {
    !task.external
        || reqwest::Url::parse(&task.url).is_ok_and(|url| matches!(url.scheme(), "ftp" | "sftp"))
}

pub(super) fn choose(
    tasks: &[Task],
    path: PathBuf,
    source: Source,
    choice: Option<&Choice>,
    check: bool,
) -> Result<PathBuf> {
    if !check {
        return Ok(path);
    }
    let parent = path.parent().context("缺少儲存資料夾")?;
    let own_id = match source {
        Source::Run { id } | Source::Publish { id, .. } => Some(id),
        _ => None,
    };
    let reserved = |path: &Path| {
        tasks.iter().enumerate().any(|(index, task)| {
            Some(index + 1) != own_id
                && !task.deleted
                && !task.completed
                && if cfg!(windows) {
                    task.output.to_string_lossy().to_lowercase()
                        == path.to_string_lossy().to_lowercase()
                } else {
                    task.output == path
                }
        })
    };
    let candidate = match choice {
        None => path,
        Some(Choice::Replace) => {
            ensure!(
                !reserved(&path),
                "另一個未完成任務正在使用此名稱，請改名或自動加編號"
            );
            ensure!(
                !exists(&path) || path.symlink_metadata()?.is_file(),
                "此位置不是一般檔案，請改名或自動加編號"
            );
            return Ok(path);
        }
        Some(Choice::Rename(name)) => {
            ensure!(
                filename::safe_name(name).as_deref() == Some(name.as_str()),
                "請輸入有效的單一檔名"
            );
            parent.join(name)
        }
        Some(Choice::Number) => {
            let stem = path.file_stem().context("缺少檔名")?;
            for number in 1..=10000 {
                let mut name = stem.to_os_string();
                name.push(format!("_{number}"));
                if let Some(extension) = path.extension() {
                    name.push(".");
                    name.push(extension);
                }
                let numbered = parent.join(name);
                if !exists(&numbered) && !reserved(&numbered) {
                    return Ok(numbered);
                }
            }
            anyhow::bail!("找不到可用的編號，請輸入新檔名");
        }
    };
    if exists(&candidate) || reserved(&candidate) {
        return Err(Conflict {
            path: candidate,
            source,
        }
        .into());
    }
    Ok(candidate)
}

fn staging_path(task: &Task) -> Result<Option<PathBuf>> {
    let Some(name) = task.staging.as_deref() else {
        return Ok(None);
    };
    let suffix = name
        .strip_prefix(STAGING_PREFIX)
        .context("無效的暫存目錄")?;
    ensure!(
        suffix.len() == 12 && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric()),
        "無效的暫存目錄"
    );
    let path = task.output.parent().context("缺少儲存資料夾")?.join(name);
    match path.symlink_metadata() {
        Ok(metadata) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(metadata.file_attributes() & 0x400 == 0, "暫存路徑已變更");
            }
            ensure!(
                metadata.is_dir() && !metadata.file_type().is_symlink(),
                "暫存路徑已變更"
            );
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(Some(path))
}

pub(super) fn prepare_staging(task: &mut Task) -> Result<PathBuf> {
    let parent = task.output.parent().context("缺少儲存資料夾")?;
    fs::create_dir_all(parent)?;
    if let Some(path) = staging_path(task)? {
        if !exists(&path) {
            ensure!(!task.staged, "已下載的暫存資料已移除");
            fs::create_dir(&path)?;
        }
        return Ok(path);
    }
    let temporary = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .rand_bytes(12)
        .tempdir_in(parent)?;
    let name = temporary
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .context("暫存名稱無效")?;
    task.staging = Some(name.to_string());
    Ok(temporary.keep())
}

pub(super) fn remove_staging(task: &Task) -> Result<()> {
    if let Some(path) = staging_path(task)? {
        match fs::remove_dir_all(path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("無法清理下載暫存資料"),
        }
    }
    Ok(())
}

pub(super) fn publish(task: &Task, id: usize) -> Result<()> {
    let stage = staging_path(task)?.context("缺少暫存資料")?;
    if single_file(task) {
        let payload = stage.join(PAYLOAD);
        move_or_conflict(&payload, &task.output, task.overwrite, Source::Run { id })?;
    } else {
        let parent = task.output.parent().context("缺少儲存資料夾")?;
        let entries = fs::read_dir(&stage)?.collect::<io::Result<Vec<_>>>()?;
        for entry in &entries {
            let path = parent.join(entry.file_name());
            if exists(&path) {
                return Err(Conflict {
                    path,
                    source: Source::Publish {
                        id,
                        entry: entry.file_name(),
                    },
                }
                .into());
            }
        }
        for entry in entries {
            let name = entry.file_name();
            move_or_conflict(
                &entry.path(),
                &parent.join(&name),
                false,
                Source::Publish { id, entry: name },
            )?;
        }
    }
    Ok(())
}

pub(super) fn publish_entry(
    task: &Task,
    entry: &OsString,
    path: &Path,
    replace: bool,
) -> Result<()> {
    let stage = staging_path(task)?.context("缺少暫存資料")?;
    ensure!(
        Path::new(entry).file_name() == Some(entry.as_os_str()),
        "無效的暫存檔名"
    );
    move_file(&stage.join(entry), path, replace)?;
    Ok(())
}

fn move_or_conflict(from: &Path, to: &Path, replace: bool, source: Source) -> Result<()> {
    match move_file(from, to, replace) {
        Ok(()) => Ok(()),
        Err(_) if !replace && exists(to) => Err(Conflict {
            path: to.to_owned(),
            source,
        }
        .into()),
        Err(error) => Err(error).context("無法儲存下載檔案"),
    }
}

fn move_file(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    if replace
        && exists(to)
        && (!to.symlink_metadata()?.is_file() || !from.symlink_metadata()?.is_file())
    {
        return Err(io::Error::other(
            "只能替代一般檔案，請將資料夾改名或自動加編號",
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Storage::FileSystem::{
            MOVE_FILE_FLAGS, MOVEFILE_REPLACE_EXISTING, MoveFileExW,
        };
        use windows_core::PCWSTR;
        let from: Vec<_> = from.as_os_str().encode_wide().chain([0]).collect();
        let to: Vec<_> = to.as_os_str().encode_wide().chain([0]).collect();
        let flags = if replace {
            MOVEFILE_REPLACE_EXISTING
        } else {
            MOVE_FILE_FLAGS(0)
        };
        unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), flags) }
            .map_err(|error| io::Error::from_raw_os_error(error.code().0 & 0xffff))
    }
    #[cfg(not(windows))]
    {
        if !replace && from.is_file() {
            fs::hard_link(from, to)?;
            fs::remove_file(from)
        } else if !replace && exists(to) {
            Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "輸出路徑已存在",
            ))
        } else {
            fs::rename(from, to)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, execute, load, save};

    fn task(output: PathBuf) -> Task {
        Task {
            referer: None,
            url: "https://example.invalid/file.zip".into(),
            output,
            deleted: false,
            external: false,
            overwrite: false,
            completed: false,
            name_from_response: false,
            queued_at: None,
            staging: None,
            staged: false,
        }
    }

    #[test]
    fn resolves_same_name_for_single_file_and_preserves_prior_file_when_renaming() -> Result<()> {
        for (choice, expected_name) in [
            (Choice::Replace, "file.zip"),
            (Choice::Rename("renamed.zip".into()), "renamed.zip"),
            (Choice::Number, "file_2.zip"),
        ] {
            let directory = tempfile::tempdir()?;
            let root = directory.path();
            let mut task = task(root.join("file.zip"));
            fs::write(&task.output, b"old")?;
            fs::write(root.join("file_1.zip"), b"reserved")?;
            let stage = prepare_staging(&mut task)?;
            fs::write(stage.join(PAYLOAD), b"new")?;
            task.staged = true;
            let state = root.join("tasks.json");
            save(&state, &[task])?;
            let Err(error) = execute(root, Command::Run { id: 1 }, None) else {
                panic!("同名檔案應要求確認");
            };
            let conflict = error.downcast::<Conflict>()?;
            execute(root, Command::Resolve { conflict, choice }, None)?;
            assert_eq!(fs::read(root.join(expected_name))?, b"new");
            if expected_name != "file.zip" {
                assert_eq!(fs::read(root.join("file.zip"))?, b"old");
            }
            assert_eq!(fs::read(root.join("file_1.zip"))?, b"reserved");
            assert!(load(&state)?[0].completed);
            assert!(!stage.exists());
        }
        Ok(())
    }

    #[test]
    fn deletes_only_owned_temporary_files_and_keeps_other_task_slots() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let mut unfinished = task(root.join("existing.zip"));
        fs::write(&unfinished.output, b"user file")?;
        let stage = prepare_staging(&mut unfinished)?;
        fs::write(stage.join(PAYLOAD), b"partial")?;
        let mut completed = task(root.join("completed.zip"));
        completed.completed = true;
        fs::write(&completed.output, b"finished")?;
        let state = root.join("tasks.json");
        save(&state, &[unfinished, completed])?;
        execute(root, Command::Delete { id: 1 }, None)?;
        assert!(!stage.exists());
        assert_eq!(fs::read(root.join("existing.zip"))?, b"user file");
        let records = load(&state)?;
        assert!(records[0].deleted && records[1].completed);
        execute(root, Command::Delete { id: 2 }, None)?;
        assert_eq!(fs::read(root.join("completed.zip"))?, b"finished");
        Ok(())
    }
}
