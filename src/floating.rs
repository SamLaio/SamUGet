use eframe::egui;
use std::time::{Duration, Instant};

use crate::Task;

const SIZE: f32 = 48.0;
const SINGLE_CLICK_DELAY: Duration = Duration::from_millis(320);

#[derive(Clone, Copy)]
pub(super) enum Progress {
    Idle,
    Unknown,
    Percent(u8),
}

#[derive(Clone, Copy)]
pub(super) struct ActiveTask {
    pub id: usize,
    pub percent: Option<u8>,
    pub paused: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Menu {
    Add,
    Start,
    Pause,
    Show,
    Quit,
}

#[derive(Default)]
pub(super) struct Event {
    pub action: Option<Menu>,
    pub source: Option<String>,
    pub closed: bool,
    pub error: Option<String>,
    pub position: Option<[f32; 2]>,
}

pub(super) struct Floating {
    visible: bool,
    initial_position: Option<[f32; 2]>,
    icon: egui::TextureHandle,
    hover_deadline: Option<Instant>,
    add_after_click: Option<Instant>,
    #[cfg(windows)]
    title: String,
    #[cfg(windows)]
    registration: Option<crate::drop_target::Registration>,
    #[cfg(windows)]
    registration_failed: bool,
}

impl Floating {
    pub fn new(
        context: &egui::Context,
        icon: &egui::IconData,
        position: Option<[f32; 2]>,
        visible: bool,
    ) -> Self {
        Self {
            visible,
            initial_position: position,
            hover_deadline: None,
            add_after_click: None,
            icon: context.load_texture(
                "floating-download",
                egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                ),
                egui::TextureOptions::LINEAR,
            ),
            #[cfg(windows)]
            title: format!("SamUGet 浮動圖示 · {}", std::process::id()),
            #[cfg(windows)]
            registration: None,
            #[cfg(windows)]
            registration_failed: false,
        }
    }

    pub fn toggle(&mut self, position: Option<[f32; 2]>) -> bool {
        self.visible = !self.visible;
        if self.visible {
            self.initial_position = position;
        }
        self.visible
    }

    pub(super) fn place_add_dialog(&self, cursor: Option<[i32; 2]>) -> bool {
        #[cfg(windows)]
        return place_dialog(self.visible.then(|| self.window_title()), cursor).is_ok();
        #[cfg(not(windows))]
        {
            let _ = cursor;
            true
        }
    }

