use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, SYSTEMTIME};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
use windows::Win32::UI::Shell::{
    IShellLinkW, SHGetFileInfoW, ShellLink, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

const PIPE_NAME: &str = r"\\.\pipe\slotlock";
const UI_PIPE_NAME: &str = r"\\.\pipe\slotlock-ui";
const MAX_MSG_BYTES: usize = 2 * 1024 * 1024;
const CREATE_NO_WINDOW: u32 = 0x08000000;

static PICKER_ACTIVE: AtomicBool = AtomicBool::new(false);
static DAEMON_SPAWN_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
static ICON_DISK_INIT: OnceLock<()> = OnceLock::new();
static INSTALLED_SCAN_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static FLOW_TIMER_CREATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static INSTALLED_APPS_CACHE: OnceLock<Mutex<Option<Vec<UiInstalledApp>>>> = OnceLock::new();

const INSTALLED_APPS_CACHE_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstalledAppsDiskCache {
    #[serde(default)]
    cache_version: u32,
    cached_at_secs: u64,
    apps: Vec<UiInstalledApp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiRunningApp {
    pub exe_name: String,
    pub exe_path: String,
    pub window_count: usize,
    pub sample_title: String,
    #[serde(default)]
    pub icon_data_url: Option<String>,
    #[serde(default)]
    pub memory_mb: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiOpenWindow {
    pub hwnd: isize,
    pub exe_name: String,
    pub exe_path: String,
    pub title: String,
    #[serde(default)]
    pub icon_data_url: Option<String>,
    #[serde(default)]
    pub is_protected_devtool: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiInstalledApp {
    pub exe_name: String,
    pub display_name: String,
    pub exe_path: String,
    #[serde(default)]
    pub icon_data_url: Option<String>,
    #[serde(default)]
    pub is_protected_devtool: bool,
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

fn is_timer_mode() -> bool {
    std::env::args().any(|a| a == "--timer")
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
        "session": {
            "cooldown_minutes": 0,
            "active_profile": "focus",
            "autostart": false,
            "prompt_picker_on_start": true,
            "flow_minutes": 25,
            "break_minutes": 5,
            "daily_goal_minutes": 120,
            "schedules": []
        },
        "always_allowed": ["explorer.exe", "taskmgr.exe", "SystemSettings.exe", "slotlock.exe", "slotlock-ui.exe", "Docker Desktop.exe"],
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
        let clean = raw.trim_start_matches('\u{feff}');
        if let Ok(v) = serde_json::from_str::<Value>(clean) {
            return v;
        }
    }
    default_config_json()
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn decompose_utc(epoch_secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (epoch_secs / 86_400) as i64;
    let rem = (epoch_secs % 86_400) as u32;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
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
    (year, m as u32, d as u32, hour, min, sec)
}

fn decompose_local(epoch_secs: u64) -> (i32, u32, u32, u32) {
    let (y, m, d, h, min, s) = decompose_utc(epoch_secs);
    let utc_st = SYSTEMTIME {
        wYear: y.clamp(1601, 9999) as u16,
        wMonth: m as u16,
        wDayOfWeek: 0,
        wDay: d as u16,
        wHour: h as u16,
        wMinute: min as u16,
        wSecond: s as u16,
        wMilliseconds: 0,
    };
    let mut local_st = SYSTEMTIME::default();
    if unsafe { SystemTimeToTzSpecificLocalTime(None, &utc_st, &mut local_st) }.is_ok() {
        (
            local_st.wYear as i32,
            local_st.wMonth as u32,
            local_st.wDay as u32,
            local_st.wHour as u32,
        )
    } else {
        (y as i32, m, d, h)
    }
}

fn read_offline_period_stats(dir: &Path, granularity: &str, offset: i32) -> Value {
    let mut recs: Vec<Value> = Vec::new();
    let mut seen = HashSet::new();

    let primary = dir.join("history").join("focus_ledger.jsonl");
    let backup = dir.join("history").join("focus_ledger.backup.jsonl");
    let ledger_file = if primary.exists() { primary } else { backup };
    if let Ok(raw) = fs::read_to_string(ledger_file) {
        for line in raw.lines() {
            if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                if id.is_empty() || seen.insert(id) {
                    recs.push(v);
                }
            }
        }
    }

    // Also include legacy events.jsonl if not yet migrated
    if let Ok(raw) = fs::read_to_string(dir.join("events.jsonl")) {
        let mut open_start: Option<(u64, String)> = None;
        for (idx, line) in raw.lines().enumerate() {
            let Ok(ev) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            let kind = ev.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let ts = ev.get("ts").and_then(|v| v.as_u64()).unwrap_or(0);
            match kind {
                "session_start" => {
                    if open_start.is_none() {
                        open_start = Some((ts, ev.get("profile_id").and_then(|v| v.as_str()).unwrap_or("").to_string()));
                    }
                }
                "session_end" => {
                    if let Some((start, pid)) = open_start.take() {
                        let id = format!("legacy_flow_{}_{}", start, ts);
                        if seen.insert(id.clone()) {
                            let (ly, lm, ld, lh) = decompose_local(start);
                            let early = ev.get("early_exit").and_then(|v| v.as_bool()).unwrap_or(false);
                            recs.push(json!({
                                "id": id,
                                "kind": "flow",
                                "duration_secs": ts.saturating_sub(start),
                                "completed": !early,
                                "profile_id": pid,
                                "local_date": format!("{:04}-{:02}-{:02}", ly, lm, ld),
                                "local_hour": lh
                            }));
                        }
                    }
                }
                "block" => {
                    let id = format!("legacy_block_{}_{}", ts, idx);
                    if seen.insert(id.clone()) {
                        let (ly, lm, ld, lh) = decompose_local(ts);
                        recs.push(json!({
                            "id": id,
                            "kind": "block",
                            "app": ev.get("app").and_then(|v| v.as_str()).unwrap_or(""),
                            "local_date": format!("{:04}-{:02}-{:02}", ly, lm, ld),
                            "local_hour": lh
                        }));
                    }
                }
                _ => {}
            }
        }
    }

    let (now_y, now_m, now_d, now_h) = decompose_local(unix_now());
    let gran = match granularity {
        "day" | "week" | "month" | "year" => granularity,
        _ => "week",
    };

    let (label, mut buckets, keys): (String, Vec<Value>, Vec<String>) = match gran {
        "day" => {
            let (y, m, d) = shift_days(now_y, now_m, now_d, offset);
            let date_str = format!("{:04}-{:02}-{:02}", y, m, d);
            let is_today = y == now_y && m == now_m && d == now_d;
            let mut b = Vec::with_capacity(24);
            let mut k = Vec::with_capacity(24);
            for h in 0..24u32 {
                let lbl = if h % 3 == 0 {
                    match h {
                        0 => "12a".to_string(),
                        12 => "12p".to_string(),
                        1..=11 => format!("{}a", h),
                        _ => format!("{}p", h - 12),
                    }
                } else {
                    String::new()
                };
                b.push(json!({ "label": lbl, "sub_label": format!("{:02}:00", h), "focus_minutes": 0, "flows": 0, "is_current": is_today && h == now_h }));
                k.push(format!("{}#{:02}", date_str, h));
            }
            (format!("{} {}, {}", month_short(m), d, y), b, k)
        }
        "month" => {
            let (y, m) = shift_months(now_y, now_m, offset);
            let dim = days_in_month(y, m);
            let is_cur = y == now_y && m == now_m;
            let mut b = Vec::with_capacity(dim as usize);
            let mut k = Vec::with_capacity(dim as usize);
            for day in 1..=dim {
                let lbl = if day == 1 || day % 5 == 0 || day == dim { day.to_string() } else { String::new() };
                b.push(json!({ "label": lbl, "sub_label": format!("{} {}", month_short(m), day), "focus_minutes": 0, "flows": 0, "is_current": is_cur && day == now_d }));
                k.push(format!("{:04}-{:02}-{:02}", y, m, day));
            }
            (format!("{} {}", month_full(m), y), b, k)
        }
        "year" => {
            let y = now_y + offset;
            let shorts = ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"];
            let mut b = Vec::with_capacity(12);
            let mut k = Vec::with_capacity(12);
            for m in 1..=12u32 {
                b.push(json!({ "label": shorts[(m - 1) as usize], "sub_label": format!("{} {}", month_full(m), y), "focus_minutes": 0, "flows": 0, "is_current": y == now_y && m == now_m }));
                k.push(format!("{:04}-{:02}", y, m));
            }
            (y.to_string(), b, k)
        }
        _ => {
            let wd = weekday_mon0(now_y, now_m, now_d) as i32;
            let (my, mm, md) = shift_days(now_y, now_m, now_d, -wd + offset * 7);
            let (sy, sm, sd) = shift_days(my, mm, md, 6);
            let lbl = if my == sy && mm == sm {
                format!("{} {}–{}, {}", month_full(mm), md, sd, sy)
            } else {
                format!("{} {} – {} {}, {}", month_short(mm), md, month_short(sm), sd, sy)
            };
            let letters = ["M", "T", "W", "T", "F", "S", "S"];
            let today = format!("{:04}-{:02}-{:02}", now_y, now_m, now_d);
            let mut b = Vec::with_capacity(7);
            let mut k = Vec::with_capacity(7);
            for i in 0..7i32 {
                let (dy, dm, dd) = shift_days(my, mm, md, i);
                let key = format!("{:04}-{:02}-{:02}", dy, dm, dd);
                b.push(json!({ "label": letters[i as usize], "sub_label": format!("{} {}", month_short(dm), dd), "focus_minutes": 0, "flows": 0, "is_current": key == today }));
                k.push(key);
            }
            (lbl, b, k)
        }
    };

    let key_idx: HashMap<&str, usize> = keys.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();
    let mut b_secs = vec![0u64; buckets.len()];
    let mut b_flows = vec![0u64; buckets.len()];
    let mut all_time_secs = 0u64;
    let mut all_time_flows = 0u64;
    let mut flows_started = 0u64;
    let mut flows_completed = 0u64;
    let mut period_focus_secs = 0u64;
    let mut breaks_started = 0u64;
    let mut breaks_completed = 0u64;
    let mut period_break_secs = 0u64;
    let mut blocks_count = 0u64;
    let mut app_blocks: HashMap<String, u64> = HashMap::new();
    let mut secs_by_day: BTreeMap<i64, u64> = BTreeMap::new();

    for r in &recs {
        let kind = r.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let dur = r.get("duration_secs").and_then(|v| v.as_u64()).unwrap_or(0);
        let ld = r.get("local_date").and_then(|v| v.as_str()).unwrap_or("");
        if kind == "flow" {
            all_time_secs += dur;
            all_time_flows += 1;
            let mut parts = ld.split('-');
            if let (Some(ys), Some(ms), Some(ds), None) = (parts.next(), parts.next(), parts.next(), parts.next()) {
                if let (Ok(y), Ok(m), Ok(d)) = (ys.parse::<i32>(), ms.parse::<u32>(), ds.parse::<u32>()) {
                    if m >= 1 && m <= 12 && d >= 1 && d <= 31 {
                        *secs_by_day.entry(days_from_civil(y, m, d)).or_default() += dur;
                    }
                }
            }
        }
        let lh = r.get("local_hour").and_then(|v| v.as_u64()).unwrap_or(0);
        let lookup = match gran {
            "day" => format!("{}#{:02}", ld, lh),
            "year" => ld.get(0..7).unwrap_or("").to_string(),
            _ => ld.to_string(),
        };
        let Some(&idx) = key_idx.get(lookup.as_str()) else { continue; };
        match kind {
            "flow" => {
                flows_started += 1;
                if r.get("completed").and_then(|v| v.as_bool()).unwrap_or(false) {
                    flows_completed += 1;
                }
                period_focus_secs += dur;
                b_secs[idx] += dur;
                b_flows[idx] += 1;
            }
            "break" => {
                breaks_started += 1;
                if r.get("completed").and_then(|v| v.as_bool()).unwrap_or(false) {
                    breaks_completed += 1;
                }
                period_break_secs += dur;
            }
            "block" => {
                blocks_count += 1;
                if let Some(a) = r.get("app").and_then(|v| v.as_str()) {
                    if !a.is_empty() {
                        *app_blocks.entry(a.to_string()).or_default() += 1;
                    }
                }
            }
            _ => {}
        }
    }

    for i in 0..buckets.len() {
        buckets[i]["focus_minutes"] = json!(b_secs[i] / 60);
        buckets[i]["flows"] = json!(b_flows[i]);
    }
    let mut top: Vec<(String, u64)> = app_blocks.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top.truncate(10);

    let daily_goal_minutes = read_offline_config(dir)
        .get("session")
        .and_then(|s| s.get("daily_goal_minutes"))
        .and_then(|v| v.as_u64())
        .unwrap_or(120);
    let today_num = days_from_civil(now_y, now_m, now_d);
    let today_focus_minutes = secs_by_day.get(&today_num).copied().unwrap_or(0) / 60;
    let min_goal = daily_goal_minutes.max(1);
    let qualifying_days: Vec<i64> = secs_by_day
        .iter()
        .filter_map(|(&day, &secs)| ((secs / 60) >= min_goal).then_some(day))
        .collect();
    let mut longest_streak_days = 0u32;
    let mut run = 0u32;
    let mut prev_day: Option<i64> = None;
    for day in &qualifying_days {
        run = if prev_day == Some(*day - 1) { run + 1 } else { 1 };
        longest_streak_days = longest_streak_days.max(run);
        prev_day = Some(*day);
    }
    let qual_set: HashSet<i64> = qualifying_days.into_iter().collect();
    let mut cursor = if qual_set.contains(&today_num) { today_num } else { today_num - 1 };
    let mut current_streak_days = 0u32;
    while qual_set.contains(&cursor) {
        current_streak_days += 1;
        cursor -= 1;
    }

    json!({
        "granularity": gran,
        "offset": offset,
        "period_label": label,
        "flows_started": flows_started,
        "flows_completed": flows_completed,
        "focus_minutes": period_focus_secs / 60,
        "breaks_started": breaks_started,
        "breaks_completed": breaks_completed,
        "break_minutes": period_break_secs / 60,
        "blocks_count": blocks_count,
        "all_time_focus_minutes": all_time_secs / 60,
        "all_time_flows": all_time_flows,
        "daily_goal_minutes": daily_goal_minutes,
        "today_focus_minutes": today_focus_minutes,
        "current_streak_days": current_streak_days,
        "longest_streak_days": longest_streak_days,
        "buckets": buckets,
        "top_blocked_apps": top.into_iter().map(|(app, count)| json!({ "app": app, "count": count })).collect::<Vec<_>>()
    })
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0) { 29 } else { 28 },
        _ => 30,
    }
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let mut y = y as i64;
    let m = m as i64;
    let d = d as i64;
    y -= if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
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
    (year as i32, m as u32, d as u32)
}

fn shift_days(y: i32, m: u32, d: u32, delta: i32) -> (i32, u32, u32) {
    civil_from_days(days_from_civil(y, m, d) + (delta as i64))
}

fn shift_months(y: i32, m: u32, delta: i32) -> (i32, u32) {
    let total = y * 12 + ((m as i32) - 1) + delta;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
}

fn weekday_mon0(y: i32, m: u32, d: u32) -> u32 {
    ((days_from_civil(y, m, d) + 3).rem_euclid(7)) as u32
}

fn month_short(m: u32) -> &'static str {
    ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m as usize]
}

