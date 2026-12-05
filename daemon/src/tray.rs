use crate::win::{parse_hotkey, to_wide_null};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, GetCursorPos, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW,
    SetForegroundWindow, SetTimer, TrackPopupMenu, CW_USEDEFAULT, HICON, HMENU, MF_CHECKED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY,
    WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPED,
};

const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_APP_REFRESH: u32 = WM_APP + 2;
const WM_APP_NOTIFY: u32 = WM_APP + 3;
const WM_APP_RELOAD_HOTKEYS: u32 = WM_APP + 4;

const TIMER_COUNTDOWN_ID: usize = 1;
const HOTKEY_TOGGLE_SESSION_ID: i32 = 1;
const HOTKEY_NEXT_PROFILE_ID: i32 = 2;

const CMD_START_SESSION: usize = 1001;
const CMD_QUICK_START: usize = 1010;
const CMD_END_SESSION: usize = 1002;
const CMD_FORCE_END_SESSION: usize = 1011;
const CMD_CANCEL_COUNTDOWN: usize = 1003;
const CMD_PAUSE_OR_RESUME: usize = 1012;
const CMD_TAKE_BREAK: usize = 1013;
const CMD_SHOW_TIMER: usize = 1014;
const CMD_TOGGLE_DRY_RUN: usize = 1004;
const CMD_TOGGLE_AUTOSTART: usize = 1005;
const CMD_OPEN_SETTINGS: usize = 1006;
const CMD_OPEN_CONFIG_DIR: usize = 1007;
const CMD_RELOAD_CONFIG: usize = 1008;
const CMD_QUIT: usize = 1009;
const CMD_PROFILE_BASE: usize = 2000;

const MIN_NOTIFY_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualMode {
    Idle,
    Active,
    Paused,
    Break,
}

#[derive(Debug, Clone)]
pub struct ProfileEntry {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct TraySnapshot {
    pub visual_mode: VisualMode,
    pub active_profile_id: String,
    pub active_profile_name: String,
    pub profiles: Vec<ProfileEntry>,
    pub flow_remaining_secs: Option<u64>,
    pub flow_elapsed_secs: u64,
    pub pending_config_remaining_secs: Option<u64>,
    pub dry_run: bool,
    pub autostart: bool,
    pub toggle_hotkey: String,
    pub next_profile_hotkey: String,
    pub data_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct BalloonNotice {
    pub title: String,
    pub body: String,
    pub warning: bool,
}

pub enum TrayAction {
    ToggleSession,
    QuickStartSession,
    PauseOrResumeFlow,
    StartBreak,
    ForceEndSession,
    CancelPendingConfig,
    SwitchProfile(String),
    ToggleDryRun,
    ToggleAutostart,
    ReloadConfig,
    TimerTick,
    Quit,
}

pub struct TrayBridge {
    hwnd: isize,
    snapshot: Arc<Mutex<TraySnapshot>>,
    pending_notices: Mutex<VecDeque<BalloonNotice>>,
}

impl TrayBridge {
    pub fn update_snapshot(&self, next: TraySnapshot) {
        if let Ok(mut guard) = self.snapshot.lock() {
            *guard = next;
        }
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut core::ffi::c_void)),
                WM_APP_REFRESH,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    pub fn reload_hotkeys(&self) {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut core::ffi::c_void)),
                WM_APP_RELOAD_HOTKEYS,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    pub fn notify(&self, title: impl Into<String>, body: impl Into<String>, warning: bool) {
        if let Ok(mut queue) = self.pending_notices.lock() {
            // Keep queue bounded so bursts never grow memory
            if queue.len() >= 8 {
                queue.pop_front();
            }
            queue.push_back(BalloonNotice {
                title: title.into(),
                body: body.into(),
                warning,
            });
        }
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut core::ffi::c_void)),
                WM_APP_NOTIFY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    /// Launches `slotlock-ui.exe --pick` if installed beside `slotlock.exe`.
    pub fn open_picker(&self) -> bool {
        launch_ui(Some("--pick"))
    }

    /// Launches the always-on-top compact Flow Timer widget (`slotlock-ui.exe --timer`).
    pub fn open_timer_widget(&self) -> bool {
        launch_ui(Some("--timer"))
    }
}

