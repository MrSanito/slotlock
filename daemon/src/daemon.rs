use crate::config::{
    config_path, load_existing, normalize_exe_name, parse_hhmm, save_atomic, Config,
};
use crate::engine::{
    decide_with_mode, is_protected_system_or_devtool, plan_sweep_with_mode, AppRef, Decision,
    LiveState, Reason, SlotStickyTracker,
};
use crate::log::{
    self, decompose_local, format_local_date, local_hour, local_minute_of_day,
    local_weekday_mon0, unix_seconds_now,
};
use crate::pipe::{
    ActiveSlotStatus, CompletedFlowApp, CompletedFlowSummary, DaemonStatePayload, PipeCommand,
    PipeRequest, PipeResponse,
};
use crate::session::{save_session, PendingConfigChange, SessionState};
use crate::stats::{
    self, ActiveFlowCheckpoint, LedgerKind, LedgerRecord, LEDGER_SCHEMA_VERSION,
};
use crate::tray::{ProfileEntry, TrayAction, TrayBridge, TraySnapshot, VisualMode};
use crate::win;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, EVENT_OBJECT_NAMECHANGE};

const SPLASH_DELAY_MS: u64 = 250;
const SPLASH_MAX_RETRIES: u8 = 11;
const BRAVE_EXTENSION_MERGE_WAIT_MS: u64 = 1500;
const EXTENSION_ACTIVE_TTL: Duration = Duration::from_secs(60);

pub enum WorkerEvent {
    WinEvent { event: u32, hwnd: isize },
    Tray(TrayAction),
    Pipe(PipeCommand),
}

#[derive(Debug, Clone)]
enum TaskKind {
    RecheckSplash {
        hwnd: isize,
        retries_left: u8,
    },
    EnforceBraveAfterMerge {
        hwnd: isize,
    },
    CheckGrace {
        hwnd: isize,
        app_name: String,
        retries_left: u8,
    },
    StaggeredSweep {
        hwnd: isize,
        app_name: String,
        exe_path: Option<String>,
        reason: Reason,
    },
    EvaluateSchedules,
}

#[derive(Debug, Clone)]
struct ScheduledTask {
    due: Instant,
    kind: TaskKind,
}

pub struct DaemonRuntime {
    data_dir: PathBuf,
    config: Config,
    config_mtime: Option<SystemTime>,
    session: SessionState,
    pending_config: Option<PendingConfigChange>,
    sticky: SlotStickyTracker,
    start_instant: Instant,
    last_extension_seen: Option<Instant>,
    tray: Arc<TrayBridge>,
    scheduled: Vec<ScheduledTask>,
    in_flight_close: HashSet<isize>,
    ignored_close_hwnds: HashSet<isize>,
    pending_splash: HashSet<isize>,
    waited_brave_hwnds: HashSet<isize>,
    session_temp_free_apps: Vec<String>,
    session_strict_allowed_only: bool,
    session_used_apps: BTreeMap<String, CompletedFlowApp>,
    session_blocks_count: u64,
    last_completed_summary: Option<CompletedFlowSummary>,
    active_schedule_id: Option<String>,
    dismissed_schedule_key: Option<String>,
}

fn expand_allow_with_aliases(exes: Vec<String>) -> Vec<String> {
    const ALIAS_GROUPS: &[&[&str]] = &[
        &["wt.exe", "windowsterminal.exe"],
        &["whatsapp.exe", "whatsapp.root.exe"],
        &["antigravity.exe", "antigravity ide.exe"],
    ];
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::with_capacity(exes.len());
    for exe in exes {
        let trimmed = exe.trim();
        let norm = normalize_exe_name(trimmed);
        if norm.is_empty() {
            continue;
        }
        if seen.insert(norm.clone()) {
            out.push(trimmed.to_string());
        }
        for group in ALIAS_GROUPS {
            if group.iter().any(|&a| a == norm) {
                for &alias in *group {
                    if seen.insert(alias.to_string()) {
                        out.push(alias.to_string());
                    }
                }
            }
        }
    }
    out
}

impl DaemonRuntime {
    pub fn new(
        data_dir: PathBuf,
        config: Config,
        session: SessionState,
        tray: Arc<TrayBridge>,
    ) -> Self {
        let config_mtime = fs::metadata(config_path(&data_dir))
            .ok()
            .and_then(|m| m.modified().ok());
        let (restored_allow, restored_strict) = session.allowed_overrides();
        Self {
            data_dir,
            config,
            config_mtime,
            session,
            pending_config: None,
            sticky: SlotStickyTracker::default_grace(),
            start_instant: Instant::now(),
            last_extension_seen: None,
            tray,
            scheduled: Vec::new(),
            in_flight_close: HashSet::new(),
            ignored_close_hwnds: HashSet::new(),
            pending_splash: HashSet::new(),
            waited_brave_hwnds: HashSet::new(),
            session_temp_free_apps: expand_allow_with_aliases(restored_allow),
            session_strict_allowed_only: restored_strict,
            session_used_apps: BTreeMap::new(),
            session_blocks_count: 0,
            last_completed_summary: None,
            active_schedule_id: None,
            dismissed_schedule_key: None,
        }
    }

    fn sync_session_overrides(&mut self) {
        match &mut self.session {
            SessionState::FlowRunning {
                allow_apps_once,
                strict_allowed_only,
                ..
            }
            | SessionState::FlowPaused {
                allow_apps_once,
                strict_allowed_only,
                ..
            } => {
                *allow_apps_once = self.session_temp_free_apps.clone();
                *strict_allowed_only = self.session_strict_allowed_only;
            }
            _ => {}
        }
    }

    fn now_ms(&self) -> u64 {
        self.start_instant.elapsed().as_millis() as u64
    }

    fn extension_connected_recently(&self, now: Instant) -> bool {
        self.last_extension_seen
            .map(|t| now.saturating_duration_since(t) <= EXTENSION_ACTIVE_TTL)
            .unwrap_or(false)
    }

    pub fn build_snapshot(&self) -> TraySnapshot {
        let now_unix = unix_seconds_now();
        let flow_remaining_secs = self.session.remaining_secs(now_unix);
        let flow_elapsed_secs = self.session.elapsed_secs(now_unix);
        let pending_config_remaining_secs = self
            .pending_config
            .as_ref()
            .map(|p| p.apply_at.saturating_sub(now_unix));

        let visual_mode = match self.session {
            SessionState::FlowRunning { .. } => VisualMode::Active,
            SessionState::FlowPaused { .. } => VisualMode::Paused,
            SessionState::BreakRunning { .. } => VisualMode::Break,
            SessionState::Idle { .. } => VisualMode::Idle,
        };

        let active_profile = self.config.active_profile();
        TraySnapshot {
            visual_mode,
            active_profile_id: self.config.session.active_profile.clone(),
            active_profile_name: active_profile
                .map(|p| p.name.clone())
                .unwrap_or_else(|| self.config.session.active_profile.clone()),
            profiles: self
                .config
                .profiles
                .iter()
                .map(|p| ProfileEntry {
                    id: p.id.clone(),
                    name: p.name.clone(),
                })
                .collect(),
            flow_remaining_secs,
            flow_elapsed_secs,
            pending_config_remaining_secs,
            dry_run: self.config.enforcement.dry_run,
            autostart: win::is_autostart_enabled(),
            toggle_hotkey: self.config.hotkeys.toggle_session.clone(),
            next_profile_hotkey: self.config.hotkeys.next_profile.clone(),
            data_dir: self.data_dir.clone(),
        }
    }

    fn refresh_tray(&self) {
        self.tray.update_snapshot(self.build_snapshot());
    }