fn month_full(m: u32) -> &'static str {
    ["", "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][m as usize]
}

fn is_protected_devtool_client(exe_name: &str, exe_path: &str) -> bool {
    let lower_name = exe_name.trim().to_ascii_lowercase();
    let lower_path = exe_path.to_ascii_lowercase().replace('/', "\\");
    const EXES: &[&str] = &[
        "explorer.exe", "taskmgr.exe", "systemsettings.exe", "applicationframehost.exe",
        "searchhost.exe", "startmenuexperiencehost.exe", "shellhost.exe", "textinputhost.exe",
        "slotlock.exe", "slotlock-ui.exe", "msedgewebview2.exe", "docker desktop.exe",
        "raycast.exe", "powertoys.exe", "agy.exe", "cmd.exe", "powershell.exe", "pwsh.exe",
    ];
    EXES.contains(&lower_name.as_str())
        || lower_name.starts_with("com.docker.")
        || lower_name.starts_with("docker")
        || lower_name.starts_with("wsl")
        || lower_name.starts_with("powertoys.")
        || lower_path.contains("\\program files\\docker\\")
}

fn last_log_hint() -> Option<String> {
    let dir = data_dir().ok()?;
    let raw = fs::read_to_string(dir.join("slotlock.log")).ok()?;
    let line = raw.lines().rev().find(|l| l.contains("[ERROR]") || !l.trim().is_empty())?;
    Some(line.trim().to_string())
}

fn find_daemon_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(current) = std::env::current_exe() {
        if let Some(parent) = current.parent() {
            candidates.push(parent.join("slotlock.exe"));
        }
    }
    if let Some(base) = BaseDirs::new() {
        candidates.push(base.data_local_dir().join("Programs").join("SlotLock").join("slotlock.exe"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("Programs").join("SlotLock").join("slotlock.exe"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("daemon").join("target").join("release").join("slotlock.exe"));
        candidates.push(cwd.join("daemon").join("target").join("debug").join("slotlock.exe"));
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.join("daemon").join("target").join("release").join("slotlock.exe"));
            candidates.push(parent.join("daemon").join("target").join("debug").join("slotlock.exe"));
        }
    }
    candidates.into_iter().find(|p| p.exists())
}

fn spawn_daemon_if_needed() -> Result<bool, String> {
    let lock = DAEMON_SPAWN_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().map_err(|_| "daemon launcher lock poisoned".to_string())?;

    if call_pipe(json!({ "type": "get_state" })).is_ok() {
        return Ok(false);
    }

    let exe = find_daemon_exe().ok_or_else(|| {
        "slotlock.exe was not found next to SlotLock UI. Please reinstall SlotLock.".to_string()
    })?;

    let mut child = Command::new(&exe)
        .arg("--tray")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not start SlotLock service ({}): {}", exe.display(), e))?;

    for idx in 0..40 {
        let wait_ms = if idx < 12 { 40 } else { 100 };
        std::thread::sleep(std::time::Duration::from_millis(wait_ms));
        if call_pipe(json!({ "type": "get_state" })).is_ok() {
            return Ok(true);
        }
        if let Ok(Some(status)) = child.try_wait() {
            // Brief grace in case another instance won the mutex race and is binding the pipe now.
            std::thread::sleep(std::time::Duration::from_millis(120));
            if call_pipe(json!({ "type": "get_state" })).is_ok() {
                return Ok(true);
            }
            let hint = last_log_hint()
                .map(|h| format!(" — {}", h))
                .unwrap_or_default();
            return Err(format!(
                "SlotLock background service exited right after launch ({}){}",
                status, hint
            ));
        }
    }

    let hint = last_log_hint()
        .map(|h| format!(" ({})", h))
        .unwrap_or_default();
    Err(format!(
        "SlotLock background service did not respond in time{}",
        hint
    ))
}

#[tauri::command]
fn get_live_state() -> Option<Value> {
    call_pipe(json!({ "type": "get_state" })).ok()
}

#[tauri::command]
fn get_snapshot(include_stats: Option<bool>) -> Result<UiSnapshot, String> {
    let dir = data_dir()?;
    let dir_str = dir.display().to_string();
    let picker = PICKER_ACTIVE.load(Ordering::Relaxed);
    let want_stats = include_stats.unwrap_or(false);

    if let Ok(state_resp) = call_pipe(json!({ "type": "get_state" })) {
        let config_resp = call_pipe(json!({ "type": "get_config" }))?;
        let config = config_resp
            .get("config")
            .cloned()
            .unwrap_or_else(|| read_offline_config(&dir));
        let stats = if want_stats {
            call_pipe(json!({ "type": "query_stats", "granularity": "week", "offset": 0 }))
                .ok()
                .and_then(|resp| resp.get("summary").cloned())
                .unwrap_or_else(|| read_offline_period_stats(&dir, "week", 0))
        } else {
            Value::Null
        };
        return Ok(UiSnapshot {
            daemon_connected: true,
            picker_mode: picker,
            state: Some(state_resp),
            config,
            stats,
            data_dir: dir_str,
        });
    }

    let stats = if want_stats {
        read_offline_period_stats(&dir, "week", 0)
    } else {
        Value::Null
    };

    Ok(UiSnapshot {
        daemon_connected: false,
        picker_mode: picker,
        state: None,
        config: read_offline_config(&dir),
        stats,
        data_dir: dir_str,
    })
}

