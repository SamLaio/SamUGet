use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use anyhow::{Result, anyhow};
use eframe::egui::{self, FontData, FontDefinitions, FontFamily, Panel};
use serde::{Deserialize, Serialize};

use crate::browser_inbox::{BrowserDownload, BrowserInbox};
use crate::destination::{Choice, Conflict, Source};
use crate::floating::{ActiveTask, Floating, Menu, Progress};
use crate::toolbar::Action;
use crate::{Command, Task, execute, load, recent_download_folders, same_download_folder};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_DOWNLOAD_LIMIT: usize = 32;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default)]
struct WindowPositions {
    main: Option<[f32; 2]>,
    floating: Option<[f32; 2]>,
    floating_visible: bool,
    download_limit: usize,
    minimize_to_tray: bool,
}

impl Default for WindowPositions {
    fn default() -> Self {
        Self {
            main: None,
            floating: None,
            floating_visible: true,
            download_limit: 3,
            minimize_to_tray: false,
        }
    }
}

impl WindowPositions {
    fn load(directory: &Path) -> Self {
        let mut settings: Self = std::fs::File::open(directory.join("window-positions.json"))
            .ok()
            .and_then(|file| serde_json::from_reader(file).ok())
            .unwrap_or_default();
        settings.download_limit = settings.download_limit.clamp(1, MAX_DOWNLOAD_LIMIT);
        settings
    }
}

