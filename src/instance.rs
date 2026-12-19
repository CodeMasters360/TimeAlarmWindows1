use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;
use winapi::shared::winerror::ERROR_ALREADY_EXISTS;
use winapi::um::errhandlingapi::GetLastError;
use winapi::um::synchapi::CreateMutexW;
use winapi::um::winuser::{FindWindowW, PostMessageW, WM_APP};

pub const MSG_SHOW: u32 = WM_APP + 1;

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn acquire(window_title: &str) -> bool {
    let name = wide("Local\\AlarmApp_SingleInstance");
    unsafe {
        let handle = CreateMutexW(null_mut(), 0, name.as_ptr());
        if handle.is_null() {
            return true;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let title = wide(window_title);
            let hwnd = FindWindowW(null_mut(), title.as_ptr());
            if !hwnd.is_null() {
                PostMessageW(hwnd, MSG_SHOW, 0, 0);
            }
            return false;
        }
    }
    true
}