#[tauri::command]
fn query_stats(granularity: String, offset: i32) -> Result<Value, String> {
    if let Ok(resp) = call_pipe(json!({
        "type": "query_stats",
        "granularity": granularity,
        "offset": offset
    })) {
        if let Some(summary) = resp.get("summary") {
            return Ok(summary.clone());
        }
    }
    let dir = data_dir()?;
    Ok(read_offline_period_stats(&dir, &granularity, offset))
}

#[tauri::command]
fn send_daemon_action(action: Value) -> Result<Value, String> {
    if let Ok(resp) = call_pipe(action.clone()) {
        return Ok(resp);
    }
    let _ = spawn_daemon_if_needed();
    call_pipe(action)
}

fn parse_hhmm_minutes(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    let (hh, mm) = trimmed.split_once(':')?;
    if hh.len() != 2 || mm.len() != 2 {
        return None;
    }
    let h: u32 = hh.parse().ok()?;
    let m: u32 = mm.parse().ok()?;
    if h >= 24 || m >= 60 {
        return None;
    }
    Some(h * 60 + m)
}

fn validate_offline_config(cfg: &Value) -> Result<(), String> {
    let version = cfg.get("version").and_then(|v| v.as_u64()).unwrap_or(0);
    if version != 1 {
        return Err(format!("unsupported config version {} (expected 1)", version));
    }
    let session = cfg
        .get("session")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "missing session config".to_string())?;
    if session.get("cooldown_minutes").and_then(|v| v.as_u64()).unwrap_or(0) > 60 {
        return Err("cooldown_minutes exceeds maximum 60".to_string());
    }
    if session.get("daily_goal_minutes").and_then(|v| v.as_u64()).unwrap_or(120) > 720 {
        return Err("daily_goal_minutes exceeds maximum 720".to_string());
    }
    if cfg
        .get("enforcement")
        .and_then(|e| e.get("grace_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or(3000)
        > 60_000
    {
        return Err("grace_ms exceeds maximum 60000 ms".to_string());
    }

    let profiles = cfg
        .get("profiles")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "at least one profile must be configured".to_string())?;
    if profiles.is_empty() {
        return Err("at least one profile must be configured".to_string());
    }

    let active_profile = session
        .get("active_profile")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let mut profile_ids = HashSet::new();
    let mut raw_profile_ids = HashSet::new();

    for p in profiles {
        let pid = p.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
        let pname = p.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        if pid.is_empty() {
            return Err("profile id cannot be empty".to_string());
        }
        if pname.is_empty() {
            return Err(format!("profile '{}' name cannot be empty", pid));
        }
        if !profile_ids.insert(pid.to_ascii_lowercase()) {
            return Err(format!("duplicate profile id '{}'", pid));
        }
        raw_profile_ids.insert(pid.to_string());

        let slots = p
            .get("slots")
            .and_then(|v| v.as_array())
            .ok_or_else(|| format!("profile '{}' missing slots", pid))?;
        let mut seen_apps = HashSet::new();
        for s in slots {
            let sname = s.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            if sname.is_empty() {
                return Err(format!("slot name cannot be empty in profile '{}'", pid));
            }
            if s.get("max_windows").and_then(|v| v.as_u64()).unwrap_or(0) < 1 {
                return Err(format!("slot '{}' must have max_windows >= 1", sname));
            }
            let apps = s
                .get("apps")
                .and_then(|v| v.as_array())
                .ok_or_else(|| format!("slot '{}' missing apps", sname))?;
            if apps.is_empty() {
                return Err(format!("slot '{}' must list at least one app", sname));
            }
            for app in apps {
                let norm = app
                    .as_str()
                    .unwrap_or("")
                    .trim()
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if norm.is_empty() {
                    return Err(format!("empty app name in slot '{}'", sname));
                }
                if !seen_apps.insert(norm) {
                    return Err(format!(
                        "app '{}' appears in multiple slots of profile '{}'",
                        app.as_str().unwrap_or(""),
                        pid
                    ));
                }
            }
        }
    }

    if !raw_profile_ids.contains(active_profile) {
        return Err(format!(
            "active_profile '{}' does not match any configured profile",
            active_profile
        ));
    }

    if let Some(schedules) = session.get("schedules").and_then(|v| v.as_array()) {
        let mut sched_ids = HashSet::new();
        for sched in schedules {
            let sid = sched.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
            if sid.is_empty() || !sched_ids.insert(sid.to_ascii_lowercase()) {
                return Err("schedule id must be non-empty and unique".to_string());
            }
            let days = sched
                .get("days")
                .and_then(|v| v.as_array())
                .ok_or_else(|| format!("schedule '{}' must select at least one day", sid))?;
            if days.is_empty() || days.iter().any(|d| d.as_u64().unwrap_or(99) > 6) {
                return Err(format!("schedule '{}' has invalid weekday selection", sid));
            }
            let start_s = sched.get("start_time").and_then(|v| v.as_str()).unwrap_or("");
            let end_s = sched.get("end_time").and_then(|v| v.as_str()).unwrap_or("");
            let (Some(sm), Some(em)) = (parse_hhmm_minutes(start_s), parse_hhmm_minutes(end_s)) else {
                return Err(format!("schedule '{}' has invalid HH:MM times", sid));
            };
            if sm >= em {
                return Err(format!("schedule '{}' start_time must be before end_time", sid));
            }
            let spid = sched.get("profile_id").and_then(|v| v.as_str()).unwrap_or("");
            if !raw_profile_ids.contains(spid) {
                return Err(format!("schedule '{}' references unknown profile '{}'", sid, spid));
            }
        }
    }

    Ok(())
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

    validate_offline_config(&config)?;
    let dir = data_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("config.json");
    let tmp = dir.join("config.json.tmp");
    let pretty = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    fs::write(&tmp, format!("{}\n", pretty)).map_err(|e| e.to_string())?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(json!({
        "type": "result",
        "ok": true,
        "cooldown_started": false,
        "message": "Saved config.json (daemon offline; applies when daemon starts)"
    }))
}

fn collect_process_memory_mb() -> HashMap<String, u64> {
    let mut bytes_by_exe: HashMap<String, u64> = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return bytes_by_exe;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..len])
                    .trim()
                    .to_ascii_lowercase();
                if !exe.is_empty() && entry.th32ProcessID > 0 {
                    if let Ok(proc_h) =
                        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID)
                    {
                        let mut pmc = PROCESS_MEMORY_COUNTERS {
                            cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                            ..Default::default()
                        };
                        if K32GetProcessMemoryInfo(
                            proc_h,
                            &mut pmc,
                            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                        )
                        .as_bool()
                        {
                            *bytes_by_exe.entry(exe).or_default() += pmc.WorkingSetSize as u64;
                        }
                        let _ = CloseHandle(proc_h);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    bytes_by_exe
        .into_iter()
        .map(|(k, b)| (k, b / (1024 * 1024)))
        .collect()
}

#[tauri::command]
fn list_running_apps() -> Result<Vec<UiRunningApp>, String> {
    let resp = match call_pipe(json!({ "type": "list_running_apps" })) {
        Ok(r) => r,
        Err(_) => {
            let _ = spawn_daemon_if_needed();
            call_pipe(json!({ "type": "list_running_apps" }))?
        }
    };
    let Some(apps_val) = resp.get("apps") else {
        return Ok(Vec::new());
    };
    let mut apps: Vec<UiRunningApp> =
        serde_json::from_value(apps_val.clone()).map_err(|e| e.to_string())?;
    let mem_map = collect_process_memory_mb();
    for app in &mut apps {
        if !app.exe_path.is_empty() {
            app.icon_data_url = extract_exe_icon_data_url(&app.exe_path);
        }
        app.memory_mb = mem_map.get(&app.exe_name.trim().to_ascii_lowercase()).copied();
    }
    Ok(apps)
}