pub(super) fn open(directory: PathBuf, source: Option<String>) -> Result<()> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/samuget.png"))?;
    let positions = WindowPositions::load(&directory);
    let mut viewport = egui::ViewportBuilder::default()
        .with_icon(icon.clone())
        .with_inner_size([950.0, 560.0])
        .with_min_inner_size([640.0, 420.0]);
    if let Some(position) = positions.main {
        viewport = viewport.with_position(position);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        &format!("SamUGet {}", VERSION.trim_end_matches(".0")),
        options,
        Box::new(move |creation| {
            let context = &creation.egui_ctx;
            context.set_visuals(egui::Visuals::light());
            if let Some(windows) = std::env::var_os("WINDIR") {
                let path = PathBuf::from(windows).join("Fonts/msjh.ttc");
                if let Ok(bytes) = std::fs::read(path) {
                    let mut fonts = FontDefinitions::default();
                    fonts
                        .font_data
                        .insert("JhengHei".into(), Arc::new(FontData::from_owned(bytes)));
                    for family in [FontFamily::Proportional, FontFamily::Monospace] {
                        fonts
                            .families
                            .entry(family)
                            .or_default()
                            .push("JhengHei".into());
                    }
                    context.set_fonts(fonts);
                }
            }
            let mut app = Desktop {
                #[cfg(windows)]
                tray: None,
                browser_inbox: BrowserInbox::open(&directory, context.clone()),
                fixed_folders: read_fixed_folders(&directory),
                directory,
                tasks: Vec::new(),
                selected: None,
                filter: Filter::All,
                status: "就緒".into(),
                workers: Vec::new(),
                floating: Floating::new(
                    context,
                    &icon,
                    positions.floating,
                    positions.floating_visible,
                ),
                positions,
                saved_positions: positions,
                exiting: false,
                adding: false,
                add_cursor: None,
                add_positioned_height: None,
                start_immediately: false,
                url: String::new(),
                browser_download: None,
                browser_headers: VecDeque::new(),
                output: String::new(),
                recent_folders: Vec::new(),
                folder_menu_open: false,
                fixed_folders_input: None,
                add_error: None,
                settings_limit: None,
                bypass_input: None,
                conflicts: VecDeque::new(),
                conflict_choice: ConflictChoice::Number,
                conflict_name: None,
                conflict_error: None,
                delete_when_stopped: None,
            };
            #[cfg(windows)]
            if positions.minimize_to_tray {
                match crate::tray::Tray::new(creation, &creation.egui_ctx) {
                    Ok(tray) => app.tray = Some(tray),
                    Err(error) => app.status = error.to_string(),
                }
            }
            app.refresh();
            if source.is_some() {
                app.open_add(context, source);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| anyhow!("無法開啟桌面視窗：{error}"))
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Pending,
    Completed,
}

struct Desktop {
    #[cfg(windows)]
    tray: Option<crate::tray::Tray>,
    browser_inbox: Result<BrowserInbox>,
    directory: PathBuf,
    tasks: Vec<Task>,
    selected: Option<usize>,
    filter: Filter,
    status: String,
    workers: Vec<Worker>,
    floating: Floating,
    positions: WindowPositions,
    saved_positions: WindowPositions,
    exiting: bool,
    adding: bool,
    add_cursor: Option<[i32; 2]>,
    add_positioned_height: Option<f32>,
    start_immediately: bool,
    url: String,
    browser_download: Option<BrowserDownload>,
    browser_headers: VecDeque<(String, reqwest::header::HeaderMap)>,
    output: String,
    recent_folders: Vec<PathBuf>,
    folder_menu_open: bool,
    fixed_folders: Vec<PathBuf>,
    fixed_folders_input: Option<String>,
    add_error: Option<String>,
    settings_limit: Option<String>,
    bypass_input: Option<String>,
    conflicts: VecDeque<Conflict>,
    conflict_choice: ConflictChoice,
    conflict_name: Option<String>,
    conflict_error: Option<String>,
    delete_when_stopped: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum ConflictChoice {
    Replace,
    Rename,
    Number,
}

struct Worker {
    result: Receiver<Result<String>>,
    control: Arc<crate::TransferControl>,
    requested_id: Option<usize>,
    editing_queue: bool,
    deleting_tasks: bool,
    transferring: bool,
    resume_requested: bool,
    resolving_conflict: bool,
}

impl Worker {
    fn task_id(&self) -> Option<usize> {
        self.control.task_id().or(self.requested_id)
    }
}

impl Desktop {
    fn save_positions(&mut self) {
        if self.positions != self.saved_positions {
            match crate::save(
                &self.directory.join("window-positions.json"),
                &self.positions,
            ) {
                Ok(()) => self.saved_positions = self.positions,
                Err(error) => self.status = format!("無法儲存視窗位置：{error}"),
            }
        }
    }

    fn open_add(&mut self, context: &egui::Context, source: Option<String>) {
        if !self.adding {
            self.start_immediately = false;
            self.folder_menu_open = false;
            self.add_error = None;
            self.recent_folders = recent_download_folders(&self.directory, &self.tasks);
            self.output = self
                .recent_folders
                .first()
                .cloned()
                .or_else(dirs::download_dir)
                .map(|path| path.display().to_string())
                .unwrap_or_default();
        }
        if let Some(source) = source {
            self.url = source;
        }
        self.browser_download = None;
        self.add_cursor = crate::floating::cursor_position();
        self.add_positioned_height = None;
        self.adding = true;
        context.send_viewport_cmd_to(add_viewport(), egui::ViewportCommand::Focus);
    }

    fn refresh(&mut self) {
        match load(&self.directory.join("tasks.json")) {
            Ok(tasks) => self.tasks = tasks,
            Err(error) => self.status = error.to_string(),
        }
    }

    fn start(&mut self, context: &egui::Context, command: Command) {
        let directory = self.directory.clone();
        let context = context.clone();
        let (sender, receiver) = mpsc::channel();
        let browser_headers = match &command {
            Command::Run { id } => id
                .checked_sub(1)
                .and_then(|index| self.tasks.get(index))
                .and_then(|task| {
                    self.browser_headers
                        .iter()
                        .find(|(url, _)| *url == task.url)
                })
                .cloned(),
            _ => None,
        };
        let control = Arc::new(crate::TransferControl {
            browser_headers,
            ..Default::default()
        });
        self.workers.push(Worker {
            result: receiver,
            control: control.clone(),
            requested_id: match &command {
                Command::Run { id } | Command::Queue { id } | Command::Delete { id } => Some(*id),
                Command::Resolve { conflict, .. } => match conflict.source {
                    Source::Run { id } | Source::Publish { id, .. } => Some(id),
                    Source::Add { .. } => None,
                },
                _ => None,
            },
            editing_queue: matches!(
                command,
                Command::ClearCompleted | Command::Reorder { .. } | Command::Delete { .. }
            ),
            deleting_tasks: matches!(command, Command::ClearCompleted | Command::Delete { .. }),
            transferring: matches!(command, Command::Run { .. }),
            resume_requested: false,
            resolving_conflict: matches!(command, Command::Resolve { .. }),
        });
        self.status = match command {
            Command::Run { .. } => "正在下載…",
            Command::AddTo { queue: true, .. } | Command::Queue { .. } => "正在排入下載佇列…",
            Command::ClearCompleted => "正在清除已完成任務…",
            Command::Delete { .. } => "正在刪除選取的任務…",
            Command::Reorder { .. } => "正在儲存下載順序…",
            _ => "正在儲存任務…",
        }
        .into();
        context.request_repaint();
        std::thread::spawn(move || {
            let _ = sender.send(execute(&directory, command, Some(&control)));
            context.request_repaint();
        });
    }

    fn poll_workers(&mut self) {
        let before = self.workers.len();
        self.workers.retain(|worker| {
            self.status = match worker.result.try_recv() {
                Ok(Ok(message)) => {
                    if worker.resolving_conflict {
                        self.conflicts.pop_front();
                        self.conflict_choice = ConflictChoice::Number;
                        self.conflict_error = None;
                        self.conflict_name = None;
                    }
                    if worker.deleting_tasks {
                        "就緒".into()
                    } else {
                        message
                    }
                }
                Ok(Err(error)) => match error.downcast::<Conflict>() {
                    Ok(conflict) => {
                        let message = conflict.to_string();
                        if worker.resolving_conflict {
                            self.conflicts.pop_front();
                            self.conflicts.push_front(conflict);
                            self.conflict_name = None;
                        } else {
                            self.conflicts.push_back(conflict);
                        }
                        message
                    }
                    Err(error) => {
                        let message = error.to_string();
                        if worker.resolving_conflict {
                            self.conflict_error = Some(message.clone());
                        }
                        message
                    }
                },
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => "背景作業中斷".into(),
            };
            false
        });
        if self.workers.len() != before {
            self.refresh();
        }
    }

    fn can_start_task(&self, index: usize) -> bool {
        self.tasks
            .get(index)
            .is_some_and(|task| !task.deleted && !task.completed && task.queued_at.is_none())
            && !self.conflicts.iter().any(|conflict| {
                matches!(conflict.source,
                Source::Run { id } | Source::Publish { id, .. } if id == index + 1)
            })
            && self
                .workers
                .iter()
                .all(|worker| !worker.editing_queue && worker.task_id() != Some(index + 1))
    }

    fn start_or_resume(&mut self, context: &egui::Context, id: usize) {
        let capacity = self.has_capacity();
        if let Some(worker) = self
            .workers
            .iter_mut()
            .find(|worker| worker.task_id() == Some(id))
        {
            if capacity {
                worker.control.pause(false);
                worker.resume_requested = false;
                self.status = format!("任務 {id} 正在下載…");
            } else {
                worker.resume_requested = true;
                self.status = format!("任務 {id} 已排隊等待繼續");
            }
        } else {
            self.start(context, Command::Queue { id });
        }
    }

    fn has_capacity(&self) -> bool {
        self.workers
            .iter()
            .filter(|worker| worker.transferring && worker.control.holds_slot())
            .count()
            < self.positions.download_limit
    }

    fn schedule_downloads(&mut self, context: &egui::Context) {
        if egui::DragAndDrop::has_payload_of_type::<QueuedDrag>(context) {
            context.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        if self.exiting || self.workers.iter().any(|worker| worker.editing_queue) {
            return;
        }
        while self.has_capacity() {
            if let Some(worker) = self
                .workers
                .iter_mut()
                .find(|worker| worker.resume_requested)
            {
                worker.resume_requested = false;
                worker.control.pause(false);
                continue;
            }
            let next = self
                .tasks
                .iter()
                .enumerate()
                .filter(|(index, task)| {
                    !task.completed
                        && !self
                            .workers
                            .iter()
                            .any(|worker| worker.task_id() == Some(index + 1))
                })
                .filter_map(|(index, task)| Some((index + 1, task.queued_at?)))
                .min_by_key(|&(_, order)| order);
            let Some((id, _)) = next else { break };
            self.start(context, Command::Run { id });
        }
    }

    fn cancel_workers(&self) {
        for worker in &self.workers {
            worker.control.cancel();
        }
    }

    fn delete_task(&mut self, context: &egui::Context, id: usize) {
        self.selected = None;
        self.conflicts.retain(|conflict| !matches!(conflict.source,
            Source::Run { id: conflict_id } | Source::Publish { id: conflict_id, .. } if conflict_id == id));
        if let Some(worker) = self
            .workers
            .iter()
            .find(|worker| worker.task_id() == Some(id))
        {
            worker.control.cancel();
            self.delete_when_stopped = Some(id);
            self.status = "正在停止並刪除任務…".into();
        } else {
            self.start(context, Command::Delete { id });
        }
    }

    fn show_conflict(&mut self, context: &egui::Context) {
        let Some(conflict) = self.conflicts.front() else {
            return;
        };
        let resolving = self.workers.iter().any(|worker| worker.resolving_conflict);
        let name = self.conflict_name.get_or_insert_with(|| {
            conflict
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
        let mut action = None;
        let mut cancel = false;
        let viewport = egui::ViewportBuilder::default()
            .with_title("發現同名檔案")
            .with_inner_size([
                455.,
                if self.conflict_error.is_some() {
                    204.
                } else {
                    146.
                },
            ])
            .with_resizable(false)
            .with_taskbar(false)
            .with_minimize_button(false)
            .with_maximize_button(false)
            .with_always_on_top()
            .with_active(true);
        context.show_viewport_immediate(
            egui::ViewportId::from_hash_of("destination-conflict"),
            viewport,
            |ui, _| {
                if !resolving && ui.input(|input| input.viewport().close_requested()) {
                    cancel = true;
                }
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.label("儲存位置已有同名檔案或任務");
                    let path = conflict.path.display().to_string();
                    ui.add(egui::Label::new(&path).truncate())
                        .on_hover_text(path);
                    ui.add_enabled_ui(!resolving, |ui| {
                        ui.radio_value(&mut self.conflict_choice, ConflictChoice::Replace, "替代");
                        ui.horizontal(|ui| {
                            ui.radio_value(
                                &mut self.conflict_choice,
                                ConflictChoice::Rename,
                                "改名",
                            );
                            ui.add_enabled(
                                self.conflict_choice == ConflictChoice::Rename,
                                egui::TextEdit::singleline(name).desired_width(275.),
                            );
                        });
                        ui.radio_value(
                            &mut self.conflict_choice,
                            ConflictChoice::Number,
                            "自動加編號（_1、_2…）",
                        );
                        ui.horizontal(|ui| {
                            if ui.button("確定").clicked() {
                                action = Some(match self.conflict_choice {
                                    ConflictChoice::Replace => Choice::Replace,
                                    ConflictChoice::Rename => {
                                        Choice::Rename(name.trim().to_string())
                                    }
                                    ConflictChoice::Number => Choice::Number,
                                });
                            }
                            if ui.button("取消").clicked() {
                                cancel = true;
                            }
                        });
                    });
                    if let Some(error) = &self.conflict_error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                });
            },
        );
        if cancel {
            self.conflicts.pop_front();
            self.conflict_choice = ConflictChoice::Number;
            self.conflict_name = None;
            self.conflict_error = None;
        } else if let Some(choice) = action {
            self.conflict_error = None;
            self.start(
                context,
                Command::Resolve {
                    conflict: conflict.clone(),
                    choice,
                },
            );
        }
    }
}

impl eframe::App for Desktop {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_positions();
    }

    fn logic(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        if self
            .tray
            .as_ref()
            .is_some_and(crate::tray::Tray::menu_requested)
        {
            context.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            context.request_repaint();
        }

        if !self.adding
            && !self.exiting
            && let Ok(inbox) = &self.browser_inbox
            && let Ok(download) = inbox.urls.try_recv()
        {
            self.open_add(context, Some(download.source.clone()));
            self.browser_download = Some(download);
            if context.input(|input| input.viewport().visible() == Some(false)) {
                context.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
                context.request_repaint();
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(not(windows))]
        let _ = frame;
        self.poll_workers();
        let context = ui.ctx().clone();
        if let Some(id) = self.delete_when_stopped
            && self
                .workers
                .iter()
                .all(|worker| worker.task_id() != Some(id))
        {
            self.delete_when_stopped = None;
            self.start(&context, Command::Delete { id });
        }
        if let Some(position) = context.input(|input| window_position(input.viewport())) {
            self.positions.main = Some(position);
        }
        let idle = self.workers.is_empty();
        if !idle && context.input(|input| input.viewport().close_requested()) {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.exiting = true;
            self.cancel_workers();
            self.status = "正在結束程式…".into();
        }
        if self.exiting && idle {
            context.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let active: Vec<_> = self
            .workers
            .iter()
            .filter_map(|worker| {
                Some(ActiveTask {
                    id: worker.control.task_id()?,
                    percent: worker.control.percent(),
                    paused: worker.control.paused(),
                })
            })
            .collect();
        if active.iter().any(|task| task.id > self.tasks.len()) {
            self.refresh();
        }
        let selected_id = self.selected.map(|index| index + 1);
        let selected_active = active.iter().find(|task| Some(task.id) == selected_id);
        let selected_start = selected_active
            .filter(|task| task.paused)
            .map(|task| task.id)
            .or_else(|| {
                self.selected
                    .filter(|&index| self.can_start_task(index))
                    .map(|index| index + 1)
            });
        let start_id = selected_start
            .or_else(|| active.iter().find(|task| task.paused).map(|task| task.id))
            .or_else(|| {
                (0..self.tasks.len())
                    .find(|&index| self.can_start_task(index))
                    .map(|index| index + 1)
            });
        let pause_id = selected_active
            .filter(|task| !task.paused)
            .map(|task| task.id)
            .or_else(|| active.iter().find(|task| !task.paused).map(|task| task.id));
        let progress = selected_active
            .or_else(|| active.iter().find(|task| !task.paused))
            .or_else(|| active.first())
            .map_or(Progress::Idle, |task| {
                task.percent.map_or(Progress::Unknown, Progress::Percent)
            });
        if !idle {
            context.request_repaint_after(std::time::Duration::from_millis(160));
        }
        let event = self.floating.show(
            &context,
            !self.exiting && start_id.is_some(),
            !self.exiting && pause_id.is_some(),
            progress,
            &self.tasks,
            &active,
        );
        if let Some(position) = event.position {
            self.positions.floating = Some(position);
        }
        if event.closed && !self.exiting {
            self.positions.floating_visible = false;
            self.save_positions();
        }
        if let Some(error) = event.error {
            self.status = error;
        }
        if let Some(source) = event.source {
            self.open_add(&context, Some(source));
        }
        let action = event.action;
        #[cfg(windows)]
        let action = if let Some(tray) = &self.tray {
            match tray.take_menu_action(
                !self.exiting && start_id.is_some(),
                !self.exiting && pause_id.is_some(),
            ) {
                Ok(tray_action) => tray_action.or(action),
                Err(error) => {
                    self.status = format!("無法開啟通知欄圖示選單：{error}");
                    action
                }
            }
        } else {
            action
        };
        match action {
            Some(Menu::Add) => self.open_add(&context, None),
            Some(Menu::Start) => {
                if let Some(id) = start_id {
                    self.start_or_resume(&context, id);
                }
            }
            Some(Menu::Pause) => {
                if let Some(id) = pause_id
                    && let Some(worker) = self
                        .workers
                        .iter()
                        .find(|worker| worker.task_id() == Some(id))
                {
                    worker.control.pause(true);
                    self.status = "已暫停下載".into();
                }
            }
            Some(Menu::Show) => show_main(&context),
            Some(Menu::Quit) => {
                self.exiting = true;
                self.cancel_workers();
                self.status = "正在結束程式…".into();
                if idle {
                    context.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            None => {}
        }
        Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if Action::Add.button(ui, !self.exiting).clicked() {
                    self.open_add(&context, None);
                }
                if Action::Start
                    .button(ui, !self.exiting && selected_start.is_some())
                    .clicked()
                    && let Some(id) = selected_start
                {
                    self.start_or_resume(&context, id);
                }
                let task = self.selected.and_then(|index| self.tasks.get(index));
                let file = task.and_then(openable_file);
                let folder = task
                    .and_then(|task| task.output.parent())
                    .filter(|folder| folder.is_dir());
                ui.separator();
                if Action::Folder
                    .button(ui, folder.is_some())
                    .on_disabled_hover_text("請選取已有儲存資料夾的任務")
                    .clicked()
                    && let Some(folder) = folder
                    && let Err(error) = reveal_file_location(folder, file)
                {
                    self.status = format!("無法開啟檔案位置：{error}");
                }
                if Action::File
                    .button(ui, file.is_some())
                    .on_disabled_hover_text("請選取已完成且仍有單一下載檔的任務")
                    .clicked()
                    && let Some(file) = file
                    && let Err(error) = open::that(file)
                {
                    self.status = format!("無法開啟檔案：{error}");
                }
                ui.separator();
                if Action::Refresh.button(ui, true).clicked() {
                    self.refresh();
                }
                let can_clear = idle
                    && self.conflicts.is_empty()
                    && self.tasks.iter().any(|task| task.completed);
                let selected_to_delete = self
                    .selected
                    .filter(|&index| self.tasks.get(index).is_some_and(|task| !task.deleted));
                let trash = Action::ClearCompleted.button(
                    ui,
                    !self.exiting && (can_clear || selected_to_delete.is_some()),
                );
                egui::Popup::menu(&trash).show(|ui| {
                    if ui
                        .add_enabled(
                            selected_to_delete.is_some()
                                && self.delete_when_stopped.is_none()
                                && self.workers.iter().all(|worker| !worker.editing_queue),
                            egui::Button::new("刪除選取任務"),
                        )
                        .clicked()
                        && let Some(index) = selected_to_delete
                    {
                        self.delete_task(&context, index + 1);
                        ui.close();
                    }
                    if ui
                        .add_enabled(can_clear, egui::Button::new("清除已完成"))
                        .clicked()
                    {
                        self.selected = None;
                        self.start(&context, Command::ClearCompleted);
                        ui.close();
                    }
                });
                if Action::Floating.button(ui, !self.exiting).clicked() {
                    self.positions.floating_visible = self.floating.toggle(self.positions.floating);
                    self.save_positions();
                }
                if Action::Settings.button(ui, !self.exiting).clicked() {
                    self.settings_limit = Some(self.positions.download_limit.to_string());
                }
            });
        });
        Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if !idle {
                    ui.spinner();
                }
                if !active.is_empty() {
                    ui.label(format!("{} 個進行中", active.len()));
                }
                ui.label(&self.status);
                ui.separator();
                ui.label(format!(
                    "{} 個任務",
                    self.tasks.iter().filter(|task| !task.deleted).count()
                ));
            });
        });
        Panel::left("filters").default_size(155.0).show(ui, |ui| {
            ui.heading("下載任務");
            ui.separator();
            for (filter, label) in [
                (Filter::All, "全部"),
                (Filter::Pending, "待下載"),
                (Filter::Completed, "已完成"),
            ] {
                if ui.selectable_label(self.filter == filter, label).clicked() {
                    self.filter = filter;
                    self.selected = None;
                }
            }
        });
        let mut reorder = None;
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("任務清單");
            ui.separator();
            ui.style_mut().spacing.scroll.floating = false;
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    let state_width = 75.;
                    let remaining =
                        (ui.available_width() - state_width - 2. * ui.spacing().item_spacing.x)
                            .max(60.);
                    let file_width = remaining * 0.55;
                    let location_width = remaining - file_width;
                    egui::Grid::new("tasks")
                        .striped(true)
                        .min_col_width(0.)
                        .show(ui, |ui| {
                            for (width, name) in [
                                (state_width, "狀態"),
                                (file_width, "檔名"),
                                (location_width, "儲存位置"),
                            ] {
                                task_cell(
                                    ui,
                                    width,
                                    egui::Label::new(egui::RichText::new(name).strong()).truncate(),
                                );
                            }
                            ui.end_row();
                            let mut order: Vec<_> = (0..self.tasks.len()).collect();
                            order.sort_by_key(|&index| {
                                let queued = self.tasks[index].queued_at;
                                let group = if active.iter().any(|task| task.id == index + 1) {
                                    0
                                } else if queued.is_some() {
                                    1
                                } else {
                                    2
                                };
                                (group, queued.unwrap_or(0))
                            });
                            for index in order {
                                let task = &self.tasks[index];
                                if task.deleted
                                    || (self.filter == Filter::Pending && task.completed)
                                    || (self.filter == Filter::Completed && !task.completed)
                                {
                                    continue;
                                }
                                let status = if let Some(running) =
                                    active.iter().find(|running| running.id == index + 1)
                                {
                                    let label = if running.paused {
                                        "已暫停"
                                    } else {
                                        "下載中"
                                    };
                                    running.percent.map_or_else(
                                        || label.to_owned(),
                                        |percent| format!("{label} {percent}%"),
                                    )
                                } else if task.completed {
                                    "已完成".into()
                                } else if task.queued_at.is_some() {
                                    "排隊中".into()
                                } else {
                                    "待下載".into()
                                };
                                let can_drag = !self.exiting
                                    && task.queued_at.is_some()
                                    && self.workers.iter().all(|worker| {
                                        !worker.editing_queue && worker.task_id() != Some(index + 1)
                                    });
                                let status_cell = task_cell(
                                    ui,
                                    state_width,
                                    egui::Label::new(status).sense(if can_drag {
                                        egui::Sense::drag()
                                    } else {
                                        egui::Sense::hover()
                                    }),
                                );
                                let name = task
                                    .output
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy();
                                let row = task_cell(
                                    ui,
                                    file_width,
                                    egui::Button::selectable(
                                        self.selected == Some(index),
                                        name.as_ref(),
                                    )
                                    .truncate()
                                    .sense(if can_drag {
                                        egui::Sense::click_and_drag()
                                    } else {
                                        egui::Sense::click()
                                    }),
                                )
                                .on_hover_text(name.as_ref());
                                if row.clicked() {
                                    self.selected = Some(index);
                                }
                                if can_drag {
                                    let target = status_cell.union(row.clone());
                                    status_cell.dnd_set_drag_payload(QueuedDrag(index + 1));
                                    row.dnd_set_drag_payload(QueuedDrag(index + 1));
                                    if let Some(source) = target.dnd_hover_payload::<QueuedDrag>()
                                        && source.0 != index + 1
                                    {
                                        let after = ui
                                            .input(|input| input.pointer.interact_pos())
                                            .is_some_and(|pointer| {
                                                pointer.y >= target.rect.center().y
                                            });
                                        let y = if after {
                                            target.rect.bottom()
                                        } else {
                                            target.rect.top()
                                        };
                                        ui.painter().hline(
                                            target.rect.x_range(),
                                            y,
                                            ui.visuals().selection.stroke,
                                        );
                                        if target.dnd_release_payload::<QueuedDrag>().is_some() {
                                            reorder = Some(Command::Reorder {
                                                id: source.0,
                                                target: index + 1,
                                                after,
                                            });
                                        }
                                    }
                                    status_cell.on_hover_text("拖曳可調整下載順序");
                                }
                                let location = if task.external {
                                    task.output.parent().unwrap_or(&task.output)
                                } else {
                                    &task.output
                                };
                                let location = location.display().to_string();
                                task_cell(
                                    ui,
                                    location_width,
                                    egui::Label::new(&location).truncate(),
                                )
                                .on_hover_text(location);
                                ui.end_row();
                            }
                        });
                    if self.tasks.iter().all(|task| task.deleted) {
                        ui.label("按「新增下載」加入網址。");
                    }
                });
        });
        if let Some(command) = reorder {
            self.start(&context, command);
        }
        if self.adding {
            let base_height = if self.add_error.is_some() { 176. } else { 152. };
            let height = if self.folder_menu_open {
                let rows = self.recent_folders.len().max(1) + self.fixed_folders.len().clamp(1, 3);
                base_height + 56. + 24. * rows as f32
            } else {
                base_height
            };
            let viewport = egui::ViewportBuilder::default()
                .with_title("新增下載")
                .with_inner_size([430., height])
                .with_resizable(false)
                .with_minimize_button(false)
                .with_maximize_button(false)
                .with_taskbar(false)
                .with_always_on_top()
                .with_active(true);
            context.show_viewport_immediate(add_viewport(), viewport, |ui, class| {
                if class != egui::ViewportClass::EmbeddedWindow {
                    let (close, escape) = ui.input(|input| {
                        (
                            input.viewport().close_requested(),
                            input.key_pressed(egui::Key::Escape),
                        )
                    });
                    if close || (escape && !self.folder_menu_open) {
                        self.adding = false;
                        return;
                    }
                    if escape {
                        self.folder_menu_open = false;
                    }
                }
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.label("網址、磁力連結或種子檔路徑");
                    ui.horizontal(|ui| {
                        path_input(ui, &mut self.url, 0.);
                        #[cfg(windows)]
                        if ui
                            .add(
                                egui::Button::new("選擇檔案")
                                    .min_size(egui::vec2(PICK_BUTTON_WIDTH, 0.)),
                            )
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .set_title("選擇種子檔或 Metalink")
                                .add_filter("種子檔與 Metalink", &["torrent", "metalink", "meta4"])
                                .pick_file()
                        {
                            self.url = path.display().to_string();
                        }
                    });
                    ui.label("儲存資料夾");
                    ui.horizontal(|ui| {
                        let spacing = ui.spacing().item_spacing.x;
                        path_input(ui, &mut self.output, FOLDER_MENU_WIDTH + spacing);
                        let toggle = egui::Button::new(if self.folder_menu_open {
                            "路徑 ▲"
                        } else {
                            "路徑 ▼"
                        })
                        .min_size(egui::vec2(FOLDER_MENU_WIDTH, 0.));
                        if ui.add(toggle).clicked() {
                            self.folder_menu_open = !self.folder_menu_open;
                        }
                        #[cfg(windows)]
                        if ui
                            .add(
                                egui::Button::new("選擇資料夾")
                                    .min_size(egui::vec2(PICK_BUTTON_WIDTH, 0.)),
                            )
                            .clicked()
                        {
                            let mut dialog = rfd::FileDialog::new().set_title("選擇下載儲存資料夾");
                            let current = std::path::Path::new(self.output.trim());
                            if current.is_dir() {
                                dialog = dialog.set_directory(current);
                            }
                            if let Some(path) = dialog.pick_folder() {
                                self.output = path.display().to_string();
                            }
                        }
                    });
                    if self.folder_menu_open {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.strong("最近使用");
                            let selected =
                                download_folder_options(ui, &self.recent_folders, &self.output);
                            ui.separator();
                            ui.strong("固定路徑");
                            let fixed = egui::ScrollArea::vertical()
                                .id_salt("fixed-download-folder-picker")
                                .max_height(72.)
                                .show(ui, |ui| {
                                    download_folder_options(ui, &self.fixed_folders, &self.output)
                                })
                                .inner;
                            if let Some(folder) = selected.or(fixed) {
                                self.output = folder;
                                self.folder_menu_open = false;
                            }
                        });
                    }
                    ui.checkbox(&mut self.start_immediately, "建立後立即下載");
                    let submit = if self.start_immediately {
                        "建立並下載"
                    } else {
                        "加入佇列"
                    };
                    let mut confirmed = false;
                    ui.horizontal(|ui| {
                        confirmed = ui
                            .add_enabled(!self.exiting, egui::Button::new(submit))
                            .clicked();
                        if ui.button("取消").clicked() {
                            self.adding = false;
                        }
                    });
                    if confirmed {
                        match source_url(self.url.trim().trim_matches('"')) {
                            Ok(url) if !self.output.trim().is_empty() => {
                                let mut referer = None;
                                let mut name_from_response = false;
                                if let Some(download) = self.browser_download.take()
                                    && download.source == self.url.trim()
                                {
                                    referer = download.referer;
                                    name_from_response = download.name_from_response;
                                    if !download.headers.is_empty() {
                                        self.browser_headers
                                            .retain(|(source, _)| source != url.as_str());
                                        if self.browser_headers.len() == 32 {
                                            self.browser_headers.pop_front();
                                        }
                                        self.browser_headers
                                            .push_back((url.to_string(), download.headers));
                                    }
                                }
                                self.start(
                                    &context,
                                    Command::AddTo {
                                        url,
                                        folder: self.output.trim().into(),
                                        name_from_response,
                                        start: false,
                                        queue: self.start_immediately,
                                        referer,
                                    },
                                );
                                self.adding = false;
                                self.url.clear();
                                self.output.clear();
                            }
                            _ => self.add_error = Some("請輸入有效的下載網址與儲存資料夾。".into()),
                        }
                    }
                    if let Some(error) = &self.add_error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                });
            });
            if self.adding && self.add_positioned_height != Some(height) {
                if self.floating.place_add_dialog(self.add_cursor) {
                    self.add_positioned_height = Some(height);
                } else {
                    context.request_repaint_after(std::time::Duration::from_millis(120));
                }
            }
        }
        if let Some(mut input) = self.settings_limit.take() {
            let mut open = true;
            let mut saved = None;
            egui::Window::new("設定")
                .open(&mut open)
                .collapsible(false)
                .auto_sized()
                .show(&context, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("同時下載任務數");
                        let edit =
                            ui.add(egui::TextEdit::singleline(&mut input).desired_width(35.));
                        let limit = input
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .filter(|value| (1..=MAX_DOWNLOAD_LIMIT).contains(value));
                        let submit = ui.add_enabled(limit.is_some(), egui::Button::new("儲存"));
                        if submit.clicked()
                            || (edit.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter)))
                        {
                            saved = limit;
                        }
                        if limit.is_none() {
                            submit.on_disabled_hover_text("請輸入 1 至 32 的整數");
                        }
                    });
                    ui.horizontal(|ui| match &self.browser_inbox {
                        Ok(inbox) => {
                            ui.label("油猴配對碼");
                            if ui.button("複製配對碼").clicked() {
                                ui.ctx().copy_text(inbox.code.clone());
                                self.status = "已複製油猴配對碼".into();
                            }
                        }
                        Err(error) => {
                            ui.label(format!("油猴連線：{error:#}"));
                        }
                    });
                    egui::CollapsingHeader::new("固定下載路徑").show(ui, |ui| {
                        let input = self.fixed_folders_input.get_or_insert_with(|| {
                            self.fixed_folders
                                .iter()
                                .map(|path| path.to_string_lossy())
                                .collect::<Vec<_>>()
                                .join("\n")
                        });
                        ui.label("每行一個資料夾，依輸入順序顯示。");
                        ui.add(
                            egui::TextEdit::multiline(input)
                                .desired_width(310.)
                                .desired_rows(4),
                        );
                        ui.horizontal(|ui| {
                            #[cfg(windows)]
                            if ui.button("加入資料夾").clicked()
                                && let Some(folder) = rfd::FileDialog::new()
                                    .set_title("加入固定下載路徑")
                                    .pick_folder()
                            {
                                if !input.is_empty() && !input.ends_with('\n') {
                                    input.push('\n');
                                }
                                input.push_str(&folder.to_string_lossy());
                            }
                            if ui.button("儲存固定路徑").clicked() {
                                match save_fixed_folders(&self.directory, input) {
                                    Ok(folders) => {
                                        self.fixed_folders = folders;
                                        self.status = "已儲存固定下載路徑".into();
                                    }
                                    Err(error) => {
                                        self.status = format!("無法儲存固定下載路徑：{error}")
                                    }
                                }
                            }
                        });
                    });
                    if let Ok(inbox) = &self.browser_inbox {
                        egui::CollapsingHeader::new("下載略過清單").show(ui, |ui| {
                            let bypass =
                                self.bypass_input.get_or_insert_with(|| inbox.bypass_text());
                            ui.label("每行一個主機名稱或網址，符合時交由瀏覽器下載。");
                            ui.add(
                                egui::TextEdit::multiline(bypass)
                                    .desired_width(310.)
                                    .desired_rows(4),
                            );
                            if ui.button("儲存略過清單").clicked() {
                                match inbox.save_bypass(&self.directory, bypass) {
                                    Ok(()) => {
                                        *bypass = inbox.bypass_text();
                                        self.status = "已儲存下載略過清單".into();
                                    }
                                    Err(error) => {
                                        self.status = format!("無法儲存略過清單：{error}")
                                    }
                                }
                            }
                        });
                    }
                    #[cfg(windows)]
                    {
                        let mut enabled = self.tray.is_some();
                        if ui.checkbox(&mut enabled, "最小化到通知欄").changed() {
                            if enabled {
                                match crate::tray::Tray::new(frame, &context) {
                                    Ok(tray) => self.tray = Some(tray),
                                    Err(error) => self.status = error.to_string(),
                                }
                            } else {
                                self.tray = None;
                            }
                            self.positions.minimize_to_tray = self.tray.is_some();
                            self.save_positions();
                        }
                    }
                });
            self.settings_limit = (open && saved.is_none()).then_some(input);
            if self.settings_limit.is_none() {
                self.bypass_input = None;
                self.fixed_folders_input = None;
            }
            if let Some(limit) = saved {
                self.positions.download_limit = limit;
                self.save_positions();
            }
        }
        if !context.input(|input| input.viewport().close_requested()) {
            self.schedule_downloads(&context);
        }
        self.show_conflict(&context);
    }
}