    pub fn show(
        &mut self,
        context: &egui::Context,
        can_start: bool,
        can_pause: bool,
        progress: Progress,
        tasks: &[Task],
        active: &[ActiveTask],
    ) -> Event {
        let mut event = Event::default();
        if !self.visible {
            self.hover_deadline = None;
            self.add_after_click = None;
            #[cfg(windows)]
            {
                self.registration = None;
                self.registration_failed = false;
            }
            return event;
        }
        let viewport = egui::ViewportBuilder::default()
            .with_title(self.window_title())
            .with_inner_size([SIZE, SIZE])
            .with_position(self.initial_position.unwrap_or([24., 120.]))
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_always_on_top();
        #[cfg(windows)]
        let viewport = viewport.with_drag_and_drop(false);
        let mut hovered = false;
        let mut anchor = None;
        context.show_viewport_immediate(
            egui::ViewportId::from_hash_of("floating-download"),
            viewport,
            |ui, class| {
                if class == egui::ViewportClass::EmbeddedWindow {
                    return;
                }
                event.closed = ui.input(|input| input.viewport().close_requested());
                event.position =
                    ui.input(|input| crate::desktop::window_position(input.viewport()));
                anchor = ui.input(|input| {
                    Some((input.viewport().outer_rect?, input.viewport().monitor_size?))
                });
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(egui::Color32::from_rgb(18, 53, 102)))
                    .show(ui, |ui| {
                        let image = egui::Image::new(&self.icon)
                            .fit_to_exact_size(egui::vec2(SIZE, SIZE))
                            .sense(egui::Sense::click_and_drag());
                        let button = ui.add(image);
                        button.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, "浮動圖示")
                        });
                        if let Some(text) = match progress {
                            Progress::Idle => None,
                            Progress::Unknown => Some("…".to_owned()),
                            Progress::Percent(percent) => Some(format!("{percent}%")),
                        } {
                            let rect = egui::Rect::from_min_max(
                                egui::pos2(button.rect.left(), button.rect.bottom() - 17.),
                                button.rect.right_bottom(),
                            );
                            ui.painter()
                                .rect_filled(rect, 0., egui::Color32::from_rgb(10, 30, 60));
                            ui.put(
                                rect,
                                egui::Label::new(
                                    egui::RichText::new(text)
                                        .size(12.)
                                        .strong()
                                        .color(egui::Color32::WHITE),
                                )
                                .selectable(false)
                                .halign(egui::Align::Center),
                            );
                        }
                        if button.drag_started_by(egui::PointerButton::Primary) {
                            self.add_after_click = None;
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }
                        if button.double_clicked() {
                            self.add_after_click = None;
                            event.action = Some(Menu::Show);
                        } else if button.clicked() {
                            self.add_after_click = Some(Instant::now() + SINGLE_CLICK_DELAY);
                        }
                        #[cfg(not(windows))]
                        button.context_menu(|ui| {
                            for (label, action, enabled) in menu_items(can_start, can_pause) {
                                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                                    event.action = Some(action);
                                    ui.close();
                                }
                            }
                        });
                        hovered = button.contains_pointer() && !button.dragged();
                    });
                #[cfg(not(windows))]
                ui.input(|input| {
                    event.source = input
                        .raw
                        .dropped_files
                        .iter()
                        .filter_map(|file| file.path.as_ref())
                        .find(|path| {
                            crate::aria2::has_suffix(path, &["torrent", "metalink", "meta4"])
                        })
                        .map(|path| path.display().to_string());
                });
            },
        );
        #[cfg(windows)]
        {
            if let Some(registration) = &self.registration {
                hovered = registration.hovered();
            }
            if self
                .registration
                .as_ref()
                .is_some_and(|registration| registration.take_menu_request())
            {
                self.hover_deadline = None;
                hovered = false;
                match native_menu(&self.title, can_start, can_pause) {
                    Ok(action) => event.action = action,
                    Err(error) => event.error = Some(format!("無法開啟浮動圖示選單：{error}")),
                }
            }
            if !event.closed && self.registration.is_none() && !self.registration_failed {
                match crate::drop_target::Registration::find(&self.title, context.clone()) {
                    Ok(registration) => {
                        self.registration = registration;
                        if self.registration.is_none() {
                            context.request_repaint_after(std::time::Duration::from_millis(100));
                        }
                    }
                    Err(error) => {
                        self.registration_failed = true;
                        event.error = Some(format!("無法啟用拖放：{error}"));
                    }
                }
            }
            event.source = self
                .registration
                .as_ref()
                .and_then(|registration| registration.take())
                .map(|source| match source {
                    crate::drop_target::Source::File(path) => path.display().to_string(),
                    crate::drop_target::Source::Url(url) => url.into(),
                });
        }
        if event.closed {
            self.visible = false;
        }
        if event.closed || event.action.is_some() || event.source.is_some() {
            self.add_after_click = None;
        } else if let Some(deadline) = self.add_after_click {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.add_after_click = None;
                event.action = Some(Menu::Add);
            } else {
                context.request_repaint_after(remaining);
            }
        }
        if event.closed || event.action.is_some() || event.source.is_some() {
            self.hover_deadline = None;
        } else {
            if hovered {
                self.hover_deadline = Some(Instant::now() + Duration::from_millis(350));
            }
            if let Some((rect, monitor)) = anchor
                && self
                    .hover_deadline
                    .is_some_and(|deadline| Instant::now() < deadline)
            {
                if show_progress_panel(context, rect, monitor, tasks, active) {
                    self.hover_deadline = Some(Instant::now() + Duration::from_millis(350));
                }
                context.request_repaint_after(Duration::from_millis(100));
            }
        }
        event
    }

    fn window_title(&self) -> &str {
        #[cfg(windows)]
        return &self.title;
        #[cfg(not(windows))]
        "SamUGet 浮動圖示"
    }
}