#[tauri::command]
fn list_open_windows() -> Result<Vec<UiOpenWindow>, String> {
    let resp = match call_pipe(json!({ "type": "list_open_windows" })) {
        Ok(r) => r,
        Err(_) => {
            let _ = spawn_daemon_if_needed();
            call_pipe(json!({ "type": "list_open_windows" }))?
        }
    };
    let Some(wins_val) = resp.get("windows") else {
        return Ok(Vec::new());
    };
    let mut windows: Vec<UiOpenWindow> =
        serde_json::from_value(wins_val.clone()).map_err(|e| e.to_string())?;
    let mut icon_cache: HashMap<String, Option<String>> = HashMap::new();
    for win in &mut windows {
        win.is_protected_devtool = is_protected_devtool_client(&win.exe_name, &win.exe_path);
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

fn expand_env_vars_simple(input: &str) -> String {
    let mut out = input.trim().trim_matches('"').to_string();
    for var in [
        "LOCALAPPDATA",
        "APPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "CommonProgramFiles",
        "CommonProgramFiles(x86)",
        "ProgramData",
        "SystemRoot",
        "windir",
        "USERPROFILE",
    ] {
        let token = format!("%{}%", var);
        if let Some(val) = std::env::var_os(var) {
            let val_str = val.to_string_lossy();
            // Case-insensitive replace
            let lower = out.to_ascii_lowercase();
            let lower_tok = token.to_ascii_lowercase();
            if let Some(pos) = lower.find(&lower_tok) {
                let mut rebuilt = String::with_capacity(out.len() + val_str.len());
                rebuilt.push_str(&out[..pos]);
                rebuilt.push_str(&val_str);
                rebuilt.push_str(&out[pos + token.len()..]);
                out = rebuilt;
            }
        }
    }
    out
}

fn is_noisy_picker_app(display_name: &str, exe_name: &str, exe_path: &str) -> bool {
    let lower_exe = exe_name.trim().to_ascii_lowercase();
    let lower_disp = display_name.trim().to_ascii_lowercase();
    let lower_path = exe_path.to_ascii_lowercase().replace('/', "\\");

    if !lower_exe.ends_with(".exe") {
        return true;
    }

    const SKIP_EXES: &[&str] = &[
        "slotlock.exe",
        "slotlock-ui.exe",
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "conhost.exe",
        "openconsole.exe",
        "rundll32.exe",
        "control.exe",
        "msiexec.exe",
        "cleanmgr.exe",
        "dfrgui.exe",
        "charmap.exe",
        "appverif.exe",
        "wizlink.exe",
        "amdbugreporttool.exe",
        "iediag.exe",
        "iediagcmd.exe",
        "msoadfsb.exe",
        "msoasb.exe",
        "msoxmled.exe",
        "sdxhelper.exe",
        "searchhost.exe",
        "startmenuexperiencehost.exe",
        "shellhost.exe",
        "textinputhost.exe",
        "applicationframehost.exe",
        "uninstall.exe",
        "unins000.exe",
        "setup.exe",
        "install.exe",
        "update.exe",
        "updater.exe",
        "squirrel.exe",
    ];
    if SKIP_EXES.contains(&lower_exe.as_str())
        || lower_exe.starts_with("unins")
        || lower_exe.starts_with("setup")
    {
        return true;
    }

    if lower_path.contains("\\windows\\system32\\")
        || lower_path.contains("\\windows\\syswow64\\")
        || lower_path.contains("\\windowsapps\\microsoft.vclibs")
        || lower_path.contains("\\windowsapps\\microsoft.ui.")
        || lower_path.contains("\\windowsapps\\microsoft.net")
        || lower_path.contains("videoextension")
        || lower_path.contains("imageextension")
        || lower_path.contains("appruntime")
    {
        return true;
    }

    const SKIP_LABEL_PARTS: &[&str] = &[
        "uninstall",
        "documentation",
        "readme",
        "help",
        "manual",
        "bug report",
        "application verifier",
        "command prompt",
        "developer powershell",
        "wizlink",
        "adobe offers",
    ];
    SKIP_LABEL_PARTS.iter().any(|p| lower_disp.contains(p))
}

fn collect_lnk_files_recursive(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_lnk_files_recursive(&p, depth + 1, out);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            out.push(p);
        }
    }
}

fn resolve_squirrel_target(target_path: &str, args: &str) -> String {
    let lower = target_path.to_ascii_lowercase();
    if !lower.ends_with("\\update.exe") {
        return target_path.to_string();
    }
    if let Some(pos) = args.to_ascii_lowercase().find("--processstart") {
        let rest = args[pos + "--processstart".len()..].trim();
        let exe_tok = rest
            .trim_start_matches(['=', ' '])
            .trim_matches('"')
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_matches('"');
        if exe_tok.to_ascii_lowercase().ends_with(".exe") {
            if let Some(base_dir) = Path::new(target_path).parent() {
                if let Ok(entries) = fs::read_dir(base_dir) {
                    for ent in entries.flatten() {
                        let p = ent.path();
                        if p.is_dir()
                            && p.file_name()
                                .map(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("app-"))
                                .unwrap_or(false)
                        {
                            let candidate = p.join(exe_tok);
                            if candidate.exists() {
                                return candidate.display().to_string();
                            }
                        }
                    }
                }
                let direct = base_dir.join(exe_tok);
                if direct.exists() {
                    return direct.display().to_string();
                }
            }
        }
    }
    target_path.to_string()
}

fn collect_lnk_files_shallow(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            out.push(p);
        }
    }
}

fn read_lnk_cstr(slice: &[u8]) -> Option<String> {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    let raw = &slice[..end];
    if raw.is_empty() || !raw.is_ascii() {
        return None;
    }
    Some(String::from_utf8_lossy(raw).into_owned())
}

fn read_lnk_wstr(slice: &[u8]) -> Option<String> {
    let mut u16s = Vec::new();
    for pair in slice.chunks_exact(2) {
        let ch = u16::from_le_bytes([pair[0], pair[1]]);
        if ch == 0 {
            break;
        }
        u16s.push(ch);
    }
    if u16s.is_empty() {
        return None;
    }
    Some(String::from_utf16_lossy(&u16s))
}

fn skip_or_read_lnk_string(data: &[u8], off: &mut usize, is_unicode: bool, capture: bool) -> Option<String> {
    if *off + 2 > data.len() {
        return None;
    }
    let count = u16::from_le_bytes([data[*off], data[*off + 1]]) as usize;
    *off += 2;
    let byte_len = count.saturating_mul(if is_unicode { 2 } else { 1 });
    if *off + byte_len > data.len() {
        *off = data.len();
        return None;
    }
    let slice = &data[*off..*off + byte_len];
    *off += byte_len;
    if !capture {
        return None;
    }
    if is_unicode {
        let u16s: Vec<u16> = slice
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Some(String::from_utf16_lossy(&u16s))
    } else if slice.is_ascii() {
        Some(String::from_utf8_lossy(slice).into_owned())
    } else {
        None
    }
}

fn combine_lnk_path(base: Option<String>, suffix: Option<String>) -> Option<String> {
    match (base, suffix) {
        (Some(b), Some(s)) if !b.is_empty() && !s.is_empty() => Some(format!(
            "{}\\{}",
            b.trim_end_matches(['\\', '/']),
            s.trim_start_matches(['\\', '/'])
        )),
        (Some(b), _) if !b.is_empty() => Some(b),
        (_, Some(s)) if !s.is_empty() => Some(s),
        _ => None,
    }
}

fn read_lnk_linkinfo_str(info_slice: &[u8], offset_pos: usize, unicode: bool) -> Option<String> {
    if info_slice.len() < offset_pos + 4 {
        return None;
    }
    let rel_off = u32::from_le_bytes(info_slice[offset_pos..offset_pos + 4].try_into().ok()?) as usize;
    if rel_off == 0 || rel_off >= info_slice.len() {
        return None;
    }
    if unicode {
        read_lnk_wstr(&info_slice[rel_off..])
    } else {
        read_lnk_cstr(&info_slice[rel_off..])
    }
}

fn try_parse_lnk_fast(path: &Path) -> Option<String> {
    let data = fs::read(path).ok()?;
    if data.len() < 76 {
        return None;
    }
    let hdr_size = u32::from_le_bytes(data[0..4].try_into().ok()?);
    if hdr_size != 76 {
        return None;
    }
    let flags = u32::from_le_bytes(data[20..24].try_into().ok()?);
    let has_id_list = (flags & 0x01) != 0;
    let has_link_info = (flags & 0x02) != 0;
    let has_name = (flags & 0x04) != 0;
    let has_rel = (flags & 0x08) != 0;
    let has_work = (flags & 0x10) != 0;
    let has_args = (flags & 0x20) != 0;
    let is_unicode = (flags & 0x80) != 0;

    if !has_link_info {
        return None;
    }

    let mut off = 76usize;
    if has_id_list {
        if off + 2 > data.len() {
            return None;
        }
        let id_len = u16::from_le_bytes([data[off], data[off + 1]]) as usize;
        off += 2 + id_len;
    }

    if off + 28 > data.len() {
        return None;
    }
    let info_size = u32::from_le_bytes(data[off..off + 4].try_into().ok()?) as usize;
    if info_size < 28 || off + info_size > data.len() {
        return None;
    }
    let info_hdr_size = u32::from_le_bytes(data[off + 4..off + 8].try_into().ok()?) as usize;
    let info_flags = u32::from_le_bytes(data[off + 8..off + 12].try_into().ok()?);
    if (info_flags & 0x01) == 0 {
        return None;
    }
    let info_slice = &data[off..off + info_size];
    let mut raw_target: Option<String> = None;
    if info_hdr_size >= 36 && info_slice.len() >= 36 {
        let uni_base = read_lnk_linkinfo_str(info_slice, 28, true);
        let uni_suffix = read_lnk_linkinfo_str(info_slice, 32, true);
        raw_target = combine_lnk_path(uni_base, uni_suffix);
    }
    if raw_target.is_none() {
        let ansi_base = read_lnk_linkinfo_str(info_slice, 16, false);
        let ansi_suffix = read_lnk_linkinfo_str(info_slice, 24, false);
        raw_target = combine_lnk_path(ansi_base, ansi_suffix);
    }
    let raw_target = raw_target?;
    let expanded = expand_env_vars_simple(&raw_target);
    off += info_size;

    let final_target = if expanded.to_ascii_lowercase().ends_with("\\update.exe") && has_args {
        if has_name {
            skip_or_read_lnk_string(&data, &mut off, is_unicode, false);
        }
        if has_rel {
            skip_or_read_lnk_string(&data, &mut off, is_unicode, false);
        }
        if has_work {
            skip_or_read_lnk_string(&data, &mut off, is_unicode, false);
        }
        let args = skip_or_read_lnk_string(&data, &mut off, is_unicode, true).unwrap_or_default();
        resolve_squirrel_target(&expanded, &args)
    } else {
        expanded
    };

    if Path::new(&final_target).is_file() {
        Some(final_target)
    } else {
        None
    }
}