#[derive(Clone, Copy)]
struct QueuedDrag(usize);

fn task_cell(ui: &mut egui::Ui, width: f32, widget: impl egui::Widget) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 23.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.add(widget)
        },
    )
    .inner
}

pub(super) fn window_position(viewport: &egui::ViewportInfo) -> Option<[f32; 2]> {
    if viewport.minimized.unwrap_or(false)
        || viewport.maximized.unwrap_or(false)
        || viewport.fullscreen.unwrap_or(false)
    {
        return None;
    }
    let point = viewport.outer_rect?.min;
    (point.x.is_finite() && point.y.is_finite()).then_some([point.x, point.y])
}

const PICK_BUTTON_WIDTH: f32 = 89.;
const FOLDER_MENU_WIDTH: f32 = 56.;

fn path_input(ui: &mut egui::Ui, path: &mut String, reserved: f32) {
    let picker = if cfg!(windows) {
        PICK_BUTTON_WIDTH + ui.spacing().item_spacing.x
    } else {
        0.
    };
    let width = ui.available_width() - picker - reserved;
    ui.add(egui::TextEdit::singleline(path).desired_width(width.max(0.)));
}

fn download_folder_options(ui: &mut egui::Ui, folders: &[PathBuf], output: &str) -> Option<String> {
    if folders.is_empty() {
        ui.weak("尚無路徑");
    }
    let mut selection = None;
    for folder in folders {
        let path = folder.to_string_lossy();
        let selected = same_download_folder(folder, Path::new(output));
        let label = egui::Button::selectable(selected, path.as_ref()).truncate();
        if ui
            .add_sized([ui.available_width(), 16.], label)
            .on_hover_text(path.as_ref())
            .clicked()
        {
            selection = Some(path.into_owned());
        }
    }
    selection
}