pub(super) fn cursor_position() -> Option<[i32; 2]> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor).ok()? };
        Some([cursor.x, cursor.y])
    }
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
fn place_dialog(floating_title: Option<&str>, cursor: Option<[i32; 2]>) -> anyhow::Result<()> {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, FindWindowW, GetWindowRect, GetWindowThreadProcessId, SWP_NOACTIVATE,
        SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };
    use windows_core::{HSTRING, PCWSTR, w};

    // Screen coordinates and each monitor's work area use the same pixel units.
    unsafe {
        let mut after = None;
        let dialog = loop {
            let window = FindWindowExW(None, after, PCWSTR::null(), w!("新增下載"))?;
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            if process == std::process::id() {
                break window;
            }
            after = Some(window);
        };
        let mut window = RECT::default();
        GetWindowRect(dialog, &mut window)?;
        let (anchor, screen) = if let Some(title) = floating_title {
            let floating = FindWindowW(PCWSTR::null(), &HSTRING::from(title))?;
            let mut icon = RECT::default();
            GetWindowRect(floating, &mut icon)?;
            (icon, MonitorFromWindow(floating, MONITOR_DEFAULTTONEAREST))
        } else {
            let [x, y] = cursor
                .or_else(cursor_position)
                .ok_or_else(|| anyhow::anyhow!("無法取得滑鼠位置"))?;
            (
                RECT {
                    left: x,
                    top: y,
                    right: x,
                    bottom: y,
                },
                MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
            )
        };
        let mut monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(screen, &mut monitor).ok()?;
        let (x, y) = adjacent_position(anchor, window, monitor.rcWork);
        SetWindowPos(
            dialog,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn adjacent_position(
    icon: windows::Win32::Foundation::RECT,
    dialog: windows::Win32::Foundation::RECT,
    area: windows::Win32::Foundation::RECT,
) -> (i32, i32) {
    const GAP: i32 = 8;
    let width = dialog.right - dialog.left;
    let height = dialog.bottom - dialog.top;
    let right = icon.right + GAP;
    let left = icon.left - width - GAP;
    let (x, y) = if right + width <= area.right {
        (right, icon.top)
    } else if left >= area.left {
        (left, icon.top)
    } else if icon.bottom + GAP + height <= area.bottom {
        (icon.left, icon.bottom + GAP)
    } else {
        (icon.left, icon.top - height - GAP)
    };
    (
        x.clamp(area.left, (area.right - width).max(area.left)),
        y.clamp(area.top, (area.bottom - height).max(area.top)),
    )
}

fn show_progress_panel(
    context: &egui::Context,
    rect: egui::Rect,
    monitor: egui::Vec2,
    tasks: &[Task],
    active: &[ActiveTask],
) -> bool {
    let width = 310.;
    let unfinished_count = tasks
        .iter()
        .filter(|task| !task.completed && !task.deleted)
        .count();
    let height = 42. + 24. * unfinished_count.clamp(1, 7) as f32;
    let x = if rect.right() + width + 4. > monitor.x && rect.left() >= width + 4. {
        rect.left() - width - 4.
    } else {
        rect.right() + 4.
    };
    let y = rect.top().min(monitor.y - height - 4.);
    let viewport = egui::ViewportBuilder::default()
        .with_title("任務下載進度")
        .with_position([x, y])
        .with_inner_size([width, height])
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_active(false)
        .with_always_on_top();
    context.show_viewport_immediate(
        egui::ViewportId::from_hash_of("floating-task-progress"),
        viewport,
        |ui, class| {
            if class == egui::ViewportClass::EmbeddedWindow {
                return false;
            }
            egui::CentralPanel::default().show(ui, |ui| {
                ui.strong("任務下載進度");
                ui.separator();
                if unfinished_count == 0 {
                    ui.label("目前沒有未完成的任務");
                } else {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let active_indices = active
                            .iter()
                            .filter_map(|task| task.id.checked_sub(1))
                            .filter(|&index| index < tasks.len());
                        let order = active_indices.chain(
                            (0..tasks.len())
                                .filter(|&index| active.iter().all(|task| task.id != index + 1)),
                        );
                        for index in order {
                            let task = &tasks[index];
                            if task.completed || task.deleted {
                                continue;
                            }
                            let name = task
                                .output
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy();
                            let status = match active.iter().find(|running| running.id == index + 1)
                            {
                                Some(running) => {
                                    let progress = running.percent.map_or_else(
                                        || "…".to_owned(),
                                        |percent| format!("{percent}%"),
                                    );
                                    if running.paused {
                                        format!("已暫停 {progress}")
                                    } else {
                                        format!("下載中 {progress}")
                                    }
                                }
                                None if task.queued_at.is_some() => "排隊中".into(),
                                None => "待下載".into(),
                            };
                            ui.horizontal(|ui| {
                                let name_width = (ui.available_width() - 92.).max(0.);
                                ui.add_sized(
                                    [name_width, 20.],
                                    egui::Label::new(name.as_ref())
                                        .truncate()
                                        .halign(egui::Align::Min),
                                )
                                .on_hover_text(name.as_ref());
                                ui.label(status);
                            });
                        }
                    });
                }
            });
            ui.input(|input| input.pointer.hover_pos().is_some())
        },
    )
}