fn scan_shortcut_apps(map: &mut HashMap<String, (String, String)>) {
    let mut start_menu_dirs = Vec::new();
    if let Some(pd) = std::env::var_os("ProgramData") {
        start_menu_dirs.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(base) = BaseDirs::new() {
        start_menu_dirs.push(base.config_dir().join(r"Microsoft\Windows\Start Menu\Programs"));
    }

    let mut lnks = Vec::new();
    for d in start_menu_dirs {
        collect_lnk_files_recursive(&d, 0, &mut lnks);
    }
    // Check User & Public Desktop top-level only (avoid slow deep Desktop / OneDrive recursion).
    if let Some(desk) = directories::UserDirs::new().and_then(|u| u.desktop_dir().map(Path::to_path_buf)) {
        collect_lnk_files_shallow(&desk, &mut lnks);
    }
    if let Some(pub_dir) = std::env::var_os("PUBLIC") {
        collect_lnk_files_shallow(&PathBuf::from(pub_dir).join("Desktop"), &mut lnks);
    }
    if lnks.is_empty() {
        return;
    }

    let mut com_fallback = Vec::new();
    let mut resolved = Vec::with_capacity(lnks.len());
    for lnk_path in lnks {
        if let Some(target) = try_parse_lnk_fast(&lnk_path) {
            if let Some(stem) = lnk_path.file_stem() {
                resolved.push((stem.to_string_lossy().into_owned(), target));
            }
        } else {
            com_fallback.push(lnk_path);
        }
    }

    if !com_fallback.is_empty() {
        let com_resolved: Vec<(String, String)> = std::thread::spawn(move || {
            let mut results = Vec::new();
            unsafe {
                let co_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
                if let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) {
                    if let Ok(persist) = link.cast::<IPersistFile>() {
                        let mut path_buf = vec![0u16; 512];
                        let mut arg_buf = vec![0u16; 512];
                        for lnk_path in com_fallback {
                            let wide = to_wide_null(&lnk_path.display().to_string());
                            if persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).is_err() {
                                continue;
                            }
                            path_buf.fill(0);
                            let mut raw_len = 0usize;
                            if link
                                .GetPath(&mut path_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                                .is_ok()
                            {
                                raw_len = path_buf.iter().position(|&c| c == 0).unwrap_or(0);
                            }
                            if raw_len == 0 {
                                path_buf.fill(0);
                                if link
                                    .GetPath(&mut path_buf, std::ptr::null_mut(), 0)
                                    .is_ok()
                                {
                                    raw_len = path_buf.iter().position(|&c| c == 0).unwrap_or(0);
                                }
                            }
                            if raw_len == 0 {
                                continue;
                            }
                            let raw_target = String::from_utf16_lossy(&path_buf[..raw_len]);
                            let expanded = expand_env_vars_simple(&raw_target);

                            arg_buf.fill(0);
                            let _ = link.GetArguments(&mut arg_buf);
                            let arg_len = arg_buf.iter().position(|&c| c == 0).unwrap_or(0);
                            let args = String::from_utf16_lossy(&arg_buf[..arg_len]);
                            let final_target = resolve_squirrel_target(&expanded, &args);

                            if let Some(stem) = lnk_path.file_stem() {
                                results.push((stem.to_string_lossy().into_owned(), final_target));
                            }
                        }
                    }
                }
                if co_ok {
                    CoUninitialize();
                }
            }
            results
        })
        .join()
        .unwrap_or_default();
        resolved.extend(com_resolved);
    }

    for (display_name, exe_path) in resolved {
        if !Path::new(&exe_path).exists() {
            continue;
        }
        let exe_name = Path::new(&exe_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_noisy_picker_app(&display_name, &exe_name, &exe_path) {
            continue;
        }
        let key = exe_name.to_ascii_lowercase();
        map.entry(key).or_insert((display_name, exe_path));
    }
}

fn read_reg_string_value(hkey: HKEY, value_name: Option<&str>) -> Option<String> {
    let wide_val = value_name.map(to_wide_null);
    let ptr = wide_val
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let mut val_type = REG_VALUE_TYPE(0);
    let mut byte_len = 0u32;
    unsafe {
        if RegQueryValueExW(hkey, ptr, None, Some(&mut val_type), None, Some(&mut byte_len)).is_err()
            || byte_len < 2
        {
            return None;
        }
        if val_type != REG_SZ && val_type != REG_EXPAND_SZ {
            return None;
        }
        let mut buf = vec![0u8; byte_len as usize];
        if RegQueryValueExW(
            hkey,
            ptr,
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
        .is_err()
        {
            return None;
        }
        let u16_slice = std::slice::from_raw_parts(buf.as_ptr() as *const u16, (byte_len as usize) / 2);
        let end = u16_slice.iter().position(|&c| c == 0).unwrap_or(u16_slice.len());
        Some(String::from_utf16_lossy(&u16_slice[..end]))
    }
}

fn scan_reg_app_paths(root: HKEY, map: &mut HashMap<String, (String, String)>) {
    let sub = to_wide_null(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths");
    unsafe {
        let mut parent = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut parent).is_err() {
            return;
        }
        let mut idx = 0u32;
        let mut name_buf = vec![0u16; 260];
        loop {
            let mut len = name_buf.len() as u32;
            if RegEnumKeyExW(
                parent,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            idx += 1;
            let key_name = String::from_utf16_lossy(&name_buf[..len as usize]);
            let wide_sub = to_wide_null(&key_name);
            let mut sub_hkey = HKEY::default();
            if RegOpenKeyExW(parent, PCWSTR(wide_sub.as_ptr()), Some(0), KEY_READ, &mut sub_hkey).is_ok() {
                if let Some(raw_path) = read_reg_string_value(sub_hkey, None) {
                    let exe_path = expand_env_vars_simple(&raw_path);
                    if Path::new(&exe_path).exists() {
                        let exe_name = Path::new(&exe_path)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| key_name.clone());
                        let display = exe_name
                            .strip_suffix(".exe")
                            .or_else(|| exe_name.strip_suffix(".EXE"))
                            .unwrap_or(&exe_name)
                            .to_string();
                        if !is_noisy_picker_app(&display, &exe_name, &exe_path) {
                            map.entry(exe_name.to_ascii_lowercase())
                                .or_insert((display, exe_path));
                        }
                    }
                }
                let _ = RegCloseKey(sub_hkey);
            }
        }
        let _ = RegCloseKey(parent);
    }
}

fn friendly_uwp_name(raw_display: &str, pkg_id: &str, exe_name: &str) -> String {
    let trimmed = raw_display.trim();
    if !trimmed.is_empty() && !trimmed.starts_with("ms-resource:") {
        return trimmed.to_string();
    }
    let stem = exe_name
        .strip_suffix(".exe")
        .or_else(|| exe_name.strip_suffix(".EXE"))
        .unwrap_or(exe_name)
        .replace(".Root", "")
        .replace(".Desktop", "");
    if stem.len() >= 3 {
        return stem;
    }
    pkg_id.split('_').next().unwrap_or(pkg_id).to_string()
}

fn is_skippable_store_pkg_id(pkg_id: &str) -> bool {
    let lower = pkg_id.to_ascii_lowercase();
    if lower.contains("_neutral_") {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "microsoft.vclibs",
        "microsoft.net.",
        "microsoft.ui.",
        "microsoft.directx",
        "microsoft.winappruntime",
        "microsoft.windowsappruntime",
        "microsoft.advertising",
        "microsoft.services.",
        "microsoft.languageexperiencepack",
        "microsoft.heifimageextension",
        "microsoft.hevcvideoextension",
        "microsoft.vp9videoextensions",
        "microsoft.webmediaextensions",
        "microsoft.webpimageextension",
        "microsoft.av1videoextension",
        "microsoft.rawimageextension",
        "microsoft.mpeg2videoextension",
        "microsoftwindows.client.",
        "microsoft.windows.cloudexperiencehost",
        "microsoft.windows.contentdeliverymanager",
        "microsoft.windows.parentalcontrols",
        "microsoft.windows.peopleexperiencehost",
        "microsoft.windows.shellexperiencehost",
        "microsoft.windows.startmenuexperiencehost",
        "microsoft.windows.search",
        "microsoft.xboxgamecallableui",
        "microsoft.asynctextservice",
        "microsoft.creddialoghost",
        "microsoft.ecapp",
        "microsoft.lockapp",
        "microsoft.win32webviewhost",
        "microsoft.bioenrollment",
        "microsoft.aad.",
        "microsoft.accountscontrol",
        "microsoft.windows.oobe",
        "microsoft.windows.sechealthui",
        "ncsiuwpapp",
        "windows.cbspreview",
        "windows.printdialog",
    ];
    PREFIXES.iter().any(|p| lower.starts_with(p))
}

fn scan_store_packages(map: &mut HashMap<String, (String, String)>) {
    let sub = to_wide_null(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
    );
    unsafe {
        let mut parent = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            Some(0),
            KEY_READ,
            &mut parent,
        )
        .is_err()
        {
            return;
        }
        let mut idx = 0u32;
        let mut name_buf = vec![0u16; 512];
        loop {
            let mut len = name_buf.len() as u32;
            if RegEnumKeyExW(
                parent,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            idx += 1;
            let pkg_id = String::from_utf16_lossy(&name_buf[..len as usize]);
            if is_skippable_store_pkg_id(&pkg_id) {
                continue;
            }
            let wide_sub = to_wide_null(&pkg_id);
            let mut sub_hkey = HKEY::default();
            if RegOpenKeyExW(parent, PCWSTR(wide_sub.as_ptr()), Some(0), KEY_READ, &mut sub_hkey).is_ok() {
                if let Some(pkg_root) = read_reg_string_value(sub_hkey, Some("PackageRootFolder")) {
                    let manifest_path = Path::new(&pkg_root).join("AppxManifest.xml");
                    if let Ok(xml) = fs::read_to_string(&manifest_path) {
                        if let Some(pos) = xml.find("Executable=\"") {
                            let rest = &xml[pos + "Executable=\"".len()..];
                            if let Some(end) = rest.find('"') {
                                let exec_rel = rest[..end].trim();
                                let exe_path_buf = Path::new(&pkg_root).join(exec_rel);
                                let exe_path = exe_path_buf.display().to_string();
                                let exe_name = exe_path_buf
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                let raw_disp = xml
                                    .find("<DisplayName>")
                                    .and_then(|s| {
                                        let r = &xml[s + "<DisplayName>".len()..];
                                        r.find("</DisplayName>").map(|e| &r[..e])
                                    })
                                    .unwrap_or("");
                                let disp = friendly_uwp_name(raw_disp, &pkg_id, &exe_name);
                                if !is_noisy_picker_app(&disp, &exe_name, &exe_path) {
                                    map.entry(exe_name.to_ascii_lowercase())
                                        .or_insert((disp, exe_path));
                                }
                            }
                        }
                    }
                }
                let _ = RegCloseKey(sub_hkey);
            }
        }
        let _ = RegCloseKey(parent);
    }
}

fn attach_cached_icons(items: &mut [UiInstalledApp]) {
    ensure_icon_disk_cache_loaded();
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        for item in items.iter_mut() {
            if item.icon_data_url.is_none() {
                let key = item.exe_path.trim().to_ascii_lowercase();
                if let Some(Some(url)) = guard.get(&key) {
                    item.icon_data_url = Some(url.clone());
                }
            }
        }
    }
}

fn installed_apps_cache_path() -> Option<PathBuf> {
    data_dir().ok().map(|d| d.join("installed_apps_cache.json"))
}

fn load_installed_apps_disk_cache() -> Option<InstalledAppsDiskCache> {
    let path = installed_apps_cache_path()?;
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<InstalledAppsDiskCache>(&raw).ok()
}

fn save_installed_apps_disk_cache(apps: &[UiInstalledApp]) {
    let Some(path) = installed_apps_cache_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let metadata_only: Vec<UiInstalledApp> = apps
        .iter()
        .map(|a| UiInstalledApp {
            exe_name: a.exe_name.clone(),
            display_name: a.display_name.clone(),
            exe_path: a.exe_path.clone(),
            icon_data_url: None,
            is_protected_devtool: a.is_protected_devtool,
        })
        .collect();
    let payload = InstalledAppsDiskCache {
        cache_version: INSTALLED_APPS_CACHE_VERSION,
        cached_at_secs: unix_now(),
        apps: metadata_only,
    };
    if let Ok(json) = serde_json::to_string(&payload) {
        let _ = fs::write(path, json);
    }
}

fn discover_installed_apps_fast() -> Vec<UiInstalledApp> {
    let mut discovered: HashMap<String, (String, String)> = HashMap::new();
    scan_shortcut_apps(&mut discovered);
    scan_store_packages(&mut discovered);
    scan_reg_app_paths(HKEY_CURRENT_USER, &mut discovered);
    scan_reg_app_paths(HKEY_LOCAL_MACHINE, &mut discovered);

    let mut items: Vec<UiInstalledApp> = discovered
        .into_values()
        .map(|(display_name, exe_path)| {
            let exe_name = Path::new(&exe_path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| display_name.clone());
            let protected = is_protected_devtool_client(&exe_name, &exe_path);
            UiInstalledApp {
                exe_name,
                display_name,
                exe_path,
                icon_data_url: None,
                is_protected_devtool: protected,
            }
        })
        .collect();

    items.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
    });
    save_installed_apps_disk_cache(&items);
    attach_cached_icons(&mut items);
    items
}

