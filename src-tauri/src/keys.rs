//! Keeps key messages from tao, which hangs the window when one meets a change of focus: it holds
//! a lock while it peeks at the queue, and the focus message delivered there asks for it again.
#![allow(unsafe_code, reason = "a Win32 window procedure")]

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_KEYFIRST, WM_KEYLAST};

const ID: usize = 0x5041_525A;

unsafe extern "system" fn on_message(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        if (WM_KEYFIRST..=WM_KEYLAST).contains(&msg) {
            // Parzi reads keys in its pages. Windows still gets Alt+F4 and Alt+Space.
            return DefWindowProcW(hwnd, msg, w, l);
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

/// Call it on the window's own thread: Windows refuses it from another.
fn guard(hwnd: HWND) -> bool {
    unsafe { SetWindowSubclass(hwnd, Some(on_message), ID, 0) }.as_bool()
}

pub fn guard_window(window: &tauri::WebviewWindow) {
    let own = window.clone();
    let posted = window.run_on_main_thread(move || {
        if !own.hwnd().is_ok_and(guard) {
            tracing::warn!("key messages of {} are not guarded", own.label());
        }
    });
    if let Err(e) = posted {
        tracing::warn!("key messages are not guarded: {e}");
    }
}
