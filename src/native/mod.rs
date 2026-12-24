mod diagnostics;
pub mod hooks;
mod input;
mod raw_mouse;
mod tray;

use crate::sequence::Screen;
use std::{
    ffi::OsString,
    mem::size_of,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::Gdi::*,
        System::Com::*,
        UI::{Controls::Dialogs::*, WindowsAndMessaging::*},
    },
    core::w,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct Window(pub isize);
impl Window {
    pub fn show_from_tray(self) {
        self.show(SW_SHOWNOACTIVATE)
    }
    fn hwnd(self) -> HWND {
        self.0 as HWND
    }
    pub fn position(self) -> Option<[i32; 2]> {
        let mut r = RECT::default();
        // SAFETY: The handle is borrowed from winit. Invalid/destroyed windows return zero.
        unsafe {
            if IsIconic(self.hwnd()) != 0
                || IsZoomed(self.hwnd()) != 0
                || GetWindowRect(self.hwnd(), &mut r) == 0
            {
                return None;
            }
        }
        Some([r.left, r.top])
    }
    pub fn restore_position(self, [x, y]: [i32; 2]) {
        // SAFETY: Only restore a reachable title bar, in physical pixels.
        unsafe {
            if !MonitorFromPoint(
                POINT {
                    x: x.saturating_add(100),
                    y: y.saturating_add(12),
                },
                MONITOR_DEFAULTTONULL,
            )
            .is_null()
            {
                SetWindowPos(
                    self.hwnd(),
                    null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
    }
    pub fn appearance(self, pin: bool, opacity: u8) -> Result<(), String> {
        let h = self.hwnd();
        // SAFETY: Preserve unrelated extended styles. SWP_NOACTIVATE avoids stealing focus.
        unsafe {
            let z = if pin { HWND_TOPMOST } else { HWND_NOTOPMOST };
            if SetWindowPos(h, z, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE) == 0 {
                return Err(last_error());
            }
            let old = GetWindowLongPtrW(h, GWL_EXSTYLE);
            if opacity < 100 {
                SetWindowLongPtrW(h, GWL_EXSTYLE, old | WS_EX_LAYERED as isize);
                if SetLayeredWindowAttributes(
                    h,
                    0,
                    (u16::from(opacity) * 255 / 100) as u8,
                    LWA_ALPHA,
                ) == 0
                {
                    SetWindowLongPtrW(h, GWL_EXSTYLE, old);
                    return Err(format!("Opacity unavailable: {}", last_error()));
                }
            } else if old & WS_EX_LAYERED as isize != 0 {
                SetWindowLongPtrW(h, GWL_EXSTYLE, old & !(WS_EX_LAYERED as isize));
            }
        }
        Ok(())
    }
    pub fn is_visible(self) -> bool {
        // SAFETY: Read-only window query.
        unsafe { IsWindowVisible(self.hwnd()) != 0 && IsIconic(self.hwnd()) == 0 }
    }
    fn show(self, how: i32) {
        // SAFETY: May be called from the hotkey thread. Never wait for the UI thread.
        unsafe {
            ShowWindowAsync(self.hwnd(), how);
        }
    }
    fn owns(self, window: HWND) -> bool {
        // SAFETY: Windows validates the HWND before querying its root owner.
        !window.is_null() && unsafe { GetAncestor(window, GA_ROOTOWNER) == self.hwnd() }
    }
    fn owns_point(self, point: POINT) -> bool {
        if !self.is_visible() {
            return false;
        }
        let mut rect = RECT::default();
        // SAFETY: This queries only our own HWND and initializes the rectangle.
        if unsafe { GetWindowRect(self.hwnd(), &mut rect) } == 0 {
            return false;
        }
        // Avoid hit-testing arbitrary external points from the low-level mouse hook.
        // Only points within our visible window can be Bacon Task controls.
        hit_test_if_inside(rect, point, || {
            // SAFETY: The point is in our own window bounds. The root-owner
            // check still allows input to another window covering those bounds.
            self.owns(unsafe { WindowFromPoint(point) })
        })
    }
}
fn hit_test_if_inside(rect: RECT, point: POINT, hit_test: impl FnOnce() -> bool) -> bool {
    // SAFETY: The rectangle and point are valid local values.
    (unsafe { PtInRect(&rect, point) } != 0) && hit_test()
}

#[test]
fn hit_test_runs_only_inside_our_window() {
    let rect = RECT {
        left: 100,
        top: 100,
        right: 300,
        bottom: 200,
    };
    for point in [
        POINT { x: 99, y: 150 },
        POINT { x: 300, y: 150 },
        POINT { x: 200, y: 200 },
        POINT { x: -500, y: 200 },
    ] {
        assert!(!hit_test_if_inside(rect, point, || {
            panic!("must not hit-test an external window")
        }));
    }
    assert!(hit_test_if_inside(rect, POINT { x: 100, y: 100 }, || true));
    assert!(!hit_test_if_inside(rect, POINT { x: 150, y: 150 }, || {
        false
    }));
}

fn last_error() -> String {
    std::io::Error::last_os_error().to_string()
}

pub fn layout() -> (Screen, Vec<Screen>) {
    unsafe extern "system" fn collect(_: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> i32 {
        // SAFETY: EnumDisplayMonitors calls synchronously with a valid RECT and our Vec.
        let (r, out) = unsafe { (*r, &mut *(data as *mut Vec<Screen>)) };
        out.push(Screen {
            x: r.left,
            y: r.top,
            width: r.right - r.left,
            height: r.bottom - r.top,
        });
        1
    }
    let mut screens: Vec<Screen> = Vec::new();
    // SAFETY: This process declares PerMonitorV2. All coordinates here are physical.
    let desktop = unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect),
            &mut screens as *mut _ as isize,
        );
        Screen {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    };
    if screens.is_empty() {
        screens.push(desktop)
    }
    screens.sort_by_key(|s| (s.x, s.y));
    (desktop, screens)
}

pub fn file_dialog(window: Window, save: bool) -> Result<Option<PathBuf>, String> {
    let mut name = vec![0u16; 32768];
    let mut info = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: window.hwnd(),
        lpstrFilter: w!("Bacon Task (*.bacon)\0*.bacon\0"),
        lpstrDefExt: w!("bacon"),
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    // SAFETY: Called on a dedicated worker. The filename buffer and filter outlive the dialog.
    unsafe {
        let initialized = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let ok = if save {
            GetSaveFileNameW(&mut info)
        } else {
            GetOpenFileNameW(&mut info)
        };
        let err = CommDlgExtendedError();
        if initialized {
            CoUninitialize()
        }
        if ok == 0 {
            return if err == 0 {
                Ok(None)
            } else {
                Err(format!("File dialog error {err}"))
            };
        }
    }
    let n = name.iter().position(|&x| x == 0).unwrap_or(name.len());
    let path = PathBuf::from(OsString::from_wide(&name[..n]));
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("bacon"))
    {
        return Err("Choose a file with the .bacon extension.".into());
    }
    Ok(Some(path))
}

#[test]
#[ignore = "Creates a private, invisible Win32 test window"]
fn pin_and_opacity_can_be_applied_and_reversed() {
    // SAFETY: Create and destroy a private window on this test thread. No application
    // windows or user input are touched.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            w!("STATIC"),
            w!("Bacon Task test"),
            WS_POPUP,
            0,
            0,
            32,
            32,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!hwnd.is_null());
        let window = Window(hwnd as isize);
        window.appearance(true, 80).unwrap();
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let mut alpha = 0;
        let read = GetLayeredWindowAttributes(hwnd, null_mut(), &mut alpha, null_mut());
        window.appearance(false, 100).unwrap();
        let reset = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        DestroyWindow(hwnd);
        assert_ne!(style & WS_EX_TOPMOST, 0);
        assert_ne!(read, 0);
        assert_eq!(alpha, 204);
        assert_eq!(reset & (WS_EX_TOPMOST | WS_EX_LAYERED), 0);
    }
}