struct TrayWindowState {
    hwnd: HWND,
    action_tx: Sender<TrayAction>,
    snapshot: Arc<Mutex<TraySnapshot>>,
    bridge: Arc<TrayBridge>,
    icon_idle: HICON,
    icon_active: HICON,
    icon_countdown: HICON,
    timer_running: bool,
    last_notify_at: Option<Instant>,
    registered_toggle_hotkey: String,
    registered_next_hotkey: String,
}

thread_local! {
    static TRAY_STATE: RefCell<Option<TrayWindowState>> = const { RefCell::new(None) };
}

fn with_tray_state<R>(f: impl FnOnce(&TrayWindowState) -> R) -> Option<R> {
    TRAY_STATE.with(|cell| cell.borrow().as_ref().map(f))
}

fn with_tray_state_mut<R>(f: impl FnOnce(&mut TrayWindowState) -> R) -> Option<R> {
    TRAY_STATE.with(|cell| cell.borrow_mut().as_mut().map(f))
}

pub fn create_tray_window(
    initial: TraySnapshot,
    action_tx: Sender<TrayAction>,
) -> Result<(HWND, Arc<TrayBridge>), String> {
    let class_name = to_wide_null("SlotLockTrayMsgWindow");
    let title = to_wide_null("SlotLock");

    let hinstance = unsafe {
        GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW failed: {}", e))?
    };

    let wc = WNDCLASSW {
        lpfnWndProc: Some(tray_wndproc),
        hInstance: hinstance.into(),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };

    unsafe {
        let atom = RegisterClassW(&wc);
        if atom == 0 {
            return Err("RegisterClassW failed".to_string());
        }
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed: {}", e))?
    };

    let snapshot = Arc::new(Mutex::new(initial.clone()));
    let bridge = Arc::new(TrayBridge {
        hwnd: hwnd.0 as isize,
        snapshot: Arc::clone(&snapshot),
        pending_notices: Mutex::new(VecDeque::new()),
    });

    let icon_idle = create_status_icon([95, 110, 130, 255]);
    let icon_active = create_status_icon([16, 185, 129, 255]);
    let icon_countdown = create_status_icon([245, 158, 11, 255]);

    let mut state = TrayWindowState {
        hwnd,
        action_tx,
        snapshot,
        bridge: Arc::clone(&bridge),
        icon_idle,
        icon_active,
        icon_countdown,
        timer_running: false,
        last_notify_at: None,
        registered_toggle_hotkey: String::new(),
        registered_next_hotkey: String::new(),
    };

    add_tray_icon(&state, &initial);
    sync_countdown_timer(&mut state, &initial);
    register_configured_hotkeys(&mut state, &initial);

    TRAY_STATE.with(|cell| {
        *cell.borrow_mut() = Some(state);
    });

    Ok((hwnd, bridge))
}

pub fn cleanup_tray() {
    TRAY_STATE.with(|cell| {
        if let Some(mut state) = cell.borrow_mut().take() {
            unsafe {
                let _ = UnregisterHotKey(Some(state.hwnd), HOTKEY_TOGGLE_SESSION_ID);
                let _ = UnregisterHotKey(Some(state.hwnd), HOTKEY_NEXT_PROFILE_ID);
                if state.timer_running {
                    let _ = KillTimer(Some(state.hwnd), TIMER_COUNTDOWN_ID);
                    state.timer_running = false;
                }
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: state.hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                let _ = DestroyIcon(state.icon_idle);
                let _ = DestroyIcon(state.icon_active);
                let _ = DestroyIcon(state.icon_countdown);
            }
        }
    });
}

unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAY_CALLBACK => {
            let event = (lparam.0 as u32) & 0xFFFF;
            if event == WM_LBUTTONUP {
                let _ = launch_ui(None);
            } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                show_context_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_APP_REFRESH => {
            refresh_tray_visuals();
            LRESULT(0)
        }
        WM_APP_NOTIFY => {
            flush_next_notification();
            LRESULT(0)
        }
        WM_APP_RELOAD_HOTKEYS => {
            reload_hotkeys_from_snapshot();
            LRESULT(0)
        }
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            with_tray_state(|state| {
                if id == HOTKEY_TOGGLE_SESSION_ID {
                    let _ = state.action_tx.send(TrayAction::ToggleSession);
                } else if id == HOTKEY_NEXT_PROFILE_ID {
                    if let Ok(snap) = state.snapshot.lock() {
                        if let Some(next_id) = next_profile_from_snapshot(&snap) {
                            let _ = state.action_tx.send(TrayAction::SwitchProfile(next_id));
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_COUNTDOWN_ID {
                with_tray_state(|state| {
                    let _ = state.action_tx.send(TrayAction::TimerTick);
                });
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            handle_menu_command(cmd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn next_profile_from_snapshot(snap: &TraySnapshot) -> Option<String> {
    if snap.profiles.is_empty() {
        return None;
    }
    let idx = snap
        .profiles
        .iter()
        .position(|p| p.id == snap.active_profile_id)
        .unwrap_or(0);
    let next = (idx + 1) % snap.profiles.len();
    Some(snap.profiles[next].id.clone())
}

fn handle_menu_command(cmd: usize) {
    let mut launch_ui_arg: Option<Option<&'static str>> = None;
    let mut open_config_dir: Option<PathBuf> = None;

    with_tray_state(|state| {
        let snap = state.snapshot.lock().ok().map(|s| s.clone());
        match cmd {
            CMD_START_SESSION => {
                launch_ui_arg = Some(Some("--pick"));
            }
            CMD_QUICK_START => {
                let _ = state.action_tx.send(TrayAction::QuickStartSession);
            }
            CMD_END_SESSION | CMD_FORCE_END_SESSION => {
                let _ = state.action_tx.send(TrayAction::ForceEndSession);
            }
            CMD_CANCEL_COUNTDOWN => {
                let _ = state.action_tx.send(TrayAction::CancelPendingConfig);
            }
            CMD_PAUSE_OR_RESUME => {
                let _ = state.action_tx.send(TrayAction::PauseOrResumeFlow);
            }
            CMD_TAKE_BREAK => {
                let _ = state.action_tx.send(TrayAction::StartBreak);
            }
            CMD_SHOW_TIMER => {
                launch_ui_arg = Some(Some("--timer"));
            }
            CMD_TOGGLE_DRY_RUN => {
                let _ = state.action_tx.send(TrayAction::ToggleDryRun);
            }
            CMD_TOGGLE_AUTOSTART => {
                let _ = state.action_tx.send(TrayAction::ToggleAutostart);
            }
            CMD_RELOAD_CONFIG => {
                let _ = state.action_tx.send(TrayAction::ReloadConfig);
            }
            CMD_OPEN_SETTINGS => {
                launch_ui_arg = Some(None);
            }
            CMD_OPEN_CONFIG_DIR => {
                open_config_dir = snap.as_ref().map(|s| s.data_dir.clone());
            }
            CMD_QUIT => {
                let _ = state.action_tx.send(TrayAction::Quit);
                unsafe {
                    PostQuitMessage(0);
                }
            }
            id if id >= CMD_PROFILE_BASE => {
                let idx = id - CMD_PROFILE_BASE;
                if let Some(s) = snap {
                    if let Some(profile) = s.profiles.get(idx) {
                        let _ = state
                            .action_tx
                            .send(TrayAction::SwitchProfile(profile.id.clone()));
                    }
                }
            }
            _ => {}
        }
    });

    if let Some(dir) = open_config_dir {
        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
    }
    if let Some(arg) = launch_ui_arg {
        if !launch_ui(arg) {
            if arg == Some("--pick") {
                with_tray_state(|state| {
                    let _ = state.action_tx.send(TrayAction::QuickStartSession);
                });
            } else {
                with_tray_state(|state| {
                    state.bridge.notify(
                        "SlotLock UI not installed",
                        "Build or install slotlock-ui.exe beside slotlock.exe to open Settings UI.",
                        false,
                    );
                });
            }
        }
    }
}

fn launch_ui(arg: Option<&str>) -> bool {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let ui_exe = parent.join("slotlock-ui.exe");
            if ui_exe.exists() {
                let mut cmd = std::process::Command::new(ui_exe);
                if let Some(flag) = arg {
                    cmd.arg(flag);
                }
                return cmd.spawn().is_ok();
            }
        }
    }
    false
}

fn show_context_menu(hwnd: HWND) {
    let Some(snap) = with_tray_state(|state| {
        // Trigger config mtime check on tray open (Build Plan §3)
        let _ = state.action_tx.send(TrayAction::ReloadConfig);
        state.snapshot.lock().ok().map(|s| s.clone())
    })
    .flatten() else {
        return;
    };

    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };

        let status_label = format_status_line(&snap);
        append_item(menu, 0, &status_label, MF_STRING | MF_GRAYED);
        if let Some(rem) = snap.pending_config_remaining_secs {
            let cancel_label = format!(
                "Cancel pending rule change ({:02}:{:02})",
                rem / 60,
                rem % 60
            );
            append_item(menu, CMD_CANCEL_COUNTDOWN, &cancel_label, MF_STRING);
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        match snap.visual_mode {
            VisualMode::Idle => {
                let label = format!("Start Flow (Pick windows)... ({})", snap.toggle_hotkey);
                append_item(menu, CMD_START_SESSION, &label, MF_STRING);
                append_item(menu, CMD_QUICK_START, "Quick start Flow", MF_STRING);
            }
            VisualMode::Active => {
                let label = format!("Kill session (Remove all restrictions) ({})", snap.toggle_hotkey);
                append_item(menu, CMD_FORCE_END_SESSION, &label, MF_STRING);
                append_item(menu, CMD_PAUSE_OR_RESUME, "Pause Flow (Lift restrictions)", MF_STRING);
                append_item(menu, CMD_TAKE_BREAK, "Take Break (Lift restrictions)", MF_STRING);
                append_item(menu, CMD_SHOW_TIMER, "Show Flow Timer overlay", MF_STRING);
            }
            VisualMode::Paused => {
                append_item(menu, CMD_PAUSE_OR_RESUME, "Resume Flow", MF_STRING);
                append_item(menu, CMD_FORCE_END_SESSION, "Kill session", MF_STRING);
                append_item(menu, CMD_SHOW_TIMER, "Show Flow Timer overlay", MF_STRING);
            }
            VisualMode::Break => {
                append_item(menu, CMD_START_SESSION, "Start next Flow...", MF_STRING);
                append_item(menu, CMD_FORCE_END_SESSION, "End Break", MF_STRING);
                append_item(menu, CMD_SHOW_TIMER, "Show Flow Timer overlay", MF_STRING);
            }
        }

        if let Ok(profile_menu) = CreatePopupMenu() {
            for (idx, p) in snap.profiles.iter().enumerate() {
                let checked = if p.id == snap.active_profile_id {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                append_item(profile_menu, CMD_PROFILE_BASE + idx, &p.name, MF_STRING | checked);
            }
            let title = to_wide_null(&format!("Profile: {}", snap.active_profile_name));
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                profile_menu.0 as usize,
                PCWSTR(title.as_ptr()),
            );
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        append_item(
            menu,
            CMD_TOGGLE_DRY_RUN,
            "Dry-run mode",
            MF_STRING | if snap.dry_run { MF_CHECKED } else { MF_UNCHECKED },
        );
        append_item(
            menu,
            CMD_TOGGLE_AUTOSTART,
            "Auto-start at logon",
            MF_STRING | if snap.autostart { MF_CHECKED } else { MF_UNCHECKED },
        );
        append_item(menu, CMD_OPEN_SETTINGS, "Open SlotLock UI", MF_STRING);
        append_item(menu, CMD_OPEN_CONFIG_DIR, "Open config folder", MF_STRING);
        append_item(menu, CMD_RELOAD_CONFIG, "Reload config", MF_STRING);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        append_item(menu, CMD_QUIT, "Quit SlotLock", MF_STRING);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_BOTTOMALIGN | TPM_LEFTALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
    }
}

unsafe fn append_item(menu: HMENU, id: usize, label: &str, flags: windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS) {
    let wide = to_wide_null(label);
    let _ = AppendMenuW(menu, flags, id, PCWSTR(wide.as_ptr()));
}

fn format_status_line(snap: &TraySnapshot) -> String {
    let mode_tag = if snap.dry_run { " [Dry-run]" } else { "" };
    if let Some(rem) = snap.pending_config_remaining_secs {
        return format!(
            "Applying change in {:02}:{:02} — {}{}",
            rem / 60,
            rem % 60,
            snap.active_profile_name,
            mode_tag
        );
    }
    match snap.visual_mode {
        VisualMode::Idle => format!("SlotLock — Idle ({}){}", snap.active_profile_name, mode_tag),
        VisualMode::Active => {
            let secs = snap.flow_remaining_secs.unwrap_or(snap.flow_elapsed_secs);
            format!(
                "Flow {:02}:{:02} — {}{}",
                secs / 60,
                secs % 60,
                snap.active_profile_name,
                mode_tag
            )
        }
        VisualMode::Paused => format!("Flow Paused — {}{}", snap.active_profile_name, mode_tag),
        VisualMode::Break => {
            let secs = snap.flow_remaining_secs.unwrap_or(0);
            format!("Break {:02}:{:02} — Restrictions off", secs / 60, secs % 60)
        }
    }
}

fn select_icon(state: &TrayWindowState, snap: &TraySnapshot) -> HICON {
    match snap.visual_mode {
        VisualMode::Idle => state.icon_idle,
        VisualMode::Active => state.icon_active,
        VisualMode::Paused | VisualMode::Break => state.icon_countdown,
    }
}

fn write_tip(nid: &mut NOTIFYICONDATAW, text: &str) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.truncate(127);
    nid.szTip.fill(0);
    for (i, ch) in wide.into_iter().enumerate() {
        nid.szTip[i] = ch;
    }
}

fn write_wide_slice(dest: &mut [u16], text: &str) {
    let max = dest.len().saturating_sub(1);
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.truncate(max);
    dest.fill(0);
    for (i, ch) in wide.into_iter().enumerate() {
        dest[i] = ch;
    }
}

fn add_tray_icon(state: &TrayWindowState, snap: &TraySnapshot) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: state.hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: select_icon(state, snap),
        ..Default::default()
    };
    write_tip(&mut nid, &format_status_line(snap));
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn refresh_tray_visuals() {
    with_tray_state_mut(|state| {
        let Ok(snap) = state.snapshot.lock().map(|s| s.clone()) else {
            return;
        };

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: state.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP,
            hIcon: select_icon(state, &snap),
            ..Default::default()
        };
        write_tip(&mut nid, &format_status_line(&snap));
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
        sync_countdown_timer(state, &snap);
    });
}

fn sync_countdown_timer(state: &mut TrayWindowState, snap: &TraySnapshot) {
    let need_timer = matches!(snap.visual_mode, VisualMode::Active | VisualMode::Break)
        || snap.pending_config_remaining_secs.is_some();
    unsafe {
        if need_timer && !state.timer_running {
            SetTimer(Some(state.hwnd), TIMER_COUNTDOWN_ID, 1000, None);
            state.timer_running = true;
        } else if !need_timer && state.timer_running {
            let _ = KillTimer(Some(state.hwnd), TIMER_COUNTDOWN_ID);
            state.timer_running = false;
        }
    }
}

fn flush_next_notification() {
    with_tray_state_mut(|state| {
        let now = Instant::now();
        if let Some(last) = state.last_notify_at {
            if now.duration_since(last) < MIN_NOTIFY_INTERVAL {
                if let Ok(mut q) = state.bridge.pending_notices.lock() {
                    q.clear();
                }
                return;
            }
        }
        let notice = {
            let Ok(mut q) = state.bridge.pending_notices.lock() else {
                return;
            };
            q.pop_back()
        };
        if let Ok(mut q) = state.bridge.pending_notices.lock() {
            q.clear();
        }
        let Some(notice) = notice else {
            return;
        };

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: state.hwnd,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: if notice.warning {
                NIIF_WARNING
            } else {
                NIIF_INFO
            },
            ..Default::default()
        };
        write_wide_slice(&mut nid.szInfoTitle, &notice.title);
        write_wide_slice(&mut nid.szInfo, &notice.body);

        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
        state.last_notify_at = Some(now);
    });
}

fn reload_hotkeys_from_snapshot() {
    with_tray_state_mut(|state| {
        let Ok(snap) = state.snapshot.lock().map(|s| s.clone()) else {
            return;
        };
        register_configured_hotkeys(state, &snap);
    });
}

fn register_configured_hotkeys(state: &mut TrayWindowState, snap: &TraySnapshot) {
    if state.registered_toggle_hotkey != snap.toggle_hotkey {
        unsafe {
            let _ = UnregisterHotKey(Some(state.hwnd), HOTKEY_TOGGLE_SESSION_ID);
        }
        match parse_hotkey(&snap.toggle_hotkey) {
            Ok((mods, vk)) => unsafe {
                if RegisterHotKey(Some(state.hwnd), HOTKEY_TOGGLE_SESSION_ID, mods, vk).is_err() {
                    crate::log::warn(
                        "hotkey_conflict",
                        None,
                        &format!("toggle_session={} failed to register", snap.toggle_hotkey),
                    );
                    state.bridge.notify(
                        "SlotLock Hotkey Conflict",
                        format!(
                            "Could not register {} (already used by another app). Use the tray menu instead.",
                            snap.toggle_hotkey
                        ),
                        true,
                    );
                } else {
                    state.registered_toggle_hotkey = snap.toggle_hotkey.clone();
                }
            },
            Err(e) => {
                crate::log::warn("hotkey_invalid", None, &e);
            }
        }
    }

    if state.registered_next_hotkey != snap.next_profile_hotkey {
        unsafe {
            let _ = UnregisterHotKey(Some(state.hwnd), HOTKEY_NEXT_PROFILE_ID);
        }
        match parse_hotkey(&snap.next_profile_hotkey) {
            Ok((mods, vk)) => unsafe {
                if RegisterHotKey(Some(state.hwnd), HOTKEY_NEXT_PROFILE_ID, mods, vk).is_err() {
                    crate::log::warn(
                        "hotkey_conflict",
                        None,
                        &format!("next_profile={} failed to register", snap.next_profile_hotkey),
                    );
                    state.bridge.notify(
                        "SlotLock Hotkey Conflict",
                        format!(
                            "Could not register {} (already used by another app).",
                            snap.next_profile_hotkey
                        ),
                        true,
                    );
                } else {
                    state.registered_next_hotkey = snap.next_profile_hotkey.clone();
                }
            },
            Err(e) => {
                crate::log::warn("hotkey_invalid", None, &e);
            }
        }
    }
}

/// Builds a crisp 16x16 tray icon (two parallel slot bars inside a rounded badge) in memory.
fn create_status_icon(bg_rgba: [u8; 4]) -> HICON {
    const W: usize = 16;
    const H: usize = 16;
    let mut color_bgra = [0u8; W * H * 4];
    let mut mask = [0u8; (W / 8) * H];

    for y in 0..H {
        for x in 0..W {
            let corner = (x == 0 || x == W - 1) && (y == 0 || y == H - 1);
            let idx = (y * W + x) * 4;
            if corner {
                // transparent corner
                color_bgra[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
                let bit = 1 << (7 - (x % 8));
                mask[y * 2 + (x / 8)] |= bit;
            } else {
                // Draw two white vertical slot bars in the badge
                let slot_a = (4..=6).contains(&x) && (3..=12).contains(&y);
                let slot_b = (9..=11).contains(&x) && (3..=12).contains(&y);
                if slot_a || slot_b {
                    color_bgra[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
                } else {
                    color_bgra[idx] = bg_rgba[2]; // B
                    color_bgra[idx + 1] = bg_rgba[1]; // G
                    color_bgra[idx + 2] = bg_rgba[0]; // R
                    color_bgra[idx + 3] = bg_rgba[3]; // A
                }
            }
        }
    }

    unsafe {
        CreateIcon(
            None,
            W as i32,
            H as i32,
            1,
            32,
            mask.as_ptr(),
            color_bgra.as_ptr(),
        )
        .unwrap_or_default()
    }
}
