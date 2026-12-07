use anyhow::{Result, anyhow, ensure};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{
    DefSubclassProc, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    RemoveWindowSubclass, SetWindowSubclass, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HICON, ICON_SMALL, IDI_APPLICATION, IsIconic, IsWindowVisible, LoadIconW,
    RegisterWindowMessageW, SIZE_MINIMIZED, SW_HIDE, SW_RESTORE, SendMessageW, SetForegroundWindow,
    ShowWindow, WM_APP, WM_GETICON, WM_LBUTTONUP, WM_NCDESTROY, WM_SHOWWINDOW, WM_SIZE,
};
use windows_core::w;

const CALLBACK: u32 = WM_APP + 17;
const ID: usize = 1;

pub(super) struct Tray(HWND);

impl Tray {
    pub fn new(window: &impl HasWindowHandle) -> Result<Self> {
        let RawWindowHandle::Win32(handle) = window
            .window_handle()
            .map_err(|error| anyhow!("{error}"))?
            .as_raw()
        else {
            return Err(anyhow!("找不到 Windows 主視窗"));
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        unsafe {
            let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
            ensure!(
                SetWindowSubclass(hwnd, Some(window_proc), ID, taskbar_created as usize).as_bool(),
                "無法啟用最小化到通知欄"
            );
        }
        Ok(Self(hwnd))
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveWindowSubclass(self.0, Some(window_proc), ID);
            remove_icon(self.0);
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    taskbar_created: usize,
) -> LRESULT {
    unsafe {
        if message == CALLBACK && lparam.0 as u32 == WM_LBUTTONUP {
            let _ = ShowWindow(window, SW_RESTORE);
            let _ = SetForegroundWindow(window);
            remove_icon(window);
            return LRESULT(0);
        }
        if message == WM_NCDESTROY {
            remove_icon(window);
            let _ = RemoveWindowSubclass(window, Some(window_proc), ID);
        }
        let result = DefSubclassProc(window, message, wparam, lparam);
        if message == WM_SIZE && wparam.0 as u32 == SIZE_MINIMIZED {
            if IsWindowVisible(window).as_bool() && add_icon(window) {
                let _ = ShowWindow(window, SW_HIDE);
            }
        } else if message == WM_SHOWWINDOW && wparam.0 != 0 {
            remove_icon(window);
        } else if taskbar_created != 0
            && message == taskbar_created as u32
            && IsIconic(window).as_bool()
            && !IsWindowVisible(window).as_bool()
            && !add_icon(window)
        {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        result
    }
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ID as u32,
        ..Default::default()
    }
}

fn add_icon(window: HWND) -> bool {
    unsafe {
        let mut data = icon_data(window);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = CALLBACK;
        data.hIcon =
            HICON(SendMessageW(window, WM_GETICON, Some(WPARAM(ICON_SMALL as usize)), None).0 as _);
        if data.hIcon.is_invalid() {
            data.hIcon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        }
        for (slot, value) in data.szTip.iter_mut().zip("SamUGet".encode_utf16()) {
            *slot = value;
        }
        Shell_NotifyIconW(NIM_ADD, &data).as_bool()
    }
}

fn remove_icon(window: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(window));
    }
}
