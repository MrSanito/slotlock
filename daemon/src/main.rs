#![cfg_attr(not(test), windows_subsystem = "windows")]

mod config;
mod daemon;
mod engine;
mod log;
mod pipe;
mod session;
mod stats;
mod tray;
mod win;

use crate::config::{data_dir, load_or_init};
use crate::daemon::{forward_pipe_commands, forward_tray_actions, DaemonRuntime, WorkerEvent};
use crate::log::unix_seconds_now;
use crate::pipe::{run_native_host, spawn_pipe_server, PipeCommand};
use crate::session::load_resumable_session;
use crate::tray::{create_tray_window, TrayAction, TraySnapshot, VisualMode};
use std::sync::mpsc::{self, Sender};
use std::sync::OnceLock;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, TranslateMessage, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW,
    EVENT_SYSTEM_FOREGROUND, MSG, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
};

const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;

static WIN_EVENT_TX: OnceLock<Sender<WorkerEvent>> = OnceLock::new();

unsafe extern "system" fn on_win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if id_object == OBJID_WINDOW.0 && (event != EVENT_OBJECT_NAMECHANGE || id_child == 0) {
        if let Some(tx) = WIN_EVENT_TX.get() {
            let _ = tx.send(WorkerEvent::WinEvent {
                event,
                hwnd: win::hwnd_to_isize(hwnd),
            });
        }
    }
}

fn attach_parent_console_if_needed() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn print_real_windows() {
    attach_parent_console_if_needed();
    let windows = win::enumerate_windows();
    println!("Detected {} real top-level window(s):", windows.len());
    for w in windows {
        let path = w.app.path.as_deref().unwrap_or("<unknown>");
        println!(
            "  hwnd=0x{:x} exe={} path=\"{}\" title=\"{}\"",
            w.hwnd, w.app.name, path, w.title
        );
    }
}

fn print_help() {
    attach_parent_console_if_needed();
    println!(
        "SlotLock daemon v{}\n\
         Usage:\n\
           slotlock.exe             Start background tray daemon\n\
           slotlock.exe --tray      Start background tray daemon\n\
           slotlock.exe --dry-run   Start daemon in dry-run logging mode\n\
           slotlock.exe --list      List real top-level windows and exit\n\
           slotlock.exe --native-host  Run Native Messaging stdio-to-pipe relay\n\
           slotlock.exe --help      Print this help",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }
    if args.iter().any(|a| a == "--list") {
        print_real_windows();
        return;
    }
    if args
        .iter()
        .any(|a| a == "--native-host" || a.starts_with("chrome-extension://"))
    {
        std::process::exit(run_native_host());
    }

    let dry_run_override = args.iter().any(|a| a == "--dry-run");

    let Ok(Some(_instance_guard)) = win::acquire_single_instance("Local\\SlotLockDaemonMutex") else {
        // Another instance is already active; exit quietly per Build Plan §3.
        return;
    };

    let dir = match data_dir() {
        Ok(d) => d,
        Err(_) => return,
    };

    log::init(&dir);
    log::install_panic_hook(dir.clone());
    stats::migrate_legacy_events(&dir);

    let now = unix_seconds_now();
    let session = load_resumable_session(&dir, now);
    let resumed_flow_id = match &session {
        session::SessionState::FlowRunning { flow_id, .. }
        | session::SessionState::FlowPaused { flow_id, .. } => Some(flow_id.as_str()),
        _ => None,
    };
    stats::recover_orphaned_checkpoint(&dir, resumed_flow_id);
    let pruned = stats::prune_old_ledger_records(&dir, now, stats::DEFAULT_RETENTION_DAYS);
    if pruned > 0 {
        log::info("ledger_pruned", None, &format!("removed={}", pruned));
    }

    let (mut cfg, created) = match load_or_init(&dir) {
        Ok(res) => res,
        Err(e) => {
            log::error("config_load_failed", None, &e);
            return;
        }
    };
    if dry_run_override {
        cfg.enforcement.dry_run = true;
    }
    if created {
        log::info("config_created", None, "initialized default Focus/Research/Coding profiles");
    }

    let (worker_tx, worker_rx) = mpsc::channel::<WorkerEvent>();
    let _ = WIN_EVENT_TX.set(worker_tx.clone());

    let (tray_tx, tray_rx) = mpsc::channel::<TrayAction>();
    let initial_snapshot = TraySnapshot {
        visual_mode: match session {
            session::SessionState::FlowRunning { .. } => VisualMode::Active,
            session::SessionState::FlowPaused { .. } => VisualMode::Paused,
            session::SessionState::BreakRunning { .. } => VisualMode::Break,
            session::SessionState::Idle { .. } => VisualMode::Idle,
        },
        active_profile_id: cfg.session.active_profile.clone(),
        active_profile_name: cfg
            .active_profile()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| cfg.session.active_profile.clone()),
        profiles: cfg
            .profiles
            .iter()
            .map(|p| tray::ProfileEntry {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .collect(),
        flow_remaining_secs: session.remaining_secs(now),
        flow_elapsed_secs: session.elapsed_secs(now),
        pending_config_remaining_secs: None,
        dry_run: cfg.enforcement.dry_run,
        autostart: win::is_autostart_enabled(),
        toggle_hotkey: cfg.hotkeys.toggle_session.clone(),
        next_profile_hotkey: cfg.hotkeys.next_profile.clone(),
        data_dir: dir.clone(),
    };

    let (_tray_hwnd, tray_bridge) = match create_tray_window(initial_snapshot, tray_tx) {
        Ok(pair) => pair,
        Err(e) => {
            log::error("tray_init_failed", None, &e);
            return;
        }
    };

    let (pipe_tx, pipe_rx) = mpsc::channel::<PipeCommand>();
    spawn_pipe_server(pipe_tx);
    forward_pipe_commands(pipe_rx, worker_tx.clone());
    forward_tray_actions(tray_rx, worker_tx);

    let runtime = DaemonRuntime::new(dir, cfg, session, tray_bridge);
    let worker_handle = std::thread::Builder::new()
        .name("slotlock-worker".to_string())
        .spawn(move || runtime.run(worker_rx))
        .expect("failed to spawn worker thread");

    unsafe {
        let hook_show = SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            None,
            Some(on_win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let hook_fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let hook_uncloaked = SetWinEventHook(
            EVENT_OBJECT_UNCLOAKED,
            EVENT_OBJECT_UNCLOAKED,
            None,
            Some(on_win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let hook_name = SetWinEventHook(
            EVENT_OBJECT_NAMECHANGE,
            EVENT_OBJECT_NAMECHANGE,
            None,
            Some(on_win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !hook_show.is_invalid() {
            let _ = UnhookWinEvent(hook_show);
        }
        if !hook_fg.is_invalid() {
            let _ = UnhookWinEvent(hook_fg);
        }
        if !hook_uncloaked.is_invalid() {
            let _ = UnhookWinEvent(hook_uncloaked);
        }
        if !hook_name.is_invalid() {
            let _ = UnhookWinEvent(hook_name);
        }
    }

    tray::cleanup_tray();
    let _ = worker_handle.join();
}