#[tauri::command]
fn list_installed_apps(force_refresh: Option<bool>) -> Vec<UiInstalledApp> {
    let force = force_refresh.unwrap_or(false);
    let cache = INSTALLED_APPS_CACHE.get_or_init(|| Mutex::new(None));
    if !force {
        if let Ok(guard) = cache.lock() {
            if let Some(cached) = guard.as_ref() {
                let mut cloned = cached.clone();
                attach_cached_icons(&mut cloned);
                return cloned;
            }
        }
    }

    let scan_lock = INSTALLED_SCAN_LOCK.get_or_init(|| Mutex::new(()));
    let _scan_guard = scan_lock.lock().ok();

    if !force {
        if let Ok(guard) = cache.lock() {
            if let Some(cached) = guard.as_ref() {
                let mut cloned = cached.clone();
                attach_cached_icons(&mut cloned);
                return cloned;
            }
        }
        if let Some(disk) = load_installed_apps_disk_cache() {
            let age = unix_now().saturating_sub(disk.cached_at_secs);
            if disk.cache_version == INSTALLED_APPS_CACHE_VERSION && !disk.apps.is_empty() && age < 86_400 {
                let mut items = disk.apps;
                attach_cached_icons(&mut items);
                if let Ok(mut guard) = cache.lock() {
                    *guard = Some(items.clone());
                }
                if age > 300 {
                    std::thread::Builder::new()
                        .name("slotlock-apps-refresh".to_string())
                        .spawn(|| {
                            let _guard = INSTALLED_SCAN_LOCK
                                .get_or_init(|| Mutex::new(()))
                                .lock()
                                .ok();
                            let fresh = discover_installed_apps_fast();
                            let cache = INSTALLED_APPS_CACHE.get_or_init(|| Mutex::new(None));
                            if let Ok(mut guard) = cache.lock() {
                                *guard = Some(fresh);
                            }
                        })
                        .ok();
                }
                return items;
            }
        }
    }

    let items = discover_installed_apps_fast();
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(items.clone());
    }
    items
}

#[tauri::command]
fn start_daemon() -> Result<(), String> {
    let _ = spawn_daemon_if_needed()?;
    Ok(())
}

#[tauri::command]
fn export_stats_csv() -> Result<String, String> {
    if let Ok(resp) = call_pipe(json!({ "type": "export_backup" })) {
        if let Some(csv) = resp.get("csv_path").and_then(|v| v.as_str()) {
            return Ok(csv.to_string());
        }
    }
    let dir = data_dir()?;
    let stats = read_offline_period_stats(&dir, "year", 0);
    let mut csv = String::from("bucket,focus_minutes,flows\n");
    if let Some(buckets) = stats.get("buckets").and_then(|v| v.as_array()) {
        for b in buckets {
            let lbl = b.get("sub_label").and_then(|v| v.as_str()).unwrap_or("");
            let m = b.get("focus_minutes").and_then(|v| v.as_u64()).unwrap_or(0);
            let f = b.get("flows").and_then(|v| v.as_u64()).unwrap_or(0);
            csv.push_str(&format!("{},{},{}\n", lbl, m, f));
        }
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out_path = dir.join("slotlock-stats.csv");
    fs::write(&out_path, csv).map_err(|e| e.to_string())?;
    Ok(out_path.display().to_string())
}

#[tauri::command]
fn export_history_backup() -> Result<Value, String> {
    if let Ok(resp) = call_pipe(json!({ "type": "export_backup" })) {
        return Ok(resp);
    }
    let csv = export_stats_csv()?;
    Ok(json!({ "csv_path": csv, "json_path": "" }))
}

fn ensure_flow_timer_window(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(win) = app.get_webview_window("flow-timer") {
        return Some(win);
    }
    let lock = FLOW_TIMER_CREATE_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().ok();
    if let Some(win) = app.get_webview_window("flow-timer") {
        return Some(win);
    }
    WebviewWindowBuilder::new(
        app,
        "flow-timer",
        WebviewUrl::App("index.html?window=timer".into()),
    )
    .title("SlotLock Flow")
    .inner_size(288.0, 204.0)
    .min_inner_size(210.0, 152.0)
    .max_inner_size(640.0, 480.0)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .resizable(true)
    .skip_taskbar(true)
    .visible(false)
    .shadow(false)
    .build()
    .ok()
}

#[tauri::command]
async fn show_flow_timer(app: tauri::AppHandle, hide_main: bool) -> Result<(), String> {
    PICKER_ACTIVE.store(false, Ordering::Relaxed);
    let app_build = app.clone();
    let timer_win = tauri::async_runtime::spawn_blocking(move || ensure_flow_timer_window(&app_build))
        .await
        .map_err(|e| e.to_string())?;
    if let Some(win) = timer_win {
        let _ = win.show();
        let _ = win.set_always_on_top(true);
        let _ = win.set_focus();
    }
    if hide_main {
        if let Some(main_win) = app.get_webview_window("main") {
            let _ = main_win.hide();
        }
    }
    Ok(())
}

#[tauri::command]
fn hide_flow_timer(app: tauri::AppHandle) {
    if let Some(timer_win) = app.get_webview_window("flow-timer") {
        let _ = timer_win.hide();
    }
    let main_visible = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    if !main_visible {
        app.exit(0);
    }
}

#[tauri::command]
fn show_main_window(app: tauri::AppHandle, tab: Option<String>) {
    PICKER_ACTIVE.store(false, Ordering::Relaxed);
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }
    let _ = app.emit("exit-picker-mode", ());
    if let Some(t) = tab {
        let _ = app.emit("navigate-tab", t);
    }
}

#[tauri::command]
fn close_app(app: tauri::AppHandle) {
    app.exit(0);
}

fn try_extract_uwp_logo_data_url(exe_path: &str) -> Option<String> {
    let lower = exe_path.to_ascii_lowercase();
    if !lower.contains("windowsapps") {
        return None;
    }
    let mut dir = Path::new(exe_path).parent();
    let mut pkg_root = None;
    for _ in 0..4 {
        let Some(d) = dir else { break };
        if d.join("AppxManifest.xml").exists() {
            pkg_root = Some(d.to_path_buf());
            break;
        }
        dir = d.parent();
    }
    let root = pkg_root?;
    let manifest = fs::read_to_string(root.join("AppxManifest.xml")).ok()?;

    let mut rel_candidates = Vec::new();
    for key in ["Square44x44Logo=\"", "Square150x150Logo=\"", "<Logo>"] {
        if let Some(pos) = manifest.find(key) {
            let rest = &manifest[pos + key.len()..];
            let end_char = if key.starts_with('<') { '<' } else { '"' };
            if let Some(end) = rest.find(end_char) {
                let raw_rel = rest[..end].trim();
                if !raw_rel.is_empty() {
                    rel_candidates.push(raw_rel.replace('\\', "/"));
                }
            }
        }
    }

    const SUFFIXES: &[&str] = &[
        ".targetsize-48_altform-unplated.png",
        ".targetsize-48.png",
        ".targetsize-32_altform-unplated.png",
        ".targetsize-32.png",
        ".scale-200.png",
        ".scale-150.png",
        ".scale-125.png",
        ".scale-100.png",
        ".png",
    ];

    for rel in rel_candidates {
        if rel.contains("..") {
            continue;
        }
        let stem = rel.strip_suffix(".png").unwrap_or(&rel);
        for suffix in SUFFIXES {
            let candidate = root.join(format!("{}{}", stem, suffix).replace('/', "\\"));
            if candidate.exists() {
                if let Ok(bytes) = fs::read(&candidate) {
                    return Some(format!("data:image/png;base64,{}", base64_encode(&bytes)));
                }
            }
        }
    }
    None
}