    pub fn run(mut self, rx: Receiver<WorkerEvent>) {
        self.refresh_tray();
        if self.session.is_enforcing() {
            log::info("session_resumed", None, &format!("profile={}", self.config.session.active_profile));
            self.run_sweep(false);
        }
        self.evaluate_and_arm_schedules();

        loop {
            let next_event = if let Some(earliest) = self.earliest_due() {
                let now = Instant::now();
                if earliest <= now {
                    self.process_due_tasks(now);
                    continue;
                }
                match rx.recv_timeout(earliest.saturating_duration_since(now)) {
                    Ok(ev) => Some(ev),
                    Err(RecvTimeoutError::Timeout) => {
                        self.process_due_tasks(Instant::now());
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match rx.recv() {
                    Ok(ev) => Some(ev),
                    Err(_) => break,
                }
            };

            let Some(ev) = next_event else {
                continue;
            };
            if !self.handle_event(ev) {
                break;
            }
            self.process_due_tasks(Instant::now());
        }
    }

    fn earliest_due(&self) -> Option<Instant> {
        self.scheduled.iter().map(|t| t.due).min()
    }

    fn schedule_task(&mut self, delay_ms: u64, kind: TaskKind) {
        self.scheduled.push(ScheduledTask {
            due: Instant::now() + Duration::from_millis(delay_ms),
            kind,
        });
    }

    fn handle_event(&mut self, ev: WorkerEvent) -> bool {
        match ev {
            WorkerEvent::WinEvent { event, hwnd } => {
                self.handle_win_event(event, hwnd, None);
                true
            }
            WorkerEvent::Tray(action) => self.handle_tray_action(action),
            WorkerEvent::Pipe(cmd) => {
                self.handle_pipe_command(cmd);
                true
            }
        }
    }

    fn handle_tray_action(&mut self, action: TrayAction) -> bool {
        match action {
            TrayAction::ToggleSession => match self.session {
                SessionState::FlowRunning { .. }
                | SessionState::FlowPaused { .. }
                | SessionState::BreakRunning { .. } => self.kill_session_and_lift_restrictions(),
                SessionState::Idle { .. } => {
                    if self.config.session.prompt_picker_on_start && self.tray.open_picker() {
                        // Picker UI launched; user will confirm windows and start Flow.
                    } else {
                        self.start_session();
                        let _ = self.tray.open_timer_widget();
                    }
                }
            },
            TrayAction::QuickStartSession => {
                self.start_session();
                let _ = self.tray.open_timer_widget();
            }
            TrayAction::PauseOrResumeFlow => match self.session {
                SessionState::FlowRunning { .. } => self.pause_flow(),
                SessionState::FlowPaused { .. } => self.resume_flow(),
                _ => {}
            },
            TrayAction::StartBreak => self.start_break(None),
            TrayAction::ForceEndSession => self.kill_session_and_lift_restrictions(),
            TrayAction::CancelPendingConfig => {
                if let Ok(msg) = self.cancel_pending_config() {
                    if self.config.enforcement.toast {
                        self.tray.notify("Rule change cancelled", msg, false);
                    }
                }
            }
            TrayAction::SwitchProfile(id) => {
                let _ = self.switch_profile(&id);
            }
            TrayAction::ToggleDryRun => {
                let mut next = self.config.clone();
                next.enforcement.dry_run = !next.enforcement.dry_run;
                let _ = self.apply_or_queue_config(next);
            }
            TrayAction::ToggleAutostart => {
                let target = !win::is_autostart_enabled();
                let _ = self.set_autostart(target);
            }
            TrayAction::ReloadConfig => self.reload_config_if_modified(),
            TrayAction::TimerTick => self.handle_timer_tick(),
            TrayAction::Quit => {
                self.kill_session_and_lift_restrictions();
                log::info("daemon_quit", None, "tray quit");
                return false;
            }
        }
        true
    }

    fn handle_pipe_command(&mut self, cmd: PipeCommand) {
        match cmd {
            PipeCommand::Request { req, reply } => {
                let resp = self.dispatch_pipe_request(req);
                let _ = reply.send(resp);
            }
        }
    }

    fn dispatch_pipe_request(&mut self, req: PipeRequest) -> PipeResponse {
        match req {
            PipeRequest::Hello { client } => {
                if client.as_deref() == Some("extension") {
                    self.last_extension_seen = Some(Instant::now());
                }
                PipeResponse::State {
                    state: self.build_state_payload(),
                }
            }
            PipeRequest::GetState => PipeResponse::State {
                state: self.build_state_payload(),
            },
            PipeRequest::Event { event, count } => {
                self.last_extension_seen = Some(Instant::now());
                log::info(
                    "extension_event",
                    Some("brave.exe"),
                    &format!("kind={} count={}", event, count.unwrap_or(1)),
                );
                PipeResponse::Ack { ok: true }
            }
            PipeRequest::GetConfig => PipeResponse::Config {
                config: self.config.clone(),
            },
            PipeRequest::SetConfig { config } => match self.apply_or_queue_config(config) {
                Ok((cooldown_started, message)) => PipeResponse::Result {
                    ok: true,
                    cooldown_started: Some(cooldown_started),
                    message,
                },
                Err(e) => PipeResponse::Error { message: e },
            },
            PipeRequest::ListRunningApps => PipeResponse::RunningApps {
                apps: win::list_running_apps(),
            },
            PipeRequest::ListOpenWindows => PipeResponse::OpenWindows {
                windows: win::list_open_windows(),
            },
            PipeRequest::QueryStats {
                granularity,
                offset,
            } => {
                let live_flow = match &self.session {
                    SessionState::FlowRunning {
                        started_at,
                        profile_id,
                        ..
                    }
                    | SessionState::FlowPaused {
                        started_at,
                        profile_id,
                        ..
                    } => Some((
                        *started_at,
                        self.session.elapsed_secs(unix_seconds_now()),
                        profile_id.clone(),
                    )),
                    _ => None,
                };
                let summary = stats::query_period_with_goal(
                    &self.data_dir,
                    &granularity,
                    offset,
                    live_flow,
                    self.config.session.daily_goal_minutes as u64,
                );
                PipeResponse::PeriodStats { summary }
            }
            PipeRequest::ExportBackup => match stats::export_history_files(&self.data_dir) {
                Ok((csv_path, json_path)) => PipeResponse::Backup {
                    csv_path,
                    json_path,
                },
                Err(e) => PipeResponse::Error { message: e },
            },
            PipeRequest::ToggleSession => {
                if self.session.is_enforcing() {
                    self.kill_session_and_lift_restrictions();
                } else {
                    self.start_session();
                }
                PipeResponse::State {
                    state: self.build_state_payload(),
                }
            }
            PipeRequest::StartSession {
                profile_id,
                keep_hwnds,
                allow_apps_once,
                flow_minutes,
                strict_allowed_only,
            } => {
                self.start_session_with_preferences(
                    profile_id,
                    keep_hwnds,
                    allow_apps_once,
                    flow_minutes,
                    strict_allowed_only,
                );
                PipeResponse::State {
                    state: self.build_state_payload(),
                }
            }
            PipeRequest::PauseFlow => {
                self.pause_flow();
                PipeResponse::State {
                    state: self.build_state_payload(),
                }
            }
            PipeRequest::ResumeFlow => {
                self.resume_flow();
                PipeResponse::State {
                    state: self.build_state_payload(),
                }
            }
            PipeRequest::ResetFlow => {
                self.reset_flow();
                PipeResponse::State {
                    state: self.build_state_payload(),
                }
            }
            PipeRequest::StartBreak { break_minutes } => {
                self.start_break(break_minutes);
                PipeResponse::State {
                    state: self.build_state_payload(),
                }
            }
            PipeRequest::SkipBreak | PipeRequest::EndSession | PipeRequest::ForceEndSession => {
                self.kill_session_and_lift_restrictions();
                PipeResponse::State {
                    state: self.build_state_payload(),
                }
            }
            PipeRequest::CancelCountdown => match self.cancel_pending_config() {
                Ok(msg) => PipeResponse::Result {
                    ok: true,
                    cooldown_started: Some(false),
                    message: msg,
                },
                Err(e) => PipeResponse::Error { message: e },
            },
            PipeRequest::SwitchProfile { profile_id } => match self.switch_profile(&profile_id) {
                Ok(msg) => PipeResponse::Result {
                    ok: true,
                    cooldown_started: Some(false),
                    message: msg,
                },
                Err(e) => PipeResponse::Error { message: e },
            },
            PipeRequest::SetAutostart { enabled } => match self.set_autostart(enabled) {
                Ok(()) => PipeResponse::Result {
                    ok: true,
                    cooldown_started: Some(false),
                    message: format!("Autostart {}", if enabled { "enabled" } else { "disabled" }),
                },
                Err(e) => PipeResponse::Error { message: e },
            },
        }
    }

    fn build_state_payload(&mut self) -> DaemonStatePayload {
        let now_unix = unix_seconds_now();
        let profile = self.config.active_profile().cloned();
        let max_tabs = profile
            .as_ref()
            .and_then(|p| p.slots.iter().filter_map(|s| s.max_tabs).max());
        let max_windows = profile
            .as_ref()
            .and_then(|p| {
                p.slots
                    .iter()
                    .find(|s| s.apps.iter().any(|a| normalize_exe_name(a) == "brave.exe"))
                    .map(|s| s.max_windows)
            });

        let windows = win::enumerate_windows();
        let live = LiveState::from_windows(&windows);

        let active_slots = profile
            .as_ref()
            .map(|p| {
                p.slots
                    .iter()
                    .map(|slot| {
                        let mut occupied_by = None;
                        let mut open_windows = 0usize;
                        for app in &slot.apps {
                            let norm = normalize_exe_name(app);
                            let cnt = live.count_other_windows(&norm, None);
                            if cnt > 0 {
                                occupied_by = Some(
                                    live.display_names
                                        .get(&norm)
                                        .cloned()
                                        .unwrap_or_else(|| app.clone()),
                                );
                                open_windows = cnt;
                                break;
                            }
                        }
                        ActiveSlotStatus {
                            slot_name: slot.name.clone(),
                            allowed_apps: slot.apps.clone(),
                            max_windows: slot.max_windows,
                            max_tabs: slot.max_tabs,
                            occupied_by,
                            open_windows,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mode = self.session.phase_name().to_string();

        let active_schedule_name = self.active_schedule_id.as_ref().and_then(|sid| {
            self.config
                .session
                .schedules
                .iter()
                .find(|s| &s.id == sid)
                .map(|s| {
                    if s.name.trim().is_empty() {
                        format!("{}–{}", s.start_time, s.end_time)
                    } else {
                        s.name.clone()
                    }
                })
        });

        DaemonStatePayload {
            session_active: self.session.is_enforcing(),
            mode: mode.clone(),
            flow_phase: mode,
            profile_id: self.config.session.active_profile.clone(),
            profile_name: profile
                .map(|p| p.name)
                .unwrap_or_else(|| self.config.session.active_profile.clone()),
            max_tabs,
            max_windows,
            cooldown_minutes: self.config.session.cooldown_minutes,
            flow_minutes: self.config.session.flow_minutes,
            break_minutes: self.config.session.break_minutes,
            flow_remaining_secs: self.session.remaining_secs(now_unix),
            flow_elapsed_secs: self.session.elapsed_secs(now_unix),
            flow_planned_secs: self.session.planned_secs(),
            flow_cycle_count: self.session.flow_cycle_count(),
            countdown_remaining_secs: self
                .pending_config
                .as_ref()
                .map(|p| p.apply_at.saturating_sub(now_unix)),
            pending_config_remaining_secs: self
                .pending_config
                .as_ref()
                .map(|p| p.apply_at.saturating_sub(now_unix)),
            dry_run: self.config.enforcement.dry_run,
            autostart: win::is_autostart_enabled(),
            active_slots,
            active_schedule_name,
            last_completed_summary: self.last_completed_summary.clone(),
        }
    }

    fn is_shell_noise_exe(norm: &str) -> bool {
        matches!(
            norm,
            "explorer.exe"
                | "taskmgr.exe"
                | "systemsettings.exe"
                | "applicationframehost.exe"
                | "searchhost.exe"
                | "startmenuexperiencehost.exe"
                | "shellhost.exe"
                | "textinputhost.exe"
                | "shellexperiencehost.exe"
                | "lockapp.exe"
                | "slotlock.exe"
                | "slotlock-ui.exe"
                | "msedgewebview2.exe"
        )
    }

    fn record_allowed_window_app(&mut self, exe_name: &str, exe_path: Option<&str>) {
        let norm = normalize_exe_name(exe_name);
        if norm.is_empty() || Self::is_shell_noise_exe(&norm) {
            return;
        }
        self.session_used_apps
            .entry(norm)
            .or_insert_with(|| CompletedFlowApp {
                exe_name: exe_name.to_string(),
                exe_path: exe_path.unwrap_or_default().to_string(),
            });
    }

    fn record_productive_windows(&mut self) {
        if !matches!(
            self.session,
            SessionState::FlowRunning { .. } | SessionState::FlowPaused { .. }
        ) {
            return;
        }
        let windows = win::enumerate_windows();
        let live = LiveState::from_windows(&windows);
        let now_ms = self.now_ms();
        for w in &windows {
            let dec = decide_with_mode(
                &self.config,
                true,
                &live,
                Some(&self.sticky),
                now_ms,
                &w.app,
                Some(w.hwnd),
                &self.session_temp_free_apps,
                self.session_strict_allowed_only,
            );
            if matches!(dec, Decision::Allow) {
                self.record_allowed_window_app(&w.app.name, w.app.path.as_deref());
            }
        }
    }

    fn start_session(&mut self) {
        self.start_session_with_preferences(None, Vec::new(), Vec::new(), None, false);
    }

    fn start_session_with_preferences(
        &mut self,
        requested_profile: Option<String>,
        keep_hwnds: Vec<isize>,
        allow_apps_once: Vec<String>,
        requested_flow_minutes: Option<u32>,
        strict_allowed_only: bool,
    ) {
        if self.session.is_enforcing() {
            return;
        }
        if let Some(pid_req) = requested_profile {
            if self.config.profiles.iter().any(|p| p.id == pid_req) {
                self.config.session.active_profile = pid_req;
                let _ = save_atomic(&self.data_dir, &self.config);
                self.config_mtime = fs::metadata(config_path(&self.data_dir))
                    .ok()
                    .and_then(|m| m.modified().ok());
            }
        }
        self.session_temp_free_apps = expand_allow_with_aliases(allow_apps_once);
        self.session_strict_allowed_only = strict_allowed_only;
        self.session_used_apps.clear();
        self.session_blocks_count = 0;
        self.last_completed_summary = None;

        let now = unix_seconds_now();
        let pid = self.config.session.active_profile.clone();
        let mins = requested_flow_minutes.unwrap_or(self.config.session.flow_minutes);
        let planned_secs = (mins as u64) * 60;
        let ends_at = if planned_secs > 0 { now + planned_secs } else { 0 };
        let cycle = self.session.flow_cycle_count();
        let flow_id = format!("flow_{}_{}", now, std::process::id());

        self.session = SessionState::FlowRunning {
            flow_id: flow_id.clone(),
            profile_id: pid.clone(),
            started_at: now,
            last_resumed_at: now,
            ends_at,
            planned_secs,
            accumulated_secs: 0,
            flow_cycle_count: cycle,
            allow_apps_once: self.session_temp_free_apps.clone(),
            strict_allowed_only,
        };
        self.sticky.clear();
        save_session(&self.data_dir, &self.session, now);
        stats::save_active_checkpoint(
            &self.data_dir,
            &ActiveFlowCheckpoint {
                flow_id,
                profile_id: pid.clone(),
                started_at: now,
                planned_secs,
                elapsed_secs: 0,
                local_date: format_local_date(now),
                local_hour: local_hour(now),
            },
        );
        log::info(
            "flow_start",
            None,
            &format!("profile={} mins={}", pid, mins),
        );

        if let Some(profile) = self.config.active_profile() {
            let slots_desc: Vec<String> = profile.slots.iter().map(|s| s.name.clone()).collect();
            if self.config.enforcement.toast {
                self.tray.notify(
                    format!("Flow started ({})", profile.name),
                    format!("{}m · Slots: {}", mins, slots_desc.join(", ")),
                    false,
                );
            }
        }
        self.refresh_tray();
        self.run_sweep_with_preferences(true, &keep_hwnds);
        self.record_productive_windows();
    }

    fn pause_flow(&mut self) {
        let now = unix_seconds_now();
        let SessionState::FlowRunning {
            flow_id,
            profile_id,
            started_at,
            last_resumed_at,
            ends_at,
            planned_secs,
            accumulated_secs,
            flow_cycle_count,
            allow_apps_once,
            strict_allowed_only,
        } = self.session.clone()
        else {
            return;
        };

        let total_elapsed = accumulated_secs.saturating_add(now.saturating_sub(last_resumed_at));
        let remaining_secs = if ends_at > 0 {
            ends_at.saturating_sub(now)
        } else {
            0
        };
        self.session = SessionState::FlowPaused {
            flow_id: flow_id.clone(),
            profile_id: profile_id.clone(),
            started_at,
            remaining_secs,
            planned_secs,
            accumulated_secs: total_elapsed,
            flow_cycle_count,
            allow_apps_once,
            strict_allowed_only,
        };
        // Lift enforcement while paused
        self.clear_enforcement_tasks();
        self.in_flight_close.clear();
        self.ignored_close_hwnds.clear();
        save_session(&self.data_dir, &self.session, now);
        stats::save_active_checkpoint(
            &self.data_dir,
            &ActiveFlowCheckpoint {
                flow_id,
                profile_id,
                started_at,
                planned_secs,
                elapsed_secs: total_elapsed,
                local_date: format_local_date(started_at),
                local_hour: local_hour(started_at),
            },
        );
        log::info("flow_paused", None, &format!("elapsed={}s", total_elapsed));
        self.refresh_tray();
    }

    fn resume_flow(&mut self) {
        let now = unix_seconds_now();
        let SessionState::FlowPaused {
            flow_id,
            profile_id,
            started_at,
            remaining_secs,
            planned_secs,
            accumulated_secs,
            flow_cycle_count,
            allow_apps_once,
            strict_allowed_only,
        } = self.session.clone()
        else {
            return;
        };

        let ends_at = if remaining_secs > 0 {
            now + remaining_secs
        } else {
            0
        };
        self.session = SessionState::FlowRunning {
            flow_id,
            profile_id,
            started_at,
            last_resumed_at: now,
            ends_at,
            planned_secs,
            accumulated_secs,
            flow_cycle_count,
            allow_apps_once,
            strict_allowed_only,
        };
        save_session(&self.data_dir, &self.session, now);
        log::info("flow_resumed", None, &format!("remaining={}s", remaining_secs));
        self.refresh_tray();
        self.run_sweep(true);
    }

    fn reset_flow(&mut self) {
        let now = unix_seconds_now();
        match self.session.clone() {
            SessionState::FlowRunning {
                profile_id,
                planned_secs,
                flow_cycle_count,
                allow_apps_once,
                strict_allowed_only,
                ..
            }
            | SessionState::FlowPaused {
                profile_id,
                planned_secs,
                flow_cycle_count,
                allow_apps_once,
                strict_allowed_only,
                ..
            } => {
                let ends_at = if planned_secs > 0 { now + planned_secs } else { 0 };
                let flow_id = format!("flow_{}_{}", now, std::process::id());
                self.session = SessionState::FlowRunning {
                    flow_id: flow_id.clone(),
                    profile_id: profile_id.clone(),
                    started_at: now,
                    last_resumed_at: now,
                    ends_at,
                    planned_secs,
                    accumulated_secs: 0,
                    flow_cycle_count,
                    allow_apps_once,
                    strict_allowed_only,
                };
                save_session(&self.data_dir, &self.session, now);
                stats::save_active_checkpoint(
                    &self.data_dir,
                    &ActiveFlowCheckpoint {
                        flow_id,
                        profile_id,
                        started_at: now,
                        planned_secs,
                        elapsed_secs: 0,
                        local_date: format_local_date(now),
                        local_hour: local_hour(now),
                    },
                );
                log::info("flow_reset", None, "reset active flow timer");
                self.refresh_tray();
            }
            _ => {}
        }
    }

    fn start_break(&mut self, requested_break_minutes: Option<u32>) {
        let now = unix_seconds_now();
        // Record any running/paused flow elapsed time first, then lift all restrictions.
        let (cycle, pid) = self.finalize_active_flow_to_ledger(now, false);
        let mins = requested_break_minutes.unwrap_or(self.config.session.break_minutes);
        if mins == 0 {
            self.kill_session_and_lift_restrictions();
            return;
        }
        let planned_secs = (mins as u64) * 60;
        self.clear_enforcement_tasks();
        self.in_flight_close.clear();
        self.ignored_close_hwnds.clear();
        self.pending_splash.clear();
        self.waited_brave_hwnds.clear();
        self.sticky.clear();
        self.session_temp_free_apps.clear();
        self.session_strict_allowed_only = false;

        self.session = SessionState::BreakRunning {
            break_id: format!("break_{}_{}", now, std::process::id()),
            profile_id: pid,
            started_at: now,
            ends_at: now + planned_secs,
            planned_secs,
            flow_cycle_count: cycle,
        };
        save_session(&self.data_dir, &self.session, now);
        log::info("break_start", None, &format!("mins={}", mins));
        if self.config.enforcement.toast {
            self.tray.notify(
                "Break started",
                format!("{} minute break — all app restrictions lifted.", mins),
                false,
            );
        }
        self.refresh_tray();
    }

    fn finalize_active_flow_to_ledger(&mut self, now: u64, completed: bool) -> (u32, String) {
        self.record_productive_windows();
        stats::clear_active_checkpoint(&self.data_dir);
        match self.session.clone() {
            SessionState::FlowRunning {
                flow_id,
                profile_id,
                started_at,
                last_resumed_at,
                planned_secs,
                accumulated_secs,
                flow_cycle_count,
                ..
            } => {
                let elapsed = accumulated_secs.saturating_add(now.saturating_sub(last_resumed_at));
                if completed || elapsed >= 10 {
                    stats::append_ledger_record(
                        &self.data_dir,
                        &LedgerRecord {
                            schema_version: LEDGER_SCHEMA_VERSION,
                            id: flow_id.clone(),
                            kind: LedgerKind::Flow,
                            started_at,
                            ended_at: now,
                            duration_secs: elapsed,
                            planned_secs,
                            completed,
                            profile_id: profile_id.clone(),
                            local_date: format_local_date(started_at),
                            local_hour: local_hour(started_at),
                            app: String::new(),
                            reason: String::new(),
                        },
                    );
                }
                let profile_name = self
                    .config
                    .profiles
                    .iter()
                    .find(|p| p.id == profile_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| profile_id.clone());
                self.last_completed_summary = Some(CompletedFlowSummary {
                    flow_id,
                    profile_id: profile_id.clone(),
                    profile_name,
                    started_at,
                    ended_at: now,
                    duration_secs: elapsed,
                    planned_secs,
                    completed,
                    apps_used: self.session_used_apps.values().cloned().collect(),
                    blocks_count: self.session_blocks_count,
                });
                let next_cycle = if completed {
                    (flow_cycle_count + 1) % 4
                } else {
                    flow_cycle_count
                };
                (next_cycle, profile_id)
            }
            SessionState::FlowPaused {
                flow_id,
                profile_id,
                started_at,
                planned_secs,
                accumulated_secs,
                flow_cycle_count,
                ..
            } => {
                if accumulated_secs >= 10 {
                    stats::append_ledger_record(
                        &self.data_dir,
                        &LedgerRecord {
                            schema_version: LEDGER_SCHEMA_VERSION,
                            id: flow_id.clone(),
                            kind: LedgerKind::Flow,
                            started_at,
                            ended_at: now,
                            duration_secs: accumulated_secs,
                            planned_secs,
                            completed,
                            profile_id: profile_id.clone(),
                            local_date: format_local_date(started_at),
                            local_hour: local_hour(started_at),
                            app: String::new(),
                            reason: String::new(),
                        },
                    );
                }
                let profile_name = self
                    .config
                    .profiles
                    .iter()
                    .find(|p| p.id == profile_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| profile_id.clone());
                self.last_completed_summary = Some(CompletedFlowSummary {
                    flow_id,
                    profile_id: profile_id.clone(),
                    profile_name,
                    started_at,
                    ended_at: now,
                    duration_secs: accumulated_secs,
                    planned_secs,
                    completed,
                    apps_used: self.session_used_apps.values().cloned().collect(),
                    blocks_count: self.session_blocks_count,
                });
                (flow_cycle_count, profile_id)
            }
            SessionState::BreakRunning {
                break_id,
                profile_id,
                started_at,
                planned_secs,
                flow_cycle_count,
                ..
            } => {
                let elapsed = now.saturating_sub(started_at);
                if completed || elapsed >= 10 {
                    stats::append_ledger_record(
                        &self.data_dir,
                        &LedgerRecord {
                            schema_version: LEDGER_SCHEMA_VERSION,
                            id: break_id,
                            kind: LedgerKind::Break,
                            started_at,
                            ended_at: now,
                            duration_secs: elapsed,
                            planned_secs,
                            completed,
                            profile_id: profile_id.clone(),
                            local_date: format_local_date(started_at),
                            local_hour: local_hour(started_at),
                            app: String::new(),
                            reason: String::new(),
                        },
                    );
                }
                (flow_cycle_count, profile_id)
            }
            SessionState::Idle { flow_cycle_count } => {
                (flow_cycle_count, self.config.session.active_profile.clone())
            }
        }
    }

    fn kill_session_and_lift_restrictions(&mut self) {
        let now = unix_seconds_now();
        let was_idle = matches!(self.session, SessionState::Idle { .. });
        if let Some(sched_id) = self.active_schedule_id.take() {
            if !was_idle {
                self.dismissed_schedule_key = Some(format!("{}@{}", sched_id, format_local_date(now)));
            }
        }
        let (cycle, pid) = self.finalize_active_flow_to_ledger(now, false);

        self.session = SessionState::Idle {
            flow_cycle_count: cycle,
        };
        self.pending_config = None;
        self.sticky.clear();
        self.clear_enforcement_tasks();
        self.in_flight_close.clear();
        self.ignored_close_hwnds.clear();
        self.pending_splash.clear();
        self.waited_brave_hwnds.clear();
        self.session_temp_free_apps.clear();
        self.session_strict_allowed_only = false;
        save_session(&self.data_dir, &self.session, now);

        if !was_idle {
            log::info("session_killed", None, &format!("profile={} restrictions_removed=true", pid));
            if self.config.enforcement.toast {
                self.tray.notify(
                    "Session ended",
                    "All app restrictions removed.",
                    false,
                );
            }
        }
        self.refresh_tray();
    }

    fn cancel_pending_config(&mut self) -> Result<String, String> {
        if self.pending_config.take().is_some() {
            log::info("pending_config_cancelled", None, "cancelled");
            self.refresh_tray();
            Ok("Pending rule change cancelled".to_string())
        } else {
            Err("No pending countdown".to_string())
        }
    }

    fn switch_profile(&mut self, profile_id: &str) -> Result<String, String> {
        let Some(target) = self.config.profiles.iter().find(|p| p.id == profile_id) else {
            return Err(format!("unknown profile '{}'", profile_id));
        };
        let target_name = target.name.clone();
        self.config.session.active_profile = profile_id.to_string();
        let _ = save_atomic(&self.data_dir, &self.config);
        self.config_mtime = fs::metadata(config_path(&self.data_dir))
            .ok()
            .and_then(|m| m.modified().ok());

        let now = unix_seconds_now();
        self.session_strict_allowed_only = false;
        match &mut self.session {
            SessionState::Idle { .. } => {}
            SessionState::FlowRunning {
                profile_id: p,
                strict_allowed_only,
                ..
            }
            | SessionState::FlowPaused {
                profile_id: p,
                strict_allowed_only,
                ..
            } => {
                *p = profile_id.to_string();
                *strict_allowed_only = false;
                save_session(&self.data_dir, &self.session, now);
            }
            SessionState::BreakRunning { profile_id: p, .. } => {
                *p = profile_id.to_string();
                save_session(&self.data_dir, &self.session, now);
            }
        }
        self.sticky.clear();
        log::info("profile_switched", None, &format!("profile={}", profile_id));

        if self.config.enforcement.toast {
            self.tray.notify(
                format!("Profile: {}", target_name),
                if self.session.is_enforcing() {
                    "Rules updated for active session."
                } else {
                    "Selected for next focus session."
                },
                false,
            );
        }
        self.refresh_tray();
        if self.session.is_enforcing() {
            self.run_sweep(true);
        }
        Ok(format!("Switched to profile {}", target_name))
    }

    fn apply_or_queue_config(&mut self, next: Config) -> Result<(bool, String), String> {
        next.validate()?;

        if self.session.is_enforcing() && self.config.session.cooldown_minutes > 0 {
            let cooldown = self.config.session.cooldown_minutes;
            let apply_at = unix_seconds_now() + (cooldown as u64) * 60;
            self.pending_config = Some(PendingConfigChange {
                config: next,
                apply_at,
            });
            log::info(
                "config_change_queued",
                None,
                &format!("cooldown_min={}", cooldown),
            );
            self.tray.notify(
                "Config change queued",
                format!("New rules apply in {} minute(s). Cancel anytime from tray.", cooldown),
                false,
            );
            self.refresh_tray();
            return Ok((
                true,
                format!("Queued rule change for {} minute cooldown", cooldown),
            ));
        }

        self.commit_config(next)?;
        Ok((false, "Configuration saved and applied".to_string()))
    }

    fn commit_config(&mut self, next: Config) -> Result<(), String> {
        let hotkeys_changed = self.config.hotkeys != next.hotkeys;
        save_atomic(&self.data_dir, &next)?;

        // If the user explicitly allows an app while a strict-picker session is running,
        // fold newly added free/always/slot apps into the live session allowlist cleanly.
        if self.session_strict_allowed_only
            && matches!(
                self.session,
                SessionState::FlowRunning { .. } | SessionState::FlowPaused { .. }
            )
        {
            let prev_free: HashSet<String> = self
                .config
                .free_apps
                .iter()
                .map(|a| normalize_exe_name(a))
                .collect();
            let prev_always: HashSet<String> = self
                .config
                .always_allowed
                .iter()
                .map(|a| normalize_exe_name(a))
                .collect();
            let prev_slot_apps: HashSet<String> = self
                .config
                .active_profile()
                .map(|p| {
                    p.slots
                        .iter()
                        .flat_map(|s| s.apps.iter())
                        .map(|a| normalize_exe_name(a))
                        .collect()
                })
                .unwrap_or_default();

            let mut added = Vec::new();
            for app in &next.free_apps {
                if !prev_free.contains(&normalize_exe_name(app)) {
                    added.push(app.clone());
                }
            }
            for app in &next.always_allowed {
                if !prev_always.contains(&normalize_exe_name(app)) {
                    added.push(app.clone());
                }
            }
            if let Some(profile) = next.active_profile() {
                for slot in &profile.slots {
                    for app in &slot.apps {
                        if !prev_slot_apps.contains(&normalize_exe_name(app)) {
                            added.push(app.clone());
                        }
                    }
                }
            }
            if !added.is_empty() {
                let mut combined = self.session_temp_free_apps.clone();
                combined.extend(added);
                self.session_temp_free_apps = expand_allow_with_aliases(combined);
                self.sync_session_overrides();
                save_session(&self.data_dir, &self.session, unix_seconds_now());
            }
        }

        self.config = next;
        self.config_mtime = fs::metadata(config_path(&self.data_dir))
            .ok()
            .and_then(|m| m.modified().ok());
        self.sticky.clear();

        if hotkeys_changed {
            self.tray.reload_hotkeys();
        }
        self.evaluate_and_arm_schedules();
        self.refresh_tray();
        if self.session.is_enforcing() {
            self.run_sweep(true);
        }
        Ok(())
    }

    fn reload_config_if_modified(&mut self) {
        let path = config_path(&self.data_dir);
        let Ok(meta) = fs::metadata(&path) else {
            return;
        };
        let Ok(mtime) = meta.modified() else {
            return;
        };
        if self.config_mtime == Some(mtime) {
            return;
        }
        self.config_mtime = Some(mtime);
        match load_existing(&self.data_dir) {
            Ok((loaded, _)) => {
                if loaded != self.config {
                    match self.apply_or_queue_config(loaded) {
                        Ok((_, msg)) => log::info("config_reloaded", None, &msg),
                        Err(e) => {
                            log::warn("config_reload_invalid", None, &e);
                            self.tray.notify("Invalid SlotLock config", e, true);
                        }
                    }
                }
            }
            Err(e) => {
                log::warn("config_reload_error", None, &e);
                self.tray.notify("Failed to reload config.json", e, true);
            }
        }
    }

    fn set_autostart(&mut self, enabled: bool) -> Result<(), String> {
        win::set_autostart(enabled)?;
        self.config.session.autostart = enabled;
        let _ = save_atomic(&self.data_dir, &self.config);
        log::info("autostart_toggled", None, &format!("enabled={}", enabled));
        self.refresh_tray();
        Ok(())
    }

    fn handle_timer_tick(&mut self) {
        let now = unix_seconds_now();
        let mut changed = false;

        match self.session.clone() {
            SessionState::FlowRunning {
                flow_id,
                profile_id,
                started_at,
                last_resumed_at,
                ends_at,
                planned_secs,
                accumulated_secs,
                ..
            } => {
                if ends_at > 0 && now >= ends_at {
                    let (next_cycle, pid) = self.finalize_active_flow_to_ledger(now, true);
                    log::info("flow_completed", None, &format!("profile={} cycle={}", pid, next_cycle));
                    // Lift all restrictions and enter break (or idle if break_minutes == 0)
                    if let Some(sched_id) = self.active_schedule_id.take() {
                        self.dismissed_schedule_key =
                            Some(format!("{}@{}", sched_id, format_local_date(now)));
                    }
                    self.clear_enforcement_tasks();
                    self.in_flight_close.clear();
                    self.ignored_close_hwnds.clear();
                    self.pending_splash.clear();
                    self.waited_brave_hwnds.clear();
                    self.sticky.clear();
                    self.session_temp_free_apps.clear();
                    self.session_strict_allowed_only = false;

                    if self.config.session.break_minutes > 0 {
                        let b_secs = (self.config.session.break_minutes as u64) * 60;
                        self.session = SessionState::BreakRunning {
                            break_id: format!("break_{}_{}", now, std::process::id()),
                            profile_id: pid,
                            started_at: now,
                            ends_at: now + b_secs,
                            planned_secs: b_secs,
                            flow_cycle_count: next_cycle,
                        };
                        if self.config.enforcement.toast {
                            self.tray.notify(
                                "Flow complete!",
                                format!(
                                    "{}m break started — all app restrictions lifted.",
                                    self.config.session.break_minutes
                                ),
                                false,
                            );
                        }
                    } else {
                        self.session = SessionState::Idle {
                            flow_cycle_count: next_cycle,
                        };
                        if self.config.enforcement.toast {
                            self.tray.notify(
                                "Flow complete!",
                                "Session finished — all app restrictions removed.",
                                false,
                            );
                        }
                    }
                    save_session(&self.data_dir, &self.session, now);
                    self.refresh_tray();
                    self.evaluate_and_arm_schedules();
                    return;
                }

                // Sweep on every 1-second tick as a fallback for slow-initializing apps, plus periodic checkpoints.
                let elapsed = accumulated_secs.saturating_add(now.saturating_sub(last_resumed_at));
                if !self.config.enforcement.dry_run {
                    self.run_sweep(false);
                }
                if elapsed > 0 && elapsed % 15 == 0 {
                    self.record_productive_windows();
                }
                if elapsed > 0 && elapsed % 30 == 0 {
                    stats::save_active_checkpoint(
                        &self.data_dir,
                        &ActiveFlowCheckpoint {
                            flow_id,
                            profile_id,
                            started_at,
                            planned_secs,
                            elapsed_secs: elapsed,
                            local_date: format_local_date(started_at),
                            local_hour: local_hour(started_at),
                        },
                    );
                }
                changed = true;
            }
            SessionState::BreakRunning { ends_at, .. } => {
                if now >= ends_at {
                    let (cycle, _) = self.finalize_active_flow_to_ledger(now, true);
                    self.session = SessionState::Idle {
                        flow_cycle_count: cycle,
                    };
                    save_session(&self.data_dir, &self.session, now);
                    if self.config.enforcement.toast {
                        self.tray.notify(
                            "Break finished",
                            "Ready to start your next Flow.",
                            false,
                        );
                    }
                    self.refresh_tray();
                    self.evaluate_and_arm_schedules();
                    return;
                }
                changed = true;
            }
            _ => {}
        }

        if let Some(pending) = self.pending_config.clone() {
            if now >= pending.apply_at {
                self.pending_config = None;
                if let Err(e) = self.commit_config(pending.config) {
                    log::error("pending_config_apply_failed", None, &e);
                } else {
                    self.tray.notify("Config updated", "Queued rule changes are now active.", false);
                }
                return;
            }
            changed = true;
        }

        if changed {
            self.refresh_tray();
        }
    }

    fn run_sweep(&mut self, stagger: bool) {
        self.run_sweep_with_preferences(stagger, &[]);
    }

    fn run_sweep_with_preferences(&mut self, stagger: bool, preferred_hwnds: &[isize]) {
        let mut windows = win::enumerate_windows();
        // Reverse EnumWindows z-order (front-to-back) so oldest/bottom windows are evaluated first
        // when cleaning up pre-existing windows (Build Plan §3).
        windows.reverse();

        if let Some(profile) = self.config.active_profile() {
            let live = LiveState::from_windows(&windows);
            self.sticky.sync_live(profile, &live, self.now_ms());
        }

        let actions = plan_sweep_with_mode(
            &self.config,
            self.session.is_enforcing(),
            &windows,
            preferred_hwnds,
            &self.session_temp_free_apps,
            self.session_strict_allowed_only,
        );
        for (idx, action) in actions.into_iter().enumerate() {
            if self.in_flight_close.contains(&action.hwnd)
                || self.waited_brave_hwnds.contains(&action.hwnd)
                || self.ignored_close_hwnds.contains(&action.hwnd)
            {
                continue;
            }
            if stagger && idx > 0 {
                self.schedule_task(
                    (idx as u64) * 350,
                    TaskKind::StaggeredSweep {
                        hwnd: action.hwnd,
                        app_name: action.app_name,
                        exe_path: action.exe_path,
                        reason: action.reason,
                    },
                );
            } else {
                self.enforce_denial(
                    action.hwnd,
                    &action.app_name,
                    action.exe_path.as_deref(),
                    &action.reason,
                );
            }
        }
    }

    fn schedule_splash_recheck(&mut self, hwnd_raw: isize, splash_retries_left: Option<u8>) {
        let next_retries = match splash_retries_left {
            None => {
                if !self.pending_splash.insert(hwnd_raw) {
                    return;
                }
                SPLASH_MAX_RETRIES
            }
            Some(r) if r > 0 => r - 1,
            Some(_) => return,
        };
        self.schedule_task(
            SPLASH_DELAY_MS,
            TaskKind::RecheckSplash {
                hwnd: hwnd_raw,
                retries_left: next_retries,
            },
        );
    }

    fn handle_win_event(&mut self, event: u32, hwnd_raw: isize, splash_retries_left: Option<u8>) {
        if !self.session.is_enforcing() {
            return;
        }
        // Only wake on title changes when the window was previously seen cloaked/untitled.
        if !should_process_win_event(
            event,
            self.pending_splash.contains(&hwnd_raw),
            self.is_hwnd_suppressed(hwnd_raw),
        ) {
            return;
        }
        let hwnd = win::hwnd_from_isize(hwnd_raw);
        let (is_real, maybe_pending) = win::inspect_window_flags(hwnd);
        if !is_real {
            if maybe_pending {
                self.schedule_splash_recheck(hwnd_raw, splash_retries_left);
            } else {
                self.pending_splash.remove(&hwnd_raw);
            }
            return;
        }

        let Some((exe_name, exe_path)) = win::resolve_window_exe(hwnd) else {
            self.schedule_splash_recheck(hwnd_raw, splash_retries_left);
            return;
        };
        self.pending_splash.remove(&hwnd_raw);

        // Fast-path protected system/Docker/devtool windows without expensive desktop enumeration.
        if is_protected_system_or_devtool(&exe_name, Some(&exe_path))
            || is_always_allowed(&self.config, &exe_name)
        {
            self.record_allowed_window_app(&exe_name, Some(&exe_path));
            return;
        }

        // Fast-path explicit picker mode without enumerating desktop windows.
        if self.session_strict_allowed_only {
            let norm = normalize_exe_name(&exe_name);
            let allowed = self
                .session_temp_free_apps
                .iter()
                .any(|a| normalize_exe_name(a) == norm);
            if allowed {
                self.record_allowed_window_app(&exe_name, Some(&exe_path));
            } else if !self.is_hwnd_suppressed(hwnd_raw) {
                self.enforce_denial(hwnd_raw, &exe_name, Some(&exe_path), &Reason::NotInProfile);
            }
            return;
        }

        let windows = win::enumerate_windows();
        let live = LiveState::from_windows(&windows);
        let now_ms = self.now_ms();
        if let Some(profile) = self.config.active_profile() {
            self.sticky.sync_live(profile, &live, now_ms);
        }

        let app = AppRef {
            name: exe_name.clone(),
            path: Some(exe_path.clone()),
        };
        match decide_with_mode(
            &self.config,
            true,
            &live,
            Some(&self.sticky),
            now_ms,
            &app,
            Some(hwnd_raw),
            &self.session_temp_free_apps,
            self.session_strict_allowed_only,
        ) {
            Decision::Allow => {
                self.record_allowed_window_app(&exe_name, Some(&exe_path));
                if let Some(profile) = self.config.active_profile() {
                    self.sticky.sync_live(profile, &live, now_ms);
                }
            }
            Decision::Deny(reason) => {
                if self.is_hwnd_suppressed(hwnd_raw) {
                    return;
                }
                // Wait 1.5s if Brave extension is connected so it can merge tabs before daemon closes extra window.
                if normalize_exe_name(&exe_name) == "brave.exe"
                    && matches!(reason, Reason::WindowLimit { .. })
                    && self.extension_connected_recently(Instant::now())
                    && self.waited_brave_hwnds.insert(hwnd_raw)
                {
                    self.schedule_task(
                        BRAVE_EXTENSION_MERGE_WAIT_MS,
                        TaskKind::EnforceBraveAfterMerge { hwnd: hwnd_raw },
                    );
                    return;
                }

                self.enforce_denial(hwnd_raw, &exe_name, Some(&exe_path), &reason);
            }
        }
    }

    fn is_hwnd_suppressed(&self, hwnd_raw: isize) -> bool {
        self.in_flight_close.contains(&hwnd_raw)
            || self.waited_brave_hwnds.contains(&hwnd_raw)
            || self.ignored_close_hwnds.contains(&hwnd_raw)
    }

    fn enforce_denial(
        &mut self,
        hwnd_raw: isize,
        app_name: &str,
        exe_path: Option<&str>,
        reason: &Reason,
    ) {
        if !self.session.is_enforcing()
            || is_protected_from_kill(&self.config, &self.session_temp_free_apps, app_name, exe_path)
        {
            return;
        }
        if !self.config.enforcement.dry_run && !win::is_window_alive(hwnd_raw) {
            return;
        }
        let profile_name = self
            .config
            .active_profile()
            .map(|p| p.name.as_str())
            .unwrap_or("Focus");
        let desc = reason.describe(app_name, profile_name);
        let now = unix_seconds_now();
        self.session_blocks_count = self.session_blocks_count.saturating_add(1);

        stats::append_ledger_record(
            &self.data_dir,
            &LedgerRecord {
                schema_version: LEDGER_SCHEMA_VERSION,
                id: format!("blk_{}_{}", now, hwnd_raw),
                kind: LedgerKind::Block,
                started_at: now,
                ended_at: now,
                duration_secs: 0,
                planned_secs: 0,
                completed: false,
                profile_id: self.config.session.active_profile.clone(),
                local_date: format_local_date(now),
                local_hour: local_hour(now),
                app: app_name.to_string(),
                reason: reason.code().to_string(),
            },
        );

        if self.config.enforcement.dry_run {
            log::info("decision_dry_run", Some(app_name), &format!("reason={}", reason.code()));
            if self.config.enforcement.toast {
                self.tray.notify(format!("Dry-run: {}", app_name), desc, false);
            }
            return;
        }

        if !win::is_window_alive(hwnd_raw) {
            return;
        }

        // When hard_kill is enabled and the entire app is rejected (NotInProfile / SlotTaken),
        // terminate all processes of that exe immediately so background helpers/tray don't keep eating RAM.
        if self.config.enforcement.hard_kill
            && !matches!(reason, Reason::WindowLimit { .. })
            && !is_protected_from_kill(&self.config, &self.session_temp_free_apps, app_name, exe_path)
        {
            let killed = win::kill_processes_by_exe(app_name);
            if killed > 0 {
                log::info(
                    "process_killed",
                    Some(app_name),
                    &format!("reason={} count={}", reason.code(), killed),
                );
                if self.config.enforcement.toast {
                    self.tray.notify(format!("Killed {}", app_name), desc, true);
                }
                return;
            }
        }

        self.in_flight_close.insert(hwnd_raw);
        match win::send_wm_close(hwnd_raw) {
            Ok(()) => {
                log::info("window_closed", Some(app_name), &format!("reason={}", reason.code()));
                if self.config.enforcement.toast {
                    self.tray.notify(format!("Closed {}", app_name), desc, true);
                }
                self.schedule_task(
                    self.config.enforcement.grace_ms.max(250),
                    TaskKind::CheckGrace {
                        hwnd: hwnd_raw,
                        app_name: app_name.to_string(),
                        retries_left: 1,
                    },
                );
            }
            Err(e) => {
                self.in_flight_close.remove(&hwnd_raw);
                log::warn("close_failed", Some(app_name), &e);
            }
        }
    }

    fn process_due_tasks(&mut self, now: Instant) {
        let mut remaining = Vec::with_capacity(self.scheduled.len());
        let mut ready = Vec::new();
        for task in self.scheduled.drain(..) {
            if task.due <= now {
                ready.push(task);
            } else {
                remaining.push(task);
            }
        }
        self.scheduled = remaining;

        for task in ready {
            match task.kind {
                TaskKind::RecheckSplash { hwnd, retries_left } => {
                    if retries_left == 0 {
                        self.pending_splash.remove(&hwnd);
                    }
                    self.handle_win_event(0, hwnd, Some(retries_left));
                }
                TaskKind::EnforceBraveAfterMerge { hwnd } => {
                    self.waited_brave_hwnds.remove(&hwnd);
                    if win::is_window_alive(hwnd) {
                        self.handle_win_event(0, hwnd, Some(0));
                    }
                }
                TaskKind::StaggeredSweep {
                    hwnd,
                    app_name,
                    exe_path,
                    reason,
                } => {
                    if self.session.is_enforcing() && win::is_window_alive(hwnd) {
                        self.enforce_denial(hwnd, &app_name, exe_path.as_deref(), &reason);
                    }
                }
                TaskKind::CheckGrace {
                    hwnd,
                    app_name,
                    retries_left,
                } => {
                    if !win::is_window_alive(hwnd) {
                        self.in_flight_close.remove(&hwnd);
                        continue;
                    }
                    if retries_left > 0 {
                        // Retry WM_CLOSE once (PRD §10: unsaved-work prompts stay open)
                        let _ = win::send_wm_close(hwnd);
                        log::info("close_retry", Some(&app_name), "sent second WM_CLOSE");
                        self.schedule_task(
                            self.config.enforcement.grace_ms.max(250),
                            TaskKind::CheckGrace {
                                hwnd,
                                app_name,
                                retries_left: 0,
                            },
                        );
                    } else if self.config.enforcement.hard_kill
                        && !is_always_allowed(&self.config, &app_name)
                    {
                        if terminate_if_single_window_pid(hwnd) {
                            log::warn("hard_kill", Some(&app_name), "terminated unresponsive process");
                        } else {
                            log::warn(
                                "hard_kill_skipped",
                                Some(&app_name),
                                "process hosts multiple windows or denied access",
                            );
                        }
                        self.in_flight_close.remove(&hwnd);
                    } else {
                        log::info(
                            "close_ignored",
                            Some(&app_name),
                            "window remained open after grace",
                        );
                        self.ignored_close_hwnds.insert(hwnd);
                        if self.config.enforcement.toast {
                            self.tray.notify(
                                format!("{} still open", app_name),
                                "Close was ignored (save prompt or elevated window).",
                                true,
                            );
                        }
                        self.in_flight_close.remove(&hwnd);
                    }
                }
                TaskKind::EvaluateSchedules => {
                    self.evaluate_and_arm_schedules();
                }
            }
        }
    }

    fn clear_enforcement_tasks(&mut self) {
        self.scheduled
            .retain(|t| matches!(t.kind, TaskKind::EvaluateSchedules));
    }

    fn evaluate_and_arm_schedules(&mut self) {
        self.scheduled
            .retain(|t| !matches!(t.kind, TaskKind::EvaluateSchedules));

        let now = unix_seconds_now();
        let wd = local_weekday_mon0(now);
        let min_of_day = local_minute_of_day(now);
        let (_, _, _, _, _, sec_of_min) = decompose_local(now);

        if matches!(self.session, SessionState::Idle { .. }) {
            if let Some(rule) = self.config.matching_schedule_at(wd, min_of_day).cloned() {
                let today_key = format!("{}@{}", rule.id, format_local_date(now));
                if self.dismissed_schedule_key.as_deref() != Some(today_key.as_str()) {
                    if let Some(end_min) = parse_hhmm(&rule.end_time) {
                        let remaining_mins = end_min.saturating_sub(min_of_day).max(1);
                        self.active_schedule_id = Some(rule.id.clone());
                        log::info(
                            "schedule_triggered",
                            None,
                            &format!(
                                "schedule={} profile={} remaining_mins={}",
                                rule.id, rule.profile_id, remaining_mins
                            ),
                        );
                        self.start_session_with_preferences(
                            Some(rule.profile_id.clone()),
                            Vec::new(),
                            Vec::new(),
                            Some(remaining_mins),
                            false,
                        );
                    }
                }
            }
        }

        if let Some(delay_secs) = self
            .config
            .next_schedule_start_delay_secs(wd, min_of_day, sec_of_min)
        {
            let clamped_ms = delay_secs.clamp(1, 7 * 86_400) * 1000;
            self.schedule_task(clamped_ms, TaskKind::EvaluateSchedules);
        }
    }
}

fn should_process_win_event(event: u32, is_pending_splash: bool, is_suppressed: bool) -> bool {
    if is_suppressed {
        return false;
    }
    if event == EVENT_OBJECT_NAMECHANGE && !is_pending_splash {
        return false;
    }
    true
}

fn is_always_allowed(config: &Config, app_name: &str) -> bool {
    let norm = normalize_exe_name(app_name);
    config
        .always_allowed
        .iter()
        .any(|a| normalize_exe_name(a) == norm)
}

fn is_protected_from_kill(
    config: &Config,
    session_free: &[String],
    app_name: &str,
    exe_path: Option<&str>,
) -> bool {
    let norm = normalize_exe_name(app_name);
    is_protected_system_or_devtool(app_name, exe_path)
        || is_always_allowed(config, app_name)
        || config.free_apps.iter().any(|a| normalize_exe_name(a) == norm)
        || session_free.iter().any(|a| normalize_exe_name(a) == norm)
}

fn terminate_if_single_window_pid(hwnd_raw: isize) -> bool {
    let hwnd = win::hwnd_from_isize(hwnd_raw);
    let mut target_pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut target_pid));
    }
    if target_pid == 0 || target_pid == std::process::id() {
        return false;
    }

    // Safety guard: never hard-kill a shared host process if other real windows share the same PID.
    let mut same_pid_windows = 0usize;
    for w in win::enumerate_windows() {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(win::hwnd_from_isize(w.hwnd), Some(&mut pid));
        }
        if pid == target_pid {
            same_pid_windows += 1;
        }
    }
    if same_pid_windows > 1 {
        return false;
    }

    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, target_pid) else {
            return false;
        };
        let ok = TerminateProcess(handle, 1).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        ok
    }
}

/// Starts a lightweight pipe bridge mapping `PipeCommand` into `WorkerEvent::Pipe`.
pub fn forward_pipe_commands(pipe_rx: Receiver<PipeCommand>, worker_tx: Sender<WorkerEvent>) {
    std::thread::Builder::new()
        .name("slotlock-pipe-fwd".to_string())
        .spawn(move || {
            while let Ok(cmd) = pipe_rx.recv() {
                if worker_tx.send(WorkerEvent::Pipe(cmd)).is_err() {
                    break;
                }
            }
        })
        .expect("failed to spawn pipe forwarder");
}

pub fn forward_tray_actions(tray_rx: Receiver<TrayAction>, worker_tx: Sender<WorkerEvent>) {
    std::thread::Builder::new()
        .name("slotlock-tray-fwd".to_string())
        .spawn(move || {
            while let Ok(act) = tray_rx.recv() {
                if worker_tx.send(WorkerEvent::Tray(act)).is_err() {
                    break;
                }
            }
        })
        .expect("failed to spawn tray forwarder");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alias_expansion_adds_launcher_siblings_and_deduplicates() {
        let expanded = expand_allow_with_aliases(vec![
            "wt.exe".to_string(),
            "MPC-HC64.exe".to_string(),
            "mpc-hc64.exe".to_string(),
            "WhatsApp.Root.exe".to_string(),
        ]);
        assert!(expanded.iter().any(|a| a.eq_ignore_ascii_case("wt.exe")));
        assert!(expanded
            .iter()
            .any(|a| a.eq_ignore_ascii_case("windowsterminal.exe")));
        assert!(expanded.iter().any(|a| a.eq_ignore_ascii_case("whatsapp.exe")));
        assert!(expanded
            .iter()
            .any(|a| a.eq_ignore_ascii_case("whatsapp.root.exe")));
        assert_eq!(
            expanded
                .iter()
                .filter(|a| a.eq_ignore_ascii_case("mpc-hc64.exe"))
                .count(),
            1
        );
    }

    #[test]
    fn namechange_event_only_wakes_pending_splash_windows() {
        let namechange = EVENT_OBJECT_NAMECHANGE;
        assert!(!should_process_win_event(namechange, false, false));
        assert!(should_process_win_event(namechange, true, false));
        assert!(!should_process_win_event(namechange, true, true));
        assert!(should_process_win_event(0, false, false));
        assert!(!should_process_win_event(0, false, true));
    }

    #[test]
    fn splash_retry_budget_covers_startup_window() {
        assert!(SPLASH_DELAY_MS <= 300);
        let total_window_ms = SPLASH_DELAY_MS * (u64::from(SPLASH_MAX_RETRIES) + 1);
        assert!(total_window_ms >= 2500);
    }
}
