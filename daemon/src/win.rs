use crate::config::normalize_exe_name;
use crate::engine::{AppRef, WindowInfo};
use serde::Serialize;
use std::collections::HashMap;
use std::ffi::OsString;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, MAX_PATH,
    WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW, GetWindow, GetWindowLongW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
    PostMessageW, GA_ROOT, GWL_EXSTYLE, GW_OWNER, WM_CLOSE, WS_EX_TOOLWINDOW,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "SlotLock";

#[derive(Debug, Clone, Serialize)]
pub struct RunningApp {
    pub exe_name: String,
    pub exe_path: String,
    pub window_count: usize,
    pub sample_title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenWindowDto {
    pub hwnd: isize,
    pub exe_name: String,
    pub exe_path: String,
    pub title: String,
}

pub struct InstanceGuard {
    handle: HANDLE,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

/// Acquires a single-instance named mutex. Returns `Ok(None)` if another instance is already running.
pub fn acquire_single_instance(name: &str) -> Result<Option<InstanceGuard>, String> {
    let wide = to_wide_null(name);
    unsafe {
        let handle = CreateMutexW(None, false, PCWSTR(wide.as_ptr()))
            .map_err(|e| format!("CreateMutexW failed: {}", e))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return Ok(None);
        }
        Ok(Some(InstanceGuard { handle }))
    }
}

pub fn hwnd_from_isize(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

pub fn hwnd_to_isize(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

pub fn is_window_alive(raw_hwnd: isize) -> bool {
    let hwnd = hwnd_from_isize(raw_hwnd);
    unsafe { IsWindow(Some(hwnd)).as_bool() && IsWindowVisible(hwnd).as_bool() }
}

/// Checks whether a window handle represents a user-facing top-level window.
/// Returns `(is_real_now, has_empty_title)` so callers can distinguish splash/uninitialized windows
/// that need a 1-second grace window (PRD §10) from non-real helper/tool/cloaked windows.
pub fn inspect_window_flags(hwnd: HWND) -> (bool, bool) {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return (false, false);
        }
        // Top-level check: root ancestor must equal itself
        if GetAncestor(hwnd, GA_ROOT) != hwnd {
            return (false, false);
        }
        // Unowned check: owned dialogs/popups/splash belong to a parent window
        if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
            if !owner.0.is_null() {
                return (false, false);
            }
        }
        // Exclude WS_EX_TOOLWINDOW
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
            return (false, false);
        }
        // Exclude DWM-cloaked windows (suspended UWP apps, hidden virtual desktop shell hosts, etc.)
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut core::ffi::c_void,
            size_of::<u32>() as u32,
        );
        if hr.is_ok() && cloaked != 0 {
            return (false, false);
        }

        let title_len = GetWindowTextLengthW(hwnd);
        if title_len <= 0 {
            return (false, true);
        }
        (true, false)
    }
}

pub fn is_real_window(hwnd: HWND) -> bool {
    inspect_window_flags(hwnd).0
}

pub fn window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

fn window_class_name(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let copied = GetClassNameW(hwnd, &mut buf);
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

fn process_exe_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; MAX_PATH as usize * 4];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        res.ok()?;
        Some(OsString::from_wide(&buf[..len as usize]).to_string_lossy().into_owned())
    }
}

struct UwpSearchCtx {
    host_pid: u32,
    core_pid: Option<u32>,
    fallback_pid: Option<u32>,
}

unsafe extern "system" fn find_uwp_child_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut UwpSearchCtx);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 && pid != ctx.host_pid {
        let class_name = window_class_name(hwnd);
        if class_name == "Windows.UI.Core.CoreWindow" {
            ctx.core_pid = Some(pid);
            return BOOL(0); // stop enumeration
        }
        if ctx.fallback_pid.is_none() {
            ctx.fallback_pid = Some(pid);
        }
    }
    BOOL(1)
}

/// Resolves `(exe_name, full_exe_path)` for a window, transparently unwrapping UWP
/// `ApplicationFrameHost.exe` windows to the hosted `CoreWindow` process (e.g. `SystemSettings.exe`,
/// `CalculatorApp.exe`).
pub fn resolve_window_exe(hwnd: HWND) -> Option<(String, String)> {
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    let path = process_exe_path(pid)?;
    let name = Path::new(&path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.clone());

    if normalize_exe_name(&name) == "applicationframehost.exe" {
        let mut ctx = UwpSearchCtx {
            host_pid: pid,
            core_pid: None,
            fallback_pid: None,
        };
        unsafe {
            let _ = EnumChildWindows(
                Some(hwnd),
                Some(find_uwp_child_cb),
                LPARAM(&mut ctx as *mut UwpSearchCtx as isize),
            );
        }
        if let Some(child_pid) = ctx.core_pid.or(ctx.fallback_pid) {
            if let Some(child_path) = process_exe_path(child_pid) {
                let child_name = Path::new(&child_path)
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| child_path.clone());
                return Some((child_name, child_path));
            }
        }
        // Suspended or initializing UWP frame without hosted child yet; skip to avoid false close.
        return None;
    }

    Some((name, path))
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<WindowInfo>);
    if !is_real_window(hwnd) {
        return BOOL(1);
    }
    let Some((name, path)) = resolve_window_exe(hwnd) else {
        return BOOL(1);
    };
    let title = window_title(hwnd);
    list.push(WindowInfo {
        hwnd: hwnd_to_isize(hwnd),
        app: AppRef {
            name,
            path: Some(path),
        },
        title,
    });
    BOOL(1)
}