fn add_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("add-download")
}

fn show_main(context: &egui::Context) {
    context.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
    context.send_viewport_cmd_to(
        egui::ViewportId::ROOT,
        egui::ViewportCommand::Minimized(false),
    );
    context.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
}

fn read_fixed_folders(directory: &Path) -> Vec<PathBuf> {
    std::fs::File::open(directory.join("fixed-download-folders.json"))
        .ok()
        .and_then(|file| serde_json::from_reader(file).ok())
        .unwrap_or_default()
}

fn save_fixed_folders(directory: &Path, input: &str) -> Result<Vec<PathBuf>> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for line in input
        .lines()
        .map(str::trim)
        .map(|line| line.trim_matches('"'))
        .filter(|line| !line.is_empty())
    {
        let folder = std::path::absolute(line)?;
        if !folders
            .iter()
            .any(|path| same_download_folder(path, &folder))
        {
            folders.push(folder);
        }
    }
    crate::save(&directory.join("fixed-download-folders.json"), &folders)?;
    Ok(folders)
}

fn reveal_file_location(folder: &Path, file: Option<&Path>) -> std::io::Result<()> {
    #[cfg(windows)]
    if let Some(file) = file {
        use std::os::windows::process::CommandExt;

        // Explorer parses the comma and quoted path as a single command-line option.
        let mut selection = std::ffi::OsString::from("/select,\"");
        selection.push(std::path::absolute(file)?);
        selection.push("\"");
        return std::process::Command::new("explorer.exe")
            .raw_arg(selection)
            .spawn()
            .map(|_| ());
    }
    #[cfg(not(windows))]
    let _ = file;
    open::that(folder)
}

fn openable_file(task: &Task) -> Option<&std::path::Path> {
    let single_file = !task.external
        || reqwest::Url::parse(&task.url).is_ok_and(|url| matches!(url.scheme(), "ftp" | "sftp"));
    (task.completed && single_file && task.output.is_file()).then_some(task.output.as_path())
}

fn source_url(input: &str) -> Result<reqwest::Url> {
    let path = std::path::Path::new(input);
    if path.is_absolute() && crate::aria2::has_suffix(path, &["torrent", "metalink", "meta4"]) {
        return reqwest::Url::from_file_path(path).map_err(|()| anyhow!("檔案路徑無效"));
    }
    Ok(input.parse()?)
}
