/// Win32 invisible teleprompter & click-through helpers (Windows 10 2004+ / Windows 11).
/// Uses `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` so the teleprompter HUD
/// never appears in Windows Graphics Capture recordings or screen-sharing output.
pub const WDA_NONE: u32 = 0x0000_0000;
pub const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;

pub fn set_window_exclude_from_capture(hwnd: isize, excluded: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::GetLastError;
        use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowDisplayAffinity;
        let affinity = if excluded {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        let ok = unsafe { SetWindowDisplayAffinity(hwnd as *mut core::ffi::c_void, affinity) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            Err(format!(
                "SetWindowDisplayAffinity failed (Win32 error {err}; requires Windows 10 2004+ and valid top-level HWND)"
            ))
        } else {
            Ok(())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, excluded);
        Ok(())
    }
}

pub fn set_window_click_through(hwnd: isize, enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_TRANSPARENT,
        };
        let handle = hwnd as *mut core::ffi::c_void;
        unsafe { SetLastError(0) };
        let ex_style = unsafe { GetWindowLongPtrW(handle, GWL_EXSTYLE) };
        if ex_style == 0 {
            let err = unsafe { GetLastError() };
            if err != 0 {
                return Err(format!("GetWindowLongPtrW failed (Win32 error {err})"));
            }
        }
        let flag = (WS_EX_LAYERED | WS_EX_TRANSPARENT) as isize;
        let next_style = if enabled {
            ex_style | flag
        } else {
            ex_style & !(WS_EX_TRANSPARENT as isize)
        };
        unsafe { SetLastError(0) };
        let prev = unsafe { SetWindowLongPtrW(handle, GWL_EXSTYLE, next_style) };
        if prev == 0 {
            let err = unsafe { GetLastError() };
            if err != 0 {
                return Err(format!("SetWindowLongPtrW failed (Win32 error {err})"));
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, enabled);
        Ok(())
    }
}
