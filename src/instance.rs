use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;
use std::sync::OnceLock;
use winapi::shared::winerror::ERROR_ALREADY_EXISTS;
use winapi::um::errhandlingapi::GetLastError;
use winapi::um::synchapi::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject};
use winapi::um::winbase::{INFINITE, WAIT_OBJECT_0};
use winapi::um::winnt::HANDLE;

static SHOW_EVENT: OnceLock<usize> = OnceLock::new();

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn open_event() -> HANDLE {
    let name = wide("Local\\AlarmApp_ShowWindow");
    unsafe { CreateEventW(null_mut(), 0, 0, name.as_ptr()) }
}

pub fn acquire() -> bool {
    let name = wide("Local\\AlarmApp_SingleInstance");
    unsafe {
        let mutex = CreateMutexW(null_mut(), 0, name.as_ptr());
        if mutex.is_null() {
            return true;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let event = open_event();
            if !event.is_null() {
                SetEvent(event);
            }
            return false;
        }
    }
    let event = open_event();
    if !event.is_null() {
        let _ = SHOW_EVENT.set(event as usize);
    }
    true
}

pub fn listen<F: Fn() + Send + 'static>(on_show: F) {
    let Some(handle) = SHOW_EVENT.get().copied() else {
        return;
    };
    std::thread::spawn(move || loop {
        let result = unsafe { WaitForSingleObject(handle as HANDLE, INFINITE) };
        if result != WAIT_OBJECT_0 {
            break;
        }
        on_show();
    });
}