fn menu_items(can_start: bool, can_pause: bool) -> [(&'static str, Menu, bool); 5] {
    [
        ("新增任務", Menu::Add, true),
        ("開始下載", Menu::Start, can_start),
        ("暫停下載", Menu::Pause, can_pause),
        ("顯示視窗", Menu::Show, true),
        ("結束程式", Menu::Quit, true),
    ]
}

#[cfg(windows)]
fn native_menu(title: &str, can_start: bool, can_pause: bool) -> anyhow::Result<Option<Menu>> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows_core::{HSTRING, PCWSTR};

    let window = unsafe { FindWindowW(PCWSTR::null(), &HSTRING::from(title))? };
    native_menu_for_window(window, can_start, can_pause)
}

#[cfg(windows)]
pub(super) fn native_menu_for_window(
    window: windows::Win32::Foundation::HWND,
    can_start: bool,
    can_pause: bool,
) -> anyhow::Result<Option<Menu>> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, MF_GRAYED, MF_STRING,
        PostMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        TrackPopupMenu, WM_NULL,
    };
    use windows_core::HSTRING;

    let items = menu_items(can_start, can_pause);
    // Destroy the popup after Windows finishes tracking it.
    unsafe {
        let menu = CreatePopupMenu()?;
        let selection = (|| -> windows_core::Result<usize> {
            for (index, (label, _, enabled)) in items.iter().enumerate() {
                let flags = if *enabled {
                    MF_STRING
                } else {
                    MF_STRING | MF_GRAYED
                };
                AppendMenuW(menu, flags, index + 1, &HSTRING::from(*label))?;
            }
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor)?;
            let _ = SetForegroundWindow(window);
            let selection = TrackPopupMenu(
                menu,
                TPM_NONOTIFY | TPM_RETURNCMD | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                None,
                window,
                None,
            );
            let _ = PostMessageW(
                Some(window),
                WM_NULL,
                Default::default(),
                Default::default(),
            );
            Ok(selection.0 as usize)
        })();
        let _ = DestroyMenu(menu);
        Ok(selection?
            .checked_sub(1)
            .and_then(|index| items.get(index))
            .map(|&(_, action, _)| action))
    }
}