fn app_icons_cache_path() -> Option<PathBuf> {
    data_dir().ok().map(|d| d.join("app_icons_cache.json"))
}

fn ensure_icon_disk_cache_loaded() {
    ICON_DISK_INIT.get_or_init(|| {
        let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let Some(path) = app_icons_cache_path() else {
            return;
        };
        let Ok(raw) = fs::read_to_string(path) else {
            return;
        };
        let Ok(disk_map) = serde_json::from_str::<HashMap<String, String>>(&raw) else {
            return;
        };
        if let Ok(mut guard) = cache.lock() {
            for (k, v) in disk_map.into_iter().take(1024) {
                guard.entry(k).or_insert(Some(v));
            }
        }
    });
}

fn persist_icon_disk_cache() {
    let Some(path) = app_icons_cache_path() else {
        return;
    };
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let snapshot: HashMap<String, String> = {
        let Ok(guard) = cache.lock() else {
            return;
        };
        guard
            .iter()
            .filter_map(|(k, v)| v.as_ref().map(|url| (k.clone(), url.clone())))
            .collect()
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(&snapshot) {
        let _ = fs::write(path, json);
    }
}

fn extract_exe_icon_uncached(exe_path: &str) -> Option<String> {
    try_extract_uwp_logo_data_url(exe_path).or_else(|| {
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
            let data_url = hicon_to_png_data_url(shfi.hIcon);
            let _ = DestroyIcon(shfi.hIcon);
            data_url
        }
    })
}

fn extract_exe_icon_data_url(exe_path: &str) -> Option<String> {
    let key = exe_path.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    ensure_icon_disk_cache_loaded();
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(cached) = guard.get(&key) {
            return cached.clone();
        }
    }

    let extracted = extract_exe_icon_uncached(exe_path);

    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 1024 {
            guard.clear();
        }
        guard.insert(key, extracted.clone());
    }
    extracted
}

#[tauri::command]
fn get_app_icons(paths: Vec<String>) -> HashMap<String, String> {
    ensure_icon_disk_cache_loaded();
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut out = HashMap::new();
    let mut missing: Vec<String> = Vec::new();
    let mut seen_norm: HashSet<String> = HashSet::new();

    {
        let Ok(guard) = cache.lock() else {
            return out;
        };
        for path in &paths {
            let trimmed = path.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_ascii_lowercase();
            if let Some(cached_opt) = guard.get(&key) {
                if let Some(url) = cached_opt {
                    out.insert(path.clone(), url.clone());
                }
            } else if seen_norm.insert(key) {
                missing.push(path.clone());
            }
        }
    }

    if missing.is_empty() {
        return out;
    }

    let worker_count = missing.len().clamp(1, 4);
    let chunk_size = missing.len().div_ceil(worker_count);
    let mut newly_extracted: Vec<(String, Option<String>)> = Vec::with_capacity(missing.len());
    let results_lock = Mutex::new(&mut newly_extracted);

    std::thread::scope(|s| {
        for chunk in missing.chunks(chunk_size) {
            let lock_ref = &results_lock;
            s.spawn(move || {
                let co_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
                let mut local = Vec::with_capacity(chunk.len());
                for p in chunk {
                    let url = extract_exe_icon_uncached(p);
                    local.push((p.clone(), url));
                }
                if co_ok {
                    unsafe {
                        CoUninitialize();
                    }
                }
                if let Ok(mut target) = lock_ref.lock() {
                    target.extend(local);
                }
            });
        }
    });

    let mut any_new_icon = false;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() + newly_extracted.len() >= 1024 {
            guard.clear();
        }
        for (path, url_opt) in newly_extracted {
            let key = path.trim().to_ascii_lowercase();
            if let Some(url) = url_opt {
                out.insert(path, url.clone());
                guard.insert(key, Some(url));
                any_new_icon = true;
            } else {
                guard.insert(key, None);
            }
        }
    }

    if any_new_icon {
        persist_icon_disk_cache();
    }
    out
}

