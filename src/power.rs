#[cfg(windows)]
mod imp {
    use winapi::um::winbase::SetThreadExecutionState;
    use winapi::um::winnt::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
    use winapi::um::winuser::{mouse_event, MOUSEEVENTF_MOVE};

    pub fn set_keep_awake(on: bool) {
        unsafe {
            if on {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
            } else {
                SetThreadExecutionState(ES_CONTINUOUS);
            }
        }
    }

    pub fn wake_display() {
        unsafe {
            SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
            mouse_event(MOUSEEVENTF_MOVE, 0, 0, 0, 0);
        }
    }
}

#[cfg(windows)]
pub use imp::{set_keep_awake, wake_display};
