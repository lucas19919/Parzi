//! Where the window's UI thread is stuck, for the watchdog's log line. A
//! freeze is over once Parzi is killed and leaves no other trace, so the
//! calls it was in are written down while it lasts.
#![allow(
    unsafe_code,
    reason = "reads another thread's registers and walks its stack"
)]

use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{CloseHandle, HMODULE};
use windows::Win32::System::Diagnostics::Debug::{
    GetThreadContext, RtlLookupFunctionEntry, RtlVirtualUnwind, CONTEXT, CONTEXT_FULL_AMD64,
    RTL_VIRTUAL_UNWIND_HANDLER_TYPE,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread, THREAD_GET_CONTEXT,
    THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

const DEPTH: usize = 48;

static UI_THREAD: AtomicU32 = AtomicU32::new(0);

/// Called once on the UI thread, so the watchdog knows which one to look at.
pub fn this_is_the_ui_thread() {
    UI_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
}

/// `CONTEXT` has to sit on a 16-byte boundary.
#[repr(align(16))]
struct Registers(CONTEXT);

/// The calls the UI thread is in, innermost first: `user32.dll!SetFocus+0x14`.
/// Only for a thread that has not moved for seconds: it is paused just to
/// read its registers, and its stack is walked after it may run again.
pub fn ui_calls() -> Vec<String> {
    let id = UI_THREAD.load(Ordering::Relaxed);
    if id == 0 {
        return Vec::new();
    }
    let mut regs = Registers(CONTEXT {
        ContextFlags: CONTEXT_FULL_AMD64,
        ..Default::default()
    });
    let read = unsafe {
        let access = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION;
        let Ok(thread) = OpenThread(access, false, id) else {
            return Vec::new();
        };
        // Nothing between these two may take a lock or allocate: the paused
        // thread could be holding it.
        let paused = SuspendThread(thread) != u32::MAX;
        let read = paused && GetThreadContext(thread, &raw mut regs.0).is_ok();
        if paused {
            ResumeThread(thread);
        }
        let _ = CloseHandle(thread);
        read
    };
    if !read {
        return Vec::new();
    }
    walk(&mut regs.0).iter().map(|at| place(*at)).collect()
}

fn walk(regs: &mut CONTEXT) -> Vec<u64> {
    let mut calls = Vec::with_capacity(DEPTH);
    let Some(top) = stack_top(regs.Rsp) else {
        return calls;
    };
    while calls.len() < DEPTH && regs.Rip != 0 {
        calls.push(regs.Rip);
        let from = regs.Rsp;
        unsafe {
            let mut base = 0;
            let entry = RtlLookupFunctionEntry(regs.Rip, &raw mut base, None);
            if entry.is_null() {
                // A function that saves nothing: its caller is on top of the stack.
                regs.Rip = *(regs.Rsp as *const u64);
                regs.Rsp += 8;
            } else {
                let mut data = std::ptr::null_mut();
                let mut frame = 0;
                RtlVirtualUnwind(
                    RTL_VIRTUAL_UNWIND_HANDLER_TYPE(0),
                    base,
                    regs.Rip,
                    entry,
                    regs,
                    &raw mut data,
                    &raw mut frame,
                    None,
                );
            }
        }
        // Callers sit higher on the stack; anything else is not a stack.
        if regs.Rsp <= from || regs.Rsp + 8 > top {
            break;
        }
    }
    calls
}

/// The end of the stack that `at` is on.
fn stack_top(at: u64) -> Option<u64> {
    let mut info = MEMORY_BASIC_INFORMATION::default();
    let size = std::mem::size_of::<MEMORY_BASIC_INFORMATION>();
    let got = unsafe { VirtualQuery(Some(at as *const _), &raw mut info, size) };
    (got != 0).then(|| info.BaseAddress as u64 + info.RegionSize as u64)
}

/// The file an address is in, the function when the file names it, and how
/// far into it.
fn place(at: u64) -> String {
    let mut module = HMODULE::default();
    let flags =
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let known = unsafe {
        GetModuleHandleExW(
            flags,
            windows::core::PCWSTR(at as *const u16),
            &raw mut module,
        )
    };
    if known.is_err() {
        return format!("{at:#x}");
    }
    let mut buf = [0u16; 260];
    let len = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
    let path = String::from_utf16_lossy(&buf[..len]);
    let name = path.rsplit('\\').next().unwrap_or_default().to_string();
    let offset = at - module.0 as u64;
    match unsafe { nearest_export(module.0 as *const u8, offset) } {
        Some((function, from)) => format!("{name}!{function}+{:#x}", offset - from),
        None => format!("{name}+{offset:#x}"),
    }
}

/// The exported function that starts closest before `offset` in a loaded
/// file. A private function in between shows as the one before it, so a large
/// distance means "somewhere after".
unsafe fn nearest_export(base: *const u8, offset: u64) -> Option<(String, u64)> {
    unsafe fn at<T: Copy>(base: *const u8, offset: u32) -> T {
        unsafe { base.add(offset as usize).cast::<T>().read_unaligned() }
    }
    unsafe {
        // The PE header: where the 64-bit optional header keeps its export table.
        let header: u32 = at(base, 0x3c);
        let exports: u32 = at(base, header + 24 + 112);
        if exports == 0 {
            return None;
        }
        let count: u32 = at(base, exports + 24);
        let functions: u32 = at(base, exports + 28);
        let names: u32 = at(base, exports + 32);
        let ordinals: u32 = at(base, exports + 36);
        let (name, from) = (0..count)
            .map(|i| {
                let slot: u16 = at(base, ordinals + i * 2);
                let from: u32 = at(base, functions + u32::from(slot) * 4);
                (i, u64::from(from))
            })
            .filter(|(_, from)| *from <= offset)
            .max_by_key(|(_, from)| *from)?;
        let text: u32 = at(base, names + name * 4);
        let text = std::ffi::CStr::from_ptr(base.add(text as usize).cast());
        Some((text.to_string_lossy().into_owned(), from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_thread_shows_what_it_waits_in() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let waiting = std::thread::spawn(move || {
            this_is_the_ui_thread();
            tx.send(()).unwrap();
            let _ = stopped.recv();
        });
        rx.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let calls = ui_calls();
        stop.send(()).unwrap();
        waiting.join().unwrap();
        assert!(calls.len() > 4, "{calls:?}");
        assert!(calls[0].starts_with("ntdll.dll!"), "{calls:?}");
        // Walked to the very start of the thread, so nothing was misread.
        assert!(
            calls.iter().any(|c| c.contains("RtlUserThreadStart")),
            "{calls:?}"
        );
    }
}