unsafe fn hicon_to_png_data_url(hicon: HICON) -> Option<String> {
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
        biHeight: -H,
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

    let mut mask_pixels = vec![0u8; (W * H * 4) as usize];
    let mask_rows = if !mask_bmp.0.is_null() {
        GetDIBits(
            hdc,
            mask_bmp,
            0,
            H as u32,
            Some(mask_pixels.as_mut_ptr() as *mut core::ffi::c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    } else {
        0
    };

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

    let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
    let mut rgba = Vec::with_capacity(pixels.len());
    for i in (0..pixels.len()).step_by(4) {
        let b = pixels[i];
        let g = pixels[i + 1];
        let r = pixels[i + 2];
        let a = if has_alpha {
            pixels[i + 3]
        } else if mask_rows > 0 {
            if mask_pixels[i] == 0 { 255 } else { 0 }
        } else {
            255
        };
        rgba.push(r);
        rgba.push(g);
        rgba.push(b);
        rgba.push(a);
    }

    let png = encode_rgba_png(W as u32, H as u32, &rgba);
    Some(format!("data:image/png;base64,{}", base64_encode(&png)))
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let stride = (width as usize) * 4;
    let mut raw = Vec::with_capacity((stride + 1) * (height as usize));
    for y in 0..(height as usize) {
        raw.push(0); // filter type 0 (None)
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }

    // Wrap raw scanlines in valid stored zlib stream (CM=8/CINFO=7, FCHECK=0x01 => 0x78 0x01)
    let mut zlib = Vec::with_capacity(raw.len() + 32);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut pos = 0usize;
    while pos < raw.len() {
        let remaining = raw.len() - pos;
        let len = remaining.min(65535);
        let is_last = pos + len == raw.len();
        zlib.push(if is_last { 1 } else { 0 });
        zlib.extend_from_slice(&(len as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(len as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + len]);
        pos += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    png_chunk(&mut png, b"IHDR", &ihdr);
    png_chunk(&mut png, b"IDAT", &zlib);
    png_chunk(&mut png, b"IEND", &[]);
    png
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

fn try_forward_to_existing_ui(mode: &str) -> bool {
    let wide = to_wide_null(UI_PIPE_NAME);
    let Ok(handle) = (unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }) else {
        return false;
    };

    let msg = format!("{}\n", json!({ "mode": mode }));
    let bytes = msg.as_bytes();
    let mut written = 0u32;
    let ok = unsafe { WriteFile(handle, Some(bytes), Some(&mut written), None).is_ok() };
    unsafe {
        let _ = FlushFileBuffers(handle);
        let _ = CloseHandle(handle);
    }
    ok && written > 0
}

fn spawn_ui_instance_server(app: tauri::AppHandle) {
    std::thread::Builder::new()
        .name("slotlock-ui-pipe".to_string())
        .spawn(move || {
            let wide_name = to_wide_null(UI_PIPE_NAME);
            loop {
                let handle = unsafe {
                    CreateNamedPipeW(
                        PCWSTR(wide_name.as_ptr()),
                        PIPE_ACCESS_DUPLEX,
                        PIPE_TYPE_BYTE
                            | PIPE_READMODE_BYTE
                            | PIPE_WAIT
                            | PIPE_REJECT_REMOTE_CLIENTS,
                        PIPE_UNLIMITED_INSTANCES,
                        4096,
                        4096,
                        0,
                        None,
                    )
                };
                if handle == INVALID_HANDLE_VALUE {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    continue;
                }

                let connected = unsafe { ConnectNamedPipe(handle, None) };
                if connected.is_err() {
                    let err = std::io::Error::last_os_error();
                    if err.raw_os_error() != Some(535) {
                        unsafe {
                            let _ = CloseHandle(handle);
                        }
                        continue;
                    }
                }

                let mut buf = Vec::with_capacity(256);
                let mut byte = [0u8; 1];
                loop {
                    let mut read = 0u32;
                    let ok = unsafe { ReadFile(handle, Some(&mut byte), Some(&mut read), None) };
                    if ok.is_err() || read == 0 || byte[0] == b'\n' || buf.len() >= 1024 {
                        break;
                    }
                    buf.push(byte[0]);
                }
                unsafe {
                    let _ = DisconnectNamedPipe(handle);
                    let _ = CloseHandle(handle);
                }

                let text = String::from_utf8_lossy(&buf);
                let mode = serde_json::from_str::<Value>(text.trim())
                    .ok()
                    .and_then(|v| v.get("mode").and_then(|m| m.as_str()).map(String::from))
                    .unwrap_or_else(|| "main".to_string());

                match mode.as_str() {
                    "timer" => {
                        if let Some(timer_win) = ensure_flow_timer_window(&app) {
                            let _ = timer_win.show();
                            let _ = timer_win.set_always_on_top(true);
                            let _ = timer_win.set_focus();
                        }
                    }
                    "pick" => {
                        PICKER_ACTIVE.store(false, Ordering::Relaxed);
                        if let Some(main_win) = app.get_webview_window("main") {
                            let _ = main_win.unminimize();
                            let _ = main_win.show();
                            let _ = main_win.set_focus();
                        }
                        let _ = app.emit("exit-picker-mode", ());
                        let _ = app.emit("open-picker", ());
                    }
                    _ => {
                        PICKER_ACTIVE.store(false, Ordering::Relaxed);
                        if let Some(main_win) = app.get_webview_window("main") {
                            let _ = main_win.unminimize();
                            let _ = main_win.show();
                            let _ = main_win.set_focus();
                        }
                        let _ = app.emit("exit-picker-mode", ());
                        let _ = app.emit("navigate-tab", "dashboard");
                    }
                }
            }
        })
        .ok();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let launch_mode = if is_picker_mode() {
        "pick"
    } else if is_timer_mode() {
        "timer"
    } else {
        "main"
    };
    if try_forward_to_existing_ui(launch_mode) {
        return;
    }
    PICKER_ACTIVE.store(is_picker_mode(), Ordering::Relaxed);

    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            spawn_ui_instance_server(handle.clone());

            let timer_mode = is_timer_mode();
            let picker_mode = is_picker_mode();

            if timer_mode {
                if let Some(main_win) = app.get_webview_window("main") {
                    let _ = main_win.hide();
                }
                if let Some(timer_win) = ensure_flow_timer_window(&handle) {
                    let _ = timer_win.show();
                    let _ = timer_win.set_always_on_top(true);
                    let _ = timer_win.set_focus();
                }
            }

            // Pre-warm installed app metadata + cached icons cleanly right after UI renders.
            if !timer_mode {
                let warmup_handle = handle.clone();
                std::thread::Builder::new()
                    .name("slotlock-apps-warmup".to_string())
                    .spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        let apps = list_installed_apps(Some(false));
                        let _ = warmup_handle.emit("installed-apps-ready", apps.len());
                        let missing_icon_paths: Vec<String> = apps
                            .iter()
                            .filter(|a| a.icon_data_url.is_none() && !a.exe_path.is_empty())
                            .take(64)
                            .map(|a| a.exe_path.clone())
                            .collect();
                        if !missing_icon_paths.is_empty() {
                            for chunk in missing_icon_paths.chunks(24) {
                                let _ = get_app_icons(chunk.to_vec());
                            }
                            let _ = warmup_handle.emit("installed-apps-ready", apps.len());
                        }
                        if !picker_mode {
                            std::thread::sleep(std::time::Duration::from_millis(500));
                            let _ = ensure_flow_timer_window(&warmup_handle);
                        }
                    })
                    .ok();
            }

            // Auto-start background focus service off the UI thread so window opens immediately.
            std::thread::Builder::new()
                .name("slotlock-autostart-daemon".to_string())
                .spawn(move || {
                    match spawn_daemon_if_needed() {
                        Ok(_) => {
                            if !timer_mode && !picker_mode {
                                if let Ok(state) = call_pipe(json!({ "type": "get_state" })) {
                                    let phase = state
                                        .get("flow_phase")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("idle");
                                    if phase != "idle" {
                                        if let Some(timer_win) = ensure_flow_timer_window(&handle) {
                                            let _ = timer_win.show();
                                            let _ = timer_win.set_always_on_top(true);
                                        }
                                    }
                                }
                            }
                            let _ = handle.emit(
                                "daemon-state-changed",
                                json!({ "connected": true, "error": null }),
                            );
                        }
                        Err(err) => {
                            let _ = handle.emit(
                                "daemon-state-changed",
                                json!({ "connected": false, "error": err }),
                            );
                        }
                    }
                })
                .ok();

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if window.label() == "main" {
                    let timer_visible = app
                        .get_webview_window("flow-timer")
                        .and_then(|w| w.is_visible().ok())
                        .unwrap_or(false);
                    if timer_visible {
                        api.prevent_close();
                        let _ = window.hide();
                    } else {
                        app.exit(0);
                    }
                } else if window.label() == "flow-timer" {
                    let main_visible = app
                        .get_webview_window("main")
                        .and_then(|w| w.is_visible().ok())
                        .unwrap_or(false);
                    if main_visible {
                        api.prevent_close();
                        let _ = window.hide();
                    } else {
                        app.exit(0);
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_live_state,
            get_snapshot,
            query_stats,
            send_daemon_action,
            set_config,
            list_running_apps,
            list_open_windows,
            list_installed_apps,
            start_daemon,
            export_stats_csv,
            export_history_backup,
            show_flow_timer,
            hide_flow_timer,
            show_main_window,
            close_app,
            get_app_icons,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SlotLock UI");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_pkg_filter_keeps_real_apps_and_skips_frameworks() {
        assert!(is_skippable_store_pkg_id("Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_x64__8wekyb3d8bbwe"));
        assert!(is_skippable_store_pkg_id("Microsoft.LanguageExperiencePacken-GB_26100_neutral__8wekyb3d8bbwe"));
        assert!(is_skippable_store_pkg_id("Microsoft.NET.Native.Runtime.2.2_2.2_x64__8wekyb3d8bbwe"));
        assert!(!is_skippable_store_pkg_id("Microsoft.WindowsTerminal_1.21.2911.0_x64__8wekyb3d8bbwe"));
        assert!(!is_skippable_store_pkg_id("5319275A.WhatsAppDesktop_2.24.0.0_x64__cv1g1gvanyjgm"));
    }

    #[test]
    fn fast_lnk_parser_reads_local_base_path_and_handles_invalid_input() {
        let temp_dir = std::env::temp_dir();
        let bad_path = temp_dir.join("slotlock_test_bad.lnk");
        fs::write(&bad_path, b"not a link").unwrap();
        assert!(try_parse_lnk_fast(&bad_path).is_none());
        let _ = fs::remove_file(&bad_path);

        // Point synthetic LNK at a guaranteed existing executable (current_exe).
        let target_exe = std::env::current_exe().unwrap();
        let target_str = target_exe.display().to_string();
        let mut target_bytes = target_str.as_bytes().to_vec();
        target_bytes.push(0);

        let link_info_hdr_size: u32 = 28;
        let local_base_off: u32 = link_info_hdr_size;
        let link_info_size: u32 = link_info_hdr_size + target_bytes.len() as u32;

        let mut lnk = vec![0u8; 76];
        lnk[0..4].copy_from_slice(&76u32.to_le_bytes()); // HeaderSize
        lnk[20..24].copy_from_slice(&0x02u32.to_le_bytes()); // HasLinkInfo
        lnk.extend_from_slice(&link_info_size.to_le_bytes());
        lnk.extend_from_slice(&link_info_hdr_size.to_le_bytes());
        lnk.extend_from_slice(&0x01u32.to_le_bytes()); // VolumeIDAndLocalBasePath
        lnk.extend_from_slice(&0u32.to_le_bytes()); // VolumeIDOffset
        lnk.extend_from_slice(&local_base_off.to_le_bytes()); // LocalBasePathOffset
        lnk.extend_from_slice(&0u32.to_le_bytes());
        lnk.extend_from_slice(&0u32.to_le_bytes());
        lnk.extend_from_slice(&target_bytes);

        let good_path = temp_dir.join("slotlock_test_good.lnk");
        fs::write(&good_path, &lnk).unwrap();
        let parsed = try_parse_lnk_fast(&good_path);
        let _ = fs::remove_file(&good_path);
        assert_eq!(parsed.as_deref(), Some(target_str.as_str()));
    }

    #[test]
    fn fast_lnk_parser_combines_local_base_path_and_common_suffix() {
        let target_exe = std::env::current_exe().unwrap();
        let target_str = target_exe.display().to_string();
        let split_at = target_str
            .find('\\')
            .map(|i| i + 1)
            .unwrap_or(target_str.len());
        let (base_part, suffix_part) = target_str.split_at(split_at);
        let mut base_bytes = base_part.as_bytes().to_vec();
        base_bytes.push(0);
        let mut suffix_bytes = suffix_part.as_bytes().to_vec();
        suffix_bytes.push(0);

        let link_info_hdr_size: u32 = 28;
        let local_base_off: u32 = link_info_hdr_size;
        let common_suffix_off: u32 = local_base_off + base_bytes.len() as u32;
        let link_info_size: u32 = common_suffix_off + suffix_bytes.len() as u32;

        let mut lnk = vec![0u8; 76];
        lnk[0..4].copy_from_slice(&76u32.to_le_bytes());
        lnk[20..24].copy_from_slice(&0x02u32.to_le_bytes()); // HasLinkInfo
        lnk.extend_from_slice(&link_info_size.to_le_bytes());
        lnk.extend_from_slice(&link_info_hdr_size.to_le_bytes());
        lnk.extend_from_slice(&0x01u32.to_le_bytes()); // VolumeIDAndLocalBasePath
        lnk.extend_from_slice(&0u32.to_le_bytes()); // VolumeIDOffset
        lnk.extend_from_slice(&local_base_off.to_le_bytes());
        lnk.extend_from_slice(&0u32.to_le_bytes()); // CommonNetworkRelativeLinkOffset
        lnk.extend_from_slice(&common_suffix_off.to_le_bytes());
        lnk.extend_from_slice(&base_bytes);
        lnk.extend_from_slice(&suffix_bytes);

        let split_lnk = std::env::temp_dir().join("slotlock_test_split.lnk");
        fs::write(&split_lnk, &lnk).unwrap();
        let parsed = try_parse_lnk_fast(&split_lnk);
        let _ = fs::remove_file(&split_lnk);
        assert_eq!(parsed.as_deref(), Some(target_str.as_str()));
    }

    #[test]
    fn offline_config_validation_rejects_invalid_and_accepts_default() {
        let valid = default_config_json();
        assert!(validate_offline_config(&valid).is_ok());

        let mut bad_cooldown = valid.clone();
        bad_cooldown["session"]["cooldown_minutes"] = json!(90);
        assert!(validate_offline_config(&bad_cooldown).is_err());

        let mut dup_app = valid.clone();
        dup_app["profiles"][0]["slots"][0]["apps"] = json!(["Code.exe", "code.exe"]);
        assert!(validate_offline_config(&dup_app).is_err());
    }

    #[test]
    fn installed_app_discovery_is_fast() {
        let t0 = std::time::Instant::now();
        let mut discovered: HashMap<String, (String, String)> = HashMap::new();
        scan_shortcut_apps(&mut discovered);
        let t_lnk = t0.elapsed();

        let t1 = std::time::Instant::now();
        scan_store_packages(&mut discovered);
        let t_uwp = t1.elapsed();

        let t2 = std::time::Instant::now();
        scan_reg_app_paths(HKEY_CURRENT_USER, &mut discovered);
        scan_reg_app_paths(HKEY_LOCAL_MACHINE, &mut discovered);
        let t_reg = t2.elapsed();

        let t3 = std::time::Instant::now();
        let apps = discover_installed_apps_fast();
        let t_total = t3.elapsed();
        println!(
            "breakdown: lnk={:?}, uwp={:?}, app_paths={:?}, full_discover={:?}, count={}",
            t_lnk, t_uwp, t_reg, t_total, apps.len()
        );
        assert!(t_total.as_secs_f64() < 5.0, "took too long: {:?}", t_total);
    }
}