pub fn enumerate_windows() -> Vec<WindowInfo> {
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(enum_windows_cb),
            LPARAM(&mut list as *mut Vec<WindowInfo> as isize),
        );
    }
    list
}

pub fn list_open_windows() -> Vec<OpenWindowDto> {
    enumerate_windows()
        .into_iter()
        .map(|w| OpenWindowDto {
            hwnd: w.hwnd,
            exe_name: w.app.name,
            exe_path: w.app.path.unwrap_or_default(),
            title: w.title,
        })
        .collect()
}

pub fn list_running_apps() -> Vec<RunningApp> {
    let windows = enumerate_windows();
    let mut grouped: HashMap<String, RunningApp> = HashMap::new();
    for w in windows {
        let key = normalize_exe_name(&w.app.name);
        let entry = grouped.entry(key).or_insert_with(|| RunningApp {
            exe_name: w.app.name.clone(),
            exe_path: w.app.path.clone().unwrap_or_default(),
            window_count: 0,
            sample_title: w.title.clone(),
        });
        entry.window_count += 1;
    }
    let mut apps: Vec<RunningApp> = grouped.into_values().collect();
    apps.sort_by(|a, b| {
        a.exe_name
            .to_ascii_lowercase()
            .cmp(&b.exe_name.to_ascii_lowercase())
    });
    apps
}

pub fn send_wm_close(raw_hwnd: isize) -> Result<(), String> {
    let hwnd = hwnd_from_isize(raw_hwnd);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return Ok(());
        }
        PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))
            .map_err(|e| format!("PostMessageW(WM_CLOSE) failed: {}", e))
    }
}

/// Immediately terminates all running processes matching `exe_name` (case-insensitive)
/// so blocked apps do not linger in the tray or background eating RAM.
pub fn kill_processes_by_exe(exe_name: &str) -> usize {
    let target = normalize_exe_name(exe_name);
    if target.is_empty() {
        return 0;
    }
    let self_pid = std::process::id();
    let mut killed = 0usize;

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return 0;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid != 0 && pid != self_pid {
                    let nul = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let proc_name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                    if normalize_exe_name(&proc_name) == target {
                        if let Ok(proc_handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                            if TerminateProcess(proc_handle, 1).is_ok() {
                                killed += 1;
                            }
                            let _ = CloseHandle(proc_handle);
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }

    killed
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn parse_hotkey(spec: &str) -> Result<(HOT_KEY_MODIFIERS, u32), String> {
    let parts: Vec<&str> = spec
        .split('+')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("empty hotkey specification".to_string());
    }

    let mut mods = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;

    for (idx, part) in parts.iter().enumerate() {
        let upper = part.to_ascii_uppercase();
        let is_last = idx + 1 == parts.len();
        if !is_last {
            match upper.as_str() {
                "CTRL" | "CONTROL" => mods |= MOD_CONTROL,
                "ALT" => mods |= MOD_ALT,
                "SHIFT" => mods |= MOD_SHIFT,
                "WIN" | "SUPER" => mods |= MOD_WIN,
                _ => return Err(format!("unknown hotkey modifier '{}'", part)),
            }
        } else {
            vk = Some(parse_vk(&upper)?);
        }
    }

    let key = vk.ok_or_else(|| "missing hotkey key".to_string())?;
    Ok((mods, key))
}

fn parse_vk(key: &str) -> Result<u32, String> {
    if key.len() == 1 {
        let ch = key.as_bytes()[0];
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Ok(ch as u32);
        }
    }
    if let Some(rest) = key.strip_prefix('F') {
        if let Ok(num) = rest.parse::<u32>() {
            if (1..=24).contains(&num) {
                return Ok(0x70 + (num - 1));
            }
        }
    }
    match key {
        "SPACE" => Ok(0x20),
        "ENTER" | "RETURN" => Ok(0x0D),
        "TAB" => Ok(0x09),
        "ESC" | "ESCAPE" => Ok(0x1B),
        _ => Err(format!("unsupported hotkey key '{}'", key)),
    }
}

pub fn is_autostart_enabled() -> bool {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let res = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            None,
            None,
        );
        let _ = RegCloseKey(hkey);
        res.is_ok()
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE_NAME);

    unsafe {
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW failed: {}", e))?;

        let result = if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("failed to get current_exe: {}", e))?;
            let cmd = format!("\"{}\" --tray", exe.display());
            let wide_cmd = to_wide_null(&cmd);
            let bytes = std::slice::from_raw_parts(
                wide_cmd.as_ptr() as *const u8,
                wide_cmd.len() * size_of::<u16>(),
            );
            RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), Some(0), REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("RegSetValueExW failed: {}", e))
        } else {
            let err = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            if err.is_ok() {
                Ok(())
            } else {
                // Deleting missing value is not fatal
                Ok(())
            }
        };

        let _ = RegCloseKey(hkey);
        result
    }
}

#[allow(dead_code)]
pub fn current_module_hinstance() -> HINSTANCE {
    HINSTANCE::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hotkeys_correctly() {
        let (mods, vk) = parse_hotkey("Ctrl+Alt+F").expect("valid hotkey");
        assert!(mods.contains(MOD_CONTROL));
        assert!(mods.contains(MOD_ALT));
        assert!(mods.contains(MOD_NOREPEAT));
        assert_eq!(vk, b'F' as u32);

        let (mods2, vk2) = parse_hotkey("Ctrl+Shift+F12").expect("valid fn hotkey");
        assert!(mods2.contains(MOD_SHIFT));
        assert_eq!(vk2, 0x7B);

        assert!(parse_hotkey("InvalidMod+F").is_err());
        assert!(parse_hotkey("").is_err());
    }
}
