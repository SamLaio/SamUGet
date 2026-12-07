use std::{cell::Cell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, sync::mpsc};

use eframe::egui;
use windows::Win32::{
    Foundation::{HGLOBAL, HWND, LPARAM, LRESULT, POINT, POINTL, WPARAM},
    System::{
        Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
        DataExchange::RegisterClipboardFormatW,
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::{
            CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK,
            DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize,
            RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
        },
        SystemServices::MODIFIERKEYS_FLAGS,
    },
    UI::{
        Shell::{DefSubclassProc, DragQueryFileW, HDROP, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            FindWindowW, GetCursorPos, GetWindowThreadProcessId, WM_CONTEXTMENU, WM_RBUTTONDOWN,
            WM_RBUTTONUP, WindowFromPoint,
        },
    },
};
use windows_core::{HSTRING, PCWSTR, Ref, Result, implement, w};

pub(super) enum Source {
    File(PathBuf),
    Url(reqwest::Url),
}

pub(super) struct Registration {
    window: HWND,
    dropped: mpsc::Receiver<Source>,
    menu: Box<MenuRequest>,
}

struct MenuRequest {
    open: Cell<bool>,
    context: egui::Context,
}

impl Registration {
    pub(super) fn find(title: &str, context: egui::Context) -> anyhow::Result<Option<Self>> {
        // The viewport appears on this UI thread after egui creates its native window.
        unsafe {
            let Ok(window) = FindWindowW(PCWSTR::null(), &HSTRING::from(title)) else {
                return Ok(None);
            };
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            anyhow::ensure!(process == std::process::id(), "無法辨識浮動視窗");
            OleInitialize(None)?;
            let (sender, dropped) = mpsc::channel();
            let target: IDropTarget = Target {
                sender,
                context: context.clone(),
                link_format: RegisterClipboardFormatW(w!("UniformResourceLocatorW")) as u16,
                accepts: Cell::new(false),
            }
            .into();
            if let Err(error) = RegisterDragDrop(window, &target) {
                OleUninitialize();
                return Err(error.into());
            }
            let menu = Box::new(MenuRequest {
                open: Cell::new(false),
                context,
            });
            let reference = std::ptr::from_ref(menu.as_ref()) as usize;
            if !SetWindowSubclass(window, Some(window_message), 1, reference).as_bool() {
                let _ = RevokeDragDrop(window);
                OleUninitialize();
                anyhow::bail!("無法註冊浮動視窗選單");
            }
            Ok(Some(Self {
                window,
                dropped,
                menu,
            }))
        }
    }

    pub(super) fn take(&self) -> Option<Source> {
        self.dropped.try_recv().ok()
    }

    pub(super) fn take_menu_request(&self) -> bool {
        self.menu.open.replace(false)
    }

    pub(super) fn hovered(&self) -> bool {
        let mut cursor = POINT::default();
        // Use the real window under the pointer even when the owner window is minimized.
        unsafe { GetCursorPos(&mut cursor).is_ok() && WindowFromPoint(cursor) == self.window }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        // Registration and teardown occur on the same window thread.
        unsafe {
            let _ = RemoveWindowSubclass(self.window, Some(window_message), 1);
            let _ = RevokeDragDrop(self.window);
            OleUninitialize();
        }
    }
}

unsafe extern "system" fn window_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    reference: usize,
) -> LRESULT {
    match message {
        WM_RBUTTONDOWN => LRESULT(0),
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            // The boxed request lives until RemoveWindowSubclass on this same UI thread.
            let menu = unsafe { &*(reference as *const MenuRequest) };
            menu.open.set(true);
            menu.context.request_repaint_of(egui::ViewportId::ROOT);
            LRESULT(0)
        }
        _ => unsafe { DefSubclassProc(window, message, wparam, lparam) },
    }
}

#[implement(IDropTarget)]
struct Target {
    sender: mpsc::Sender<Source>,
    context: egui::Context,
    link_format: u16,
    accepts: Cell<bool>,
}

impl Target {
    fn formats(&self) -> [u16; 3] {
        [self.link_format, CF_HDROP.0, CF_UNICODETEXT.0]
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.accepts.set(data.as_ref().is_some_and(|data| {
            self.formats()
                .into_iter()
                .any(|id| id != 0 && unsafe { data.QueryGetData(&format(id)).is_ok() })
        }));
        set_effect(effect, self.accepts.get());
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        set_effect(effect, self.accepts.get());
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.accepts.set(false);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let accepted = data
            .as_ref()
            .and_then(|data| {
                self.formats()
                    .into_iter()
                    .find_map(|id| read_source(data, id))
            })
            .is_some_and(|source| self.sender.send(source).is_ok());
        self.accepts.set(false);
        set_effect(effect, accepted);
        if accepted {
            self.context.request_repaint_of(egui::ViewportId::ROOT);
        }
        Ok(())
    }
}

fn set_effect(effect: *mut DROPEFFECT, accepted: bool) {
    // COM supplies a writable effect value containing the source's offered operations.
    if let Some(effect) = unsafe { effect.as_mut() } {
        *effect = if accepted && effect.0 & DROPEFFECT_COPY.0 != 0 {
            DROPEFFECT_COPY
        } else if accepted && effect.0 & DROPEFFECT_LINK.0 != 0 {
            DROPEFFECT_LINK
        } else {
            DROPEFFECT_NONE
        };
    }
}

fn format(id: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

fn read_source(data: &IDataObject, id: u16) -> Option<Source> {
    if id == 0 {
        return None;
    }
    // GetData transfers ownership of this medium until ReleaseStgMedium.
    unsafe {
        let mut medium = data.GetData(&format(id)).ok()?;
        let source = if medium.tymed != TYMED_HGLOBAL.0 as u32 {
            None
        } else if id == CF_HDROP.0 {
            first_file(HDROP(medium.u.hGlobal.0)).map(Source::File)
        } else {
            read_url(medium.u.hGlobal).map(Source::Url)
        };
        ReleaseStgMedium(&mut medium);
        source
    }
}

fn first_file(drop: HDROP) -> Option<PathBuf> {
    let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
    (0..count.min(64)).find_map(|index| {
        let length = unsafe { DragQueryFileW(drop, index, None) } as usize;
        if length == 0 || length > 32_767 {
            return None;
        }
        let mut path = vec![0; length + 1];
        let read = unsafe { DragQueryFileW(drop, index, Some(&mut path)) } as usize;
        let path = PathBuf::from(OsString::from_wide(path.get(..read)?));
        crate::aria2::has_suffix(&path, &["torrent", "metalink", "meta4"]).then_some(path)
    })
}

fn read_url(memory: HGLOBAL) -> Option<reqwest::Url> {
    // Bound the UTF-16 read by GlobalSize and release the lock before returning.
    unsafe {
        let length = GlobalSize(memory) / 2;
        if length == 0 || length > 32_768 {
            return None;
        }
        let pointer = GlobalLock(memory).cast::<u16>();
        if pointer.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(pointer, length);
        let end = units.iter().position(|&unit| unit == 0).unwrap_or(length);
        let text = String::from_utf16(&units[..end]);
        let _ = GlobalUnlock(memory);
        let url = reqwest::Url::parse(text.ok()?.trim()).ok()?;
        matches!(url.scheme(), "http" | "https" | "ftp" | "sftp" | "magnet").then_some(url)
    }
}
