use super::Window;
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
const CALLBACK: u32 = WM_APP + 10;
pub(super) const RESTORE: u32 = WM_APP + 11;
pub(super) const RECREATE: u32 = WM_APP + 12;

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Notifications are translated to private thread messages. No raw
    // application state is kept in the shell window or accessed by Explorer.
    unsafe {
        if msg == CALLBACK && matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
            PostThreadMessageW(GetCurrentThreadId(), RESTORE, 0, 0);
            return 0;
        }
        if msg >= 0xc000 && msg == RegisterWindowMessageW(w!("TaskbarCreated")) {
            PostThreadMessageW(GetCurrentThreadId(), RECREATE, 0, 0);
        }
        DefWindowProcW(h, msg, w, l)
    }
}
pub(super) struct Tray {
    data: NOTIFYICONDATAW,
    pub installed: bool,
}
impl Tray {
    pub(super) fn hwnd(&self) -> HWND {
        self.data.hWnd
    }

    pub fn new() -> Self {
        // SAFETY: The class and icon use the executable's static resources. The
        // invisible top-level window receives TaskbarCreated after Explorer restarts.
        unsafe {
            let module = GetModuleHandleW(null());
            let class = w!("BaconTask.Notify");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                lpszClassName: class,
                ..Default::default()
            });
            let h = CreateWindowExW(
                0,
                class,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            let mut tray = Self {
                data: NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: h,
                    uID: 1,
                    uCallbackMessage: CALLBACK,
                    uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                    hIcon: LoadIconW(module, 101 as _),
                    ..Default::default()
                },
                installed: false,
            };
            tray.update("Idle");
            tray
        }
    }
    pub fn update(&mut self, state: &str) {
        self.data.szTip = [0; 128];
        for (out, ch) in self
            .data
            .szTip
            .iter_mut()
            .zip(format!("Bacon Task • {state}").encode_utf16())
        {
            *out = ch;
        }
        // SAFETY: NOTIFYICONDATAW and the borrowed, shared icon live on this thread.
        self.installed = !self.data.hWnd.is_null()
            && unsafe {
                Shell_NotifyIconW(
                    if self.installed { NIM_MODIFY } else { NIM_ADD },
                    &self.data,
                ) != 0
            };
    }
    pub fn rect(&self) -> RECT {
        let mut r = RECT::default();
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.data.hWnd,
            uID: 1,
            ..Default::default()
        };
        // SAFETY: Output is initialized even if the notification area is hidden.
        unsafe {
            Shell_NotifyIconGetRect(&id, &mut r);
        }
        r
    }
    pub fn minimize(&self, window: Window) {
        // SAFETY: Only hide a minimized app if the user can restore it via the tray.
        if self.installed
            && unsafe { IsIconic(window.hwnd()) != 0 && IsWindowVisible(window.hwnd()) != 0 }
        {
            window.show(SW_HIDE);
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: All resource cleanup runs on the creating thread. LoadIconW is shared.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data);
            DestroyWindow(self.data.hWnd);
        }
    }
}
