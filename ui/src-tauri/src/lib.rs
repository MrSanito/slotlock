use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

const PIPE_NAME: &str = r"\\.\pipe\slotlock";
const MAX_MSG_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiRunningApp {
    pub exe_name: String,
    pub exe_path: String,
    pub window_count: usize,
    pub sample_title: String,
    #[serde(default)]
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiOpenWindow {
    pub hwnd: isize,
    pub exe_name: String,
    pub exe_path: String,
    pub title: String,
    #[serde(default)]
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiSnapshot {
    pub daemon_connected: bool,
    pub picker_mode: bool,
    pub state: Option<Value>,
    pub config: Value,
    pub stats: Value,
    pub data_dir: String,
}

fn is_picker_mode() -> bool {
    std::env::args().any(|a| a == "--pick")
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn data_dir() -> Result<PathBuf, String> {
    if let Some(base) = BaseDirs::new() {
        return Ok(base.config_dir().join("SlotLock"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Ok(PathBuf::from(appdata).join("SlotLock"));
    }
    Err("unable to locate %APPDATA%".to_string())
}

struct PipeConn {
    handle: HANDLE,
}

impl PipeConn {
    fn connect() -> io::Result<Self> {
        let wide = to_wide_null(PIPE_NAME);
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .map_err(|e| io::Error::new(io::ErrorKind::NotConnected, e.to_string()))?
        };
        Ok(Self { handle })
    }

    fn exchange(&mut self, req: &Value) -> Result<Value, String> {
        let line = format!(
            "{}\n",
            serde_json::to_string(req).map_err(|e| e.to_string())?
        );
        let bytes = line.as_bytes();
        let mut written = 0u32;
        while (written as usize) < bytes.len() {
            let mut chunk = 0u32;
            unsafe {
                WriteFile(
                    self.handle,
                    Some(&bytes[written as usize..]),
                    Some(&mut chunk),
                    None,
                )
                .map_err(|e| format!("pipe write failed: {}", e))?;
            }
            if chunk == 0 {
                return Err("pipe write returned 0 bytes".to_string());
            }
            written += chunk;
        }
        unsafe {
            let _ = FlushFileBuffers(self.handle);
        }

        let mut buf = Vec::with_capacity(1024);
        let mut byte = [0u8; 1];
        loop {
            let mut read = 0u32;
            let ok = unsafe { ReadFile(self.handle, Some(&mut byte), Some(&mut read), None) };
            if ok.is_err() || read == 0 {
                break;
            }
            if byte[0] == b'\n' {
                break;
            }
            if buf.len() < MAX_MSG_BYTES {
                buf.push(byte[0]);
            }
        }
        let text = String::from_utf8_lossy(&buf).trim().to_string();
        if text.is_empty() {
            return Err("empty reply from daemon".to_string());
        }
        serde_json::from_str(&text).map_err(|e| format!("invalid JSON reply: {}", e))
    }
}

impl Drop for PipeConn {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

fn call_pipe(req: Value) -> Result<Value, String> {
    let mut conn = PipeConn::connect().map_err(|e| format!("daemon offline: {}", e))?;
    conn.exchange(&req)
}

fn default_config_json() -> Value {
    json!({
        "version": 1,
        "session": { "cooldown_minutes": 0, "active_profile": "focus", "autostart": false, "prompt_picker_on_start": true },
        "always_allowed": ["explorer.exe", "taskmgr.exe", "SystemSettings.exe", "slotlock.exe", "slotlock-ui.exe"],
        "free_apps": ["Spotify.exe", "CalculatorApp.exe"],
        "profiles": [
            {
                "id": "focus",
                "name": "Focus",
                "slots": [
                    { "name": "Editor", "apps": ["Code.exe", "Antigravity IDE.exe"], "max_windows": 1 },
                    { "name": "Terminal or Browser", "apps": ["WindowsTerminal.exe", "brave.exe"], "max_windows": 1, "max_tabs": 3 }
                ]
            },
            {
                "id": "research",
                "name": "Research",
                "slots": [
                    { "name": "Editor", "apps": ["Code.exe", "Antigravity IDE.exe"], "max_windows": 1 },
                    { "name": "Browser", "apps": ["brave.exe"], "max_windows": 1, "max_tabs": 3 }
                ]
            },
            {
                "id": "coding",
                "name": "Coding",
                "slots": [
                    { "name": "Editor", "apps": ["Code.exe", "Antigravity IDE.exe"], "max_windows": 1 },
                    { "name": "Terminal", "apps": ["WindowsTerminal.exe"], "max_windows": 1 }
                ]
            }
        ],
        "enforcement": { "grace_ms": 3000, "hard_kill": true, "toast": true, "dry_run": false },
        "hotkeys": { "toggle_session": "Ctrl+Alt+F", "next_profile": "Ctrl+Alt+P" }
    })
}

fn read_offline_config(dir: &Path) -> Value {
    let path = dir.join("config.json");
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            return v;
        }
    }
    default_config_json()
}

fn read_offline_stats(dir: &Path) -> Value {
    let path = dir.join("events.jsonl");
    let raw = fs::read_to_string(path).unwrap_or_default();
    let mut daily_focus: BTreeMap<String, u64> = BTreeMap::new();
    let mut daily_blocks: BTreeMap<String, u64> = BTreeMap::new();
    let mut app_blocks: HashMap<String, u64> = HashMap::new();
    let mut early_exits = 0u64;
    let mut open_start: Option<u64> = None;

    for line in raw.lines() {
        let Ok(ev) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        let kind = ev.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let ts = ev.get("ts").and_then(|v| v.as_u64()).unwrap_or(0);
        match kind {
            "session_start" => {
                if open_start.is_none() {
                    open_start = Some(ts);
                }
            }
            "session_end" => {
                if ev.get("early_exit").and_then(|v| v.as_bool()).unwrap_or(false) {
                    early_exits += 1;
                }
                if let Some(start) = open_start.take() {
                    if ts > start {
                        let day = utc_date(start);
                        *daily_focus.entry(day).or_default() += (ts - start) / 60;
                    }
                }
            }
            "block" => {
                let day = utc_date(ts);
                *daily_blocks.entry(day).or_default() += 1;
                if let Some(app) = ev.get("app").and_then(|v| v.as_str()) {
                    *app_blocks.entry(app.to_string()).or_default() += 1;
                }
            }
            _ => {}
        }
    }

    let mut days_map: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for (d, m) in daily_focus {
        days_map.entry(d).or_insert((0, 0)).0 += m;
    }
    for (d, b) in daily_blocks {
        days_map.entry(d).or_insert((0, 0)).1 += b;
    }

    let days: Vec<Value> = days_map
        .iter()
        .map(|(date, (focus_minutes, blocks))| {
            json!({ "date": date, "focus_minutes": focus_minutes, "blocks": blocks })
        })
        .collect();
    let total_focus_minutes: u64 = days_map.values().map(|(m, _)| *m).sum();
    let total_blocks: u64 = days_map.values().map(|(_, b)| *b).sum();

    let mut top: Vec<(String, u64)> = app_blocks.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top.truncate(10);
    let top_blocked_apps: Vec<Value> = top
        .into_iter()
        .map(|(app, count)| json!({ "app": app, "count": count }))
        .collect();

    json!({
        "days": days,
        "top_blocked_apps": top_blocked_apps,
        "total_focus_minutes": total_focus_minutes,
        "total_blocks": total_blocks,
        "early_exits": early_exits
    })
}

fn utc_date(epoch_secs: u64) -> String {
    let days = (epoch_secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}", year, m, d)
}

#[tauri::command]
fn get_snapshot() -> Result<UiSnapshot, String> {
    let dir = data_dir()?;
    let dir_str = dir.display().to_string();

    if let Ok(state_resp) = call_pipe(json!({ "type": "get_state" })) {
        let config_resp = call_pipe(json!({ "type": "get_config" }))?;
        let stats_resp = call_pipe(json!({ "type": "get_stats" }))?;
        let config = config_resp
            .get("config")
            .cloned()
            .unwrap_or_else(|| read_offline_config(&dir));
        let stats = stats_resp
            .get("summary")
            .cloned()
            .unwrap_or_else(|| read_offline_stats(&dir));
        return Ok(UiSnapshot {
            daemon_connected: true,
            picker_mode: is_picker_mode(),
            state: Some(state_resp),
            config,
            stats,
            data_dir: dir_str,
        });
    }

    Ok(UiSnapshot {
        daemon_connected: false,
        picker_mode: is_picker_mode(),
        state: None,
        config: read_offline_config(&dir),
        stats: read_offline_stats(&dir),
        data_dir: dir_str,
    })
}

#[tauri::command]
fn send_daemon_action(action: Value) -> Result<Value, String> {
    call_pipe(action)
}

#[tauri::command]
fn set_config(config: Value) -> Result<Value, String> {
    if let Ok(resp) = call_pipe(json!({ "type": "set_config", "config": config })) {
        if resp.get("type").and_then(|v| v.as_str()) == Some("error") {
            let msg = resp
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Failed to update config");
            return Err(msg.to_string());
        }
        return Ok(resp);
    }

    let dir = data_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("config.json");
    let pretty = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    fs::write(&path, format!("{}\n", pretty)).map_err(|e| e.to_string())?;
    Ok(json!({
        "type": "result",
        "ok": true,
        "cooldown_started": false,
        "message": "Saved config.json (daemon offline; applies when daemon starts)"
    }))
}

#[tauri::command]
fn list_running_apps() -> Result<Vec<UiRunningApp>, String> {
    let resp = call_pipe(json!({ "type": "list_running_apps" }))?;
    let Some(apps_val) = resp.get("apps") else {
        return Ok(Vec::new());
    };
    let mut apps: Vec<UiRunningApp> =
        serde_json::from_value(apps_val.clone()).map_err(|e| e.to_string())?;
    for app in &mut apps {
        if !app.exe_path.is_empty() {
            app.icon_data_url = extract_exe_icon_data_url(&app.exe_path);
        }
    }
    Ok(apps)
}

#[tauri::command]
fn list_open_windows() -> Result<Vec<UiOpenWindow>, String> {
    let resp = call_pipe(json!({ "type": "list_open_windows" }))?;
    let Some(wins_val) = resp.get("windows") else {
        return Ok(Vec::new());
    };
    let mut windows: Vec<UiOpenWindow> =
        serde_json::from_value(wins_val.clone()).map_err(|e| e.to_string())?;
    let mut icon_cache: HashMap<String, Option<String>> = HashMap::new();
    for win in &mut windows {
        if !win.exe_path.is_empty() {
            let icon = icon_cache
                .entry(win.exe_path.clone())
                .or_insert_with(|| extract_exe_icon_data_url(&win.exe_path))
                .clone();
            win.icon_data_url = icon;
        }
    }
    Ok(windows)
}

#[tauri::command]
fn close_app(app: tauri::AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn start_daemon() -> Result<(), String> {
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut candidates = Vec::new();
    if let Some(parent) = current.parent() {
        candidates.push(parent.join("slotlock.exe"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("daemon").join("target").join("release").join("slotlock.exe"));
        candidates.push(cwd.join("daemon").join("target").join("debug").join("slotlock.exe"));
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.join("daemon").join("target").join("release").join("slotlock.exe"));
            candidates.push(parent.join("daemon").join("target").join("debug").join("slotlock.exe"));
        }
    }

    let exe = candidates
        .into_iter()
        .find(|p| p.exists())
        .ok_or_else(|| "slotlock.exe not found beside UI or in daemon/target".to_string())?;

    Command::new(exe)
        .arg("--tray")
        .spawn()
        .map_err(|e| format!("failed to launch daemon: {}", e))?;

    std::thread::sleep(std::time::Duration::from_millis(300));
    Ok(())
}

#[tauri::command]
fn export_stats_csv() -> Result<String, String> {
    let dir = data_dir()?;
    let stats = if let Ok(resp) = call_pipe(json!({ "type": "get_stats" })) {
        resp.get("summary")
            .cloned()
            .unwrap_or_else(|| read_offline_stats(&dir))
    } else {
        read_offline_stats(&dir)
    };

    let mut csv = String::from("date,focus_minutes,blocks\n");
    if let Some(days) = stats.get("days").and_then(|v| v.as_array()) {
        for day in days {
            let d = day.get("date").and_then(|v| v.as_str()).unwrap_or("");
            let m = day
                .get("focus_minutes")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let b = day.get("blocks").and_then(|v| v.as_u64()).unwrap_or(0);
            csv.push_str(&format!("{},{},{}\n", d, m, b));
        }
    }

    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out_path = dir.join("slotlock-stats.csv");
    fs::write(&out_path, csv).map_err(|e| e.to_string())?;
    Ok(out_path.display().to_string())
}

fn extract_exe_icon_data_url(exe_path: &str) -> Option<String> {
    let wide = to_wide_null(exe_path);
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || shfi.hIcon.0.is_null() {
            return None;
        }
        let data_url = hicon_to_bmp_data_url(shfi.hIcon);
        let _ = DestroyIcon(shfi.hIcon);
        data_url
    }
}

unsafe fn hicon_to_bmp_data_url(hicon: HICON) -> Option<String> {
    let mut info = ICONINFO::default();
    if GetIconInfo(hicon, &mut info).is_err() {
        return None;
    }

    let color_bmp: HBITMAP = info.hbmColor;
    let mask_bmp: HBITMAP = info.hbmMask;
    if color_bmp.0.is_null() {
        if !mask_bmp.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
        }
        return None;
    }

    const W: i32 = 32;
    const H: i32 = 32;
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: W,
        biHeight: -H, // top-down DIB
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    let hdc: HDC = CreateCompatibleDC(None);
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    let rows = GetDIBits(
        hdc,
        color_bmp,
        0,
        H as u32,
        Some(pixels.as_mut_ptr() as *mut core::ffi::c_void),
        &mut bmi,
        DIB_RGB_COLORS,
    );

    if !hdc.0.is_null() {
        let _ = DeleteDC(hdc);
    }
    let _ = DeleteObject(HGDIOBJ(color_bmp.0));
    if !mask_bmp.0.is_null() {
        let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
    }

    if rows == 0 {
        return None;
    }

    // Build 54-byte BMP (14-byte file header + 40-byte BITMAPINFOHEADER)
    let pixel_bytes = pixels.len() as u32;
    let file_size = 54 + pixel_bytes;
    let mut bmp = Vec::with_capacity(file_size as usize);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&54u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&W.to_le_bytes());
    bmp.extend_from_slice(&(-H).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&32u16.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&pixel_bytes.to_le_bytes());
    bmp.extend_from_slice(&[0u8; 16]);
    bmp.extend_from_slice(&pixels);

    Some(format!("data:image/bmp;base64,{}", base64_encode(&bmp)))
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            send_daemon_action,
            set_config,
            list_running_apps,
            list_open_windows,
            start_daemon,
            export_stats_csv,
            close_app,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SlotLock UI");
}
