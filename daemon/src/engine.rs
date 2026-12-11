use crate::config::{normalize_exe_name, Config, Profile, DEFAULT_SLOT_RELEASE_GRACE_MS};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRef {
    pub name: String,
    pub path: Option<String>,
}

impl AppRef {
    #[cfg(test)]
    pub fn from_name(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            path: None,
        }
    }

    pub fn normalized(&self) -> String {
        normalize_exe_name(&self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub app: AppRef,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny(Reason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    NotInProfile,
    SlotTaken { slot: String, by: String },
    WindowLimit { slot: String, max: u32 },
}

impl Reason {
    pub fn code(&self) -> &'static str {
        match self {
            Reason::NotInProfile => "not_in_profile",
            Reason::SlotTaken { .. } => "slot_taken",
            Reason::WindowLimit { .. } => "window_limit",
        }
    }

    pub fn describe(&self, app_name: &str, profile_name: &str) -> String {
        match self {
            Reason::NotInProfile => {
                format!("{} is not permitted in {} profile", app_name, profile_name)
            }
            Reason::SlotTaken { slot, by } => {
                format!("Slot {} is used by {}", slot, by)
            }
            Reason::WindowLimit { slot, max } => {
                format!(
                    "{} exceeded max {} window(s) in slot {}",
                    app_name, max, slot
                )
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LiveState {
    /// Map from normalized lowercase exe name -> open window handles (excluding the candidate when checking a new window, or full list).
    pub windows_by_app: HashMap<String, Vec<isize>>,
    /// Display name map for nice user messages (normalized -> original casing).
    pub display_names: HashMap<String, String>,
}

impl LiveState {
    pub fn from_windows(windows: &[WindowInfo]) -> Self {
        let mut state = Self::default();
        for w in windows {
            let norm = w.app.normalized();
            if norm.is_empty() {
                continue;
            }
            state
                .display_names
                .entry(norm.clone())
                .or_insert_with(|| w.app.name.clone());
            state.windows_by_app.entry(norm).or_default().push(w.hwnd);
        }
        state
    }

    pub fn count_other_windows(&self, norm_app: &str, exclude_hwnd: Option<isize>) -> usize {
        self.windows_by_app
            .get(norm_app)
            .map(|list| match exclude_hwnd {
                Some(ex) => list.iter().filter(|&&h| h != ex).count(),
                None => list.len(),
            })
            .unwrap_or(0)
    }

    pub fn has_live_window(&self, norm_app: &str, exclude_hwnd: Option<isize>) -> bool {
        self.count_other_windows(norm_app, exclude_hwnd) > 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StickyHold {
    norm_app: String,
    display_name: String,
    last_seen_ms: u64,
}

/// Tracks the 2-second grace window before a closed app's slot can be taken by another app.
#[derive(Debug, Clone, Default)]
pub struct SlotStickyTracker {
    holds: HashMap<(String, String), StickyHold>,
    release_grace_ms: u64,
}

impl SlotStickyTracker {
    pub fn new(release_grace_ms: u64) -> Self {
        Self {
            holds: HashMap::new(),
            release_grace_ms,
        }
    }

    pub fn default_grace() -> Self {
        Self::new(DEFAULT_SLOT_RELEASE_GRACE_MS)
    }

    pub fn clear(&mut self) {
        self.holds.clear();
    }

    /// Refreshes occupancy timestamps from current live windows and expires stale holds.
    pub fn sync_live(&mut self, profile: &Profile, live: &LiveState, now_ms: u64) {
        for slot in &profile.slots {
            let key = (profile.id.clone(), slot.name.clone());
            let mut live_app: Option<(String, String)> = None;
            for candidate in &slot.apps {
                let norm = normalize_exe_name(candidate);
                if live.has_live_window(&norm, None) {
                    let display = live
                        .display_names
                        .get(&norm)
                        .cloned()
                        .unwrap_or_else(|| candidate.clone());
                    live_app = Some((norm, display));
                    break;
                }
            }

            if let Some((norm_app, display_name)) = live_app {
                self.holds.insert(
                    key,
                    StickyHold {
                        norm_app,
                        display_name,
                        last_seen_ms: now_ms,
                    },
                );
            } else if let Some(existing) = self.holds.get(&key) {
                if now_ms.saturating_sub(existing.last_seen_ms) >= self.release_grace_ms {
                    self.holds.remove(&key);
                }
            }
        }
    }

    fn active_hold(&self, profile_id: &str, slot_name: &str, now_ms: u64) -> Option<&StickyHold> {
        let hold = self
            .holds
            .get(&(profile_id.to_string(), slot_name.to_string()))?;
        if now_ms.saturating_sub(hold.last_seen_ms) < self.release_grace_ms {
            Some(hold)
        } else {
            None
        }
    }
}

fn contains_exe(list: &[String], norm_exe: &str) -> bool {
    list.iter().any(|entry| normalize_exe_name(entry) == norm_exe)
}

const PROTECTED_EXES: &[&str] = &[
    // OS shell & accessibility hosts
    "explorer.exe",
    "taskmgr.exe",
    "systemsettings.exe",
    "applicationframehost.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellhost.exe",
    "textinputhost.exe",
    "runtimebroker.exe",
    "smartscreen.exe",
    "sihost.exe",
    "securityhealthsystray.exe",
    "crossdeviceresume.exe",
    "appactions.exe",
    // SlotLock & embedded WebView2
    "slotlock.exe",
    "slotlock-ui.exe",
    "msedgewebview2.exe",
    // Shells, build helpers, dev runtimes, databases, containers, productivity launchers
    "agy.exe",
    "conhost.exe",
    "openconsole.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "winpty-agent.exe",
    "node.exe",
    "npm.exe",
    "pnpm.exe",
    "bun.exe",
    "deno.exe",
    "python.exe",
    "pythonw.exe",
    "uv.exe",
    "cargo.exe",
    "rustc.exe",
    "rustup.exe",
    "rust-analyzer.exe",
    "go.exe",
    "git.exe",
    "ssh.exe",
    "ssh-agent.exe",
    "gh.exe",
    "java.exe",
    "javaw.exe",
    "dotnet.exe",
    "msbuild.exe",
    "adb.exe",
    "qemu-system-x86_64.exe",
    "emulator.exe",
    "postgres.exe",
    "pg_ctl.exe",
    "mysqld.exe",
    "mongod.exe",
    "redis-server.exe",
    "ollama.exe",
    "ollama app.exe",
    "kubectl.exe",
    "containerd-shim-runhcs-v1.exe",
    "raycast.exe",
    "powertoys.exe",
];

/// Built-in safeguard ensuring Docker, WSL, OS hosts, and core dev toolchains are NEVER blocked or killed.
pub fn is_protected_system_or_devtool(exe_name: &str, exe_path: Option<&str>) -> bool {
    let norm = normalize_exe_name(exe_name);
    if norm.is_empty() {
        return false;
    }
    if PROTECTED_EXES.contains(&norm.as_str()) {
        return true;
    }
    if norm.starts_with("com.docker.")
        || norm.starts_with("docker")
        || norm.starts_with("wsl")
        || norm.starts_with("vmmem")
        || norm.starts_with("powertoys.")
    {
        return true;
    }
    if let Some(path) = exe_path {
        let lower = path.to_ascii_lowercase().replace('/', "\\");
        if lower.contains("\\program files\\docker\\")
            || lower.contains("\\docker\\docker\\")
            || lower.contains("\\programs\\slotlock\\")
        {
            return true;
        }
    }
    false
}

/// Pure 6-step decision function matching PRD §9 without Win32 calls.
/// `candidate_hwnd`: pass `Some(hwnd)` when evaluating a specific window already present in `live`
/// so it is not double-counted against `max_windows`.
#[cfg(test)]
pub fn decide(
    config: &Config,
    session_active: bool,
    live: &LiveState,
    sticky: Option<&SlotStickyTracker>,
    now_ms: u64,
    app: &AppRef,
    candidate_hwnd: Option<isize>,
) -> Decision {
    decide_with_overrides(
        config,
        session_active,
        live,
        sticky,
        now_ms,
        app,
        candidate_hwnd,
        &[],
    )
}

/// Decision function supporting per-session temporary allowlisted apps chosen in the picker modal.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn decide_with_overrides(
    config: &Config,
    session_active: bool,
    live: &LiveState,
    sticky: Option<&SlotStickyTracker>,
    now_ms: u64,
    app: &AppRef,
    candidate_hwnd: Option<isize>,
    session_free_apps: &[String],
) -> Decision {
    decide_with_mode(
        config,
        session_active,
        live,
        sticky,
        now_ms,
        app,
        candidate_hwnd,
        session_free_apps,
        false,
    )
}

/// Decision function supporting explicit strict-allow mode (when the user chooses exact allowed
/// apps in the Session Picker and expects all deselected user apps to close).
#[allow(clippy::too_many_arguments)]
pub fn decide_with_mode(
    config: &Config,
    session_active: bool,
    live: &LiveState,
    sticky: Option<&SlotStickyTracker>,
    now_ms: u64,
    app: &AppRef,
    candidate_hwnd: Option<isize>,
    session_free_apps: &[String],
    strict_allowed_only: bool,
) -> Decision {
    let norm = app.normalized();
    if norm.is_empty() {
        return Decision::Allow;
    }

    // 1. Always protect Docker/devtools/system essentials, plus user's explicit session allowlist.
    if is_protected_system_or_devtool(&app.name, app.path.as_deref())
        || contains_exe(&config.always_allowed, &norm)
        || contains_exe(session_free_apps, &norm)
    {
        return Decision::Allow;
    }

    // 2. Inactive session allows everything
    if !session_active {
        return Decision::Allow;
    }

    // When started via explicit picker selection, anything NOT checked by the user closes.
    if strict_allowed_only {
        return Decision::Deny(Reason::NotInProfile);
    }

    if contains_exe(&config.free_apps, &norm) {
        return Decision::Allow;
    }

    let Some(profile) = config.active_profile() else {
        return Decision::Deny(Reason::NotInProfile);
    };

    // 3. Find slot listing this app
    let Some(slot) = profile
        .slots
        .iter()
        .find(|s| contains_exe(&s.apps, &norm))
    else {
        return Decision::Deny(Reason::NotInProfile);
    };

    // 4. Check if slot is occupied by a different app (live or sticky within grace period)
    for other_entry in &slot.apps {
        let other_norm = normalize_exe_name(other_entry);
        if other_norm == norm {
            continue;
        }
        if live.has_live_window(&other_norm, candidate_hwnd) {
            let by = live
                .display_names
                .get(&other_norm)
                .cloned()
                .unwrap_or_else(|| other_entry.clone());
            return Decision::Deny(Reason::SlotTaken {
                slot: slot.name.clone(),
                by,
            });
        }
    }

    if let Some(tracker) = sticky {
        if let Some(hold) = tracker.active_hold(&profile.id, &slot.name, now_ms) {
            if hold.norm_app != norm {
                return Decision::Deny(Reason::SlotTaken {
                    slot: slot.name.clone(),
                    by: hold.display_name.clone(),
                });
            }
        }
    }

    // 5. Same app already at max_windows
    let existing_count = live.count_other_windows(&norm, candidate_hwnd);
    if existing_count >= slot.max_windows as usize {
        return Decision::Deny(Reason::WindowLimit {
            slot: slot.name.clone(),
            max: slot.max_windows,
        });
    }

    // 6. Allowed
    Decision::Allow
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweepAction {
    pub hwnd: isize,
    pub app_name: String,
    pub exe_path: Option<String>,
    pub reason: Reason,
}

/// Plans enforcement actions across currently open windows when a session starts or profile switches.
/// Evaluates windows in iteration order (caller orders oldest-first or newest-first) and keeps
/// permitted slots filled deterministically.
#[cfg(test)]
pub fn plan_sweep(
    config: &Config,
    session_active: bool,
    windows: &[WindowInfo],
) -> Vec<SweepAction> {
    plan_sweep_with_preferences(config, session_active, windows, &[], &[])
}

/// Plans enforcement actions across currently open windows, prioritizing user-selected `preferred_hwnds`
/// first so exact windows selected in the session picker keep their slots over duplicates.
#[cfg(test)]
pub fn plan_sweep_with_preferences(
    config: &Config,
    session_active: bool,
    windows: &[WindowInfo],
    preferred_hwnds: &[isize],
    session_free_apps: &[String],
) -> Vec<SweepAction> {
    plan_sweep_with_mode(
        config,
        session_active,
        windows,
        preferred_hwnds,
        session_free_apps,
        false,
    )
}

pub fn plan_sweep_with_mode(
    config: &Config,
    session_active: bool,
    windows: &[WindowInfo],
    preferred_hwnds: &[isize],
    session_free_apps: &[String],
    strict_allowed_only: bool,
) -> Vec<SweepAction> {
    if !session_active {
        return Vec::new();
    }
    let preferred_set: HashSet<isize> = preferred_hwnds.iter().copied().collect();
    let mut ordered: Vec<&WindowInfo> = Vec::with_capacity(windows.len());
    for hw in preferred_hwnds {
        if let Some(w) = windows.iter().find(|w| w.hwnd == *hw) {
            ordered.push(w);
        }
    }
    for w in windows {
        if !preferred_set.contains(&w.hwnd) {
            ordered.push(w);
        }
    }

    let mut actions = Vec::new();
    let mut accepted = LiveState::default();
    let mut seen_hwnds = HashSet::new();

    for win in ordered {
        if !seen_hwnds.insert(win.hwnd) {
            continue;
        }
        match decide_with_mode(
            config,
            true,
            &accepted,
            None,
            0,
            &win.app,
            None,
            session_free_apps,
            strict_allowed_only,
        ) {
            Decision::Allow => {
                let norm = win.app.normalized();
                if !norm.is_empty() {
                    accepted
                        .display_names
                        .entry(norm.clone())
                        .or_insert_with(|| win.app.name.clone());
                    accepted.windows_by_app.entry(norm).or_default().push(win.hwnd);
                }
            }
            Decision::Deny(reason) => {
                actions.push(SweepAction {
                    hwnd: win.hwnd,
                    app_name: win.app.name.clone(),
                    exe_path: win.app.path.clone(),
                    reason,
                });
            }
        }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(hwnd: isize, name: &str) -> WindowInfo {
        WindowInfo {
            hwnd,
            app: AppRef::from_name(name),
            title: format!("{} - Window {}", name, hwnd),
        }
    }

    #[test]
    fn allows_always_allowed_apps_during_session() {
        let cfg = Config::default();
        let live = LiveState::default();
        for name in ["Explorer.EXE", "Taskmgr.exe", "SystemSettings.exe", "slotlock.exe", "slotlock-ui.exe"] {
            assert_eq!(
                decide(&cfg, true, &live, None, 0, &AppRef::from_name(name), None),
                Decision::Allow
            );
        }
    }

    #[test]
    fn allows_free_apps_during_session() {
        let cfg = Config::default();
        let live = LiveState::default();
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("Spotify.exe"), None),
            Decision::Allow
        );
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("CalculatorApp.exe"), None),
            Decision::Allow
        );
    }

    #[test]
    fn allows_everything_when_session_idle() {
        let cfg = Config::default();
        let live = LiveState::from_windows(&[win(1, "Code.exe")]);
        assert_eq!(
            decide(&cfg, false, &live, None, 0, &AppRef::from_name("notepad.exe"), None),
            Decision::Allow
        );
        assert_eq!(
            decide(&cfg, false, &live, None, 0, &AppRef::from_name("Antigravity IDE.exe"), None),
            Decision::Allow
        );
    }

    #[test]
    fn allows_editor_into_empty_slot() {
        let cfg = Config::default();
        let live = LiveState::default();
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("Code.exe"), None),
            Decision::Allow
        );
    }

    #[test]
    fn rejects_second_editor_when_slot_taken() {
        let cfg = Config::default();
        let live = LiveState::from_windows(&[win(10, "Code.exe")]);
        assert_eq!(
            decide(
                &cfg,
                true,
                &live,
                None,
                0,
                &AppRef::from_name("Antigravity IDE.exe"),
                None
            ),
            Decision::Deny(Reason::SlotTaken {
                slot: "Editor".to_string(),
                by: "Code.exe".to_string(),
            })
        );
    }

    #[test]
    fn rejects_same_editor_second_window() {
        let cfg = Config::default();
        let live = LiveState::from_windows(&[win(10, "Code.exe")]);
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("Code.exe"), Some(11)),
            Decision::Deny(Reason::WindowLimit {
                slot: "Editor".to_string(),
                max: 1,
            })
        );
    }

    #[test]
    fn does_not_self_block_existing_single_window() {
        let cfg = Config::default();
        let live = LiveState::from_windows(&[win(10, "Code.exe")]);
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("Code.exe"), Some(10)),
            Decision::Allow
        );
    }

    #[test]
    fn rejects_terminal_when_brave_holds_slot() {
        let cfg = Config::default();
        let live = LiveState::from_windows(&[win(20, "brave.exe")]);
        assert_eq!(
            decide(
                &cfg,
                true,
                &live,
                None,
                0,
                &AppRef::from_name("WindowsTerminal.exe"),
                None
            ),
            Decision::Deny(Reason::SlotTaken {
                slot: "Terminal or Browser".to_string(),
                by: "brave.exe".to_string(),
            })
        );
    }

    #[test]
    fn rejects_brave_when_terminal_holds_slot() {
        let cfg = Config::default();
        let live = LiveState::from_windows(&[win(21, "WindowsTerminal.exe")]);
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("brave.exe"), None),
            Decision::Deny(Reason::SlotTaken {
                slot: "Terminal or Browser".to_string(),
                by: "WindowsTerminal.exe".to_string(),
            })
        );
    }

    #[test]
    fn rejects_unlisted_app() {
        let cfg = Config::default();
        let live = LiveState::default();
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("notepad.exe"), None),
            Decision::Deny(Reason::NotInProfile)
        );
    }

    #[test]
    fn matches_exe_names_case_insensitively() {
        let cfg = Config::default();
        let live = LiveState::from_windows(&[win(10, "code.EXE")]);
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("CODE.exe"), None),
            Decision::Deny(Reason::WindowLimit {
                slot: "Editor".to_string(),
                max: 1,
            })
        );
    }

    #[test]
    fn sticky_hold_blocks_competitor_for_two_seconds_then_releases() {
        let cfg = Config::default();
        let profile = cfg.active_profile().unwrap();
        let mut tracker = SlotStickyTracker::default_grace();

        // At t=1000ms, Brave is open in Slot B
        let live_brave = LiveState::from_windows(&[win(20, "brave.exe")]);
        tracker.sync_live(profile, &live_brave, 1000);

        // At t=2500ms (1500ms after Brave closed), WindowsTerminal is still blocked
        let empty = LiveState::default();
        tracker.sync_live(profile, &empty, 2500);
        assert_eq!(
            decide(
                &cfg,
                true,
                &empty,
                Some(&tracker),
                2500,
                &AppRef::from_name("WindowsTerminal.exe"),
                None
            ),
            Decision::Deny(Reason::SlotTaken {
                slot: "Terminal or Browser".to_string(),
                by: "brave.exe".to_string(),
            })
        );

        // Same app restarting at t=2500ms IS allowed to reclaim its slot
        assert_eq!(
            decide(
                &cfg,
                true,
                &empty,
                Some(&tracker),
                2500,
                &AppRef::from_name("brave.exe"),
                None
            ),
            Decision::Allow
        );

        // At t=3000ms (2000ms elapsed), slot frees and WindowsTerminal is allowed
        tracker.sync_live(profile, &empty, 3000);
        assert_eq!(
            decide(
                &cfg,
                true,
                &empty,
                Some(&tracker),
                3000,
                &AppRef::from_name("WindowsTerminal.exe"),
                None
            ),
            Decision::Allow
        );
    }

    #[test]
    fn profile_switch_changes_allowed_apps() {
        let mut cfg = Config::default();
        let live = LiveState::from_windows(&[win(21, "WindowsTerminal.exe")]);
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("WindowsTerminal.exe"), Some(21)),
            Decision::Allow
        );

        // Switch to Research (Editor + Browser only; WindowsTerminal is unlisted)
        cfg.session.active_profile = "research".to_string();
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("WindowsTerminal.exe"), Some(21)),
            Decision::Deny(Reason::NotInProfile)
        );
    }

    #[test]
    fn sweep_closes_extra_preexisting_apps_deterministically() {
        let cfg = Config::default();
        let windows = vec![
            win(1, "Code.exe"),
            win(2, "Antigravity IDE.exe"),
            win(3, "Code.exe"),
            win(4, "notepad.exe"),
            win(5, "WindowsTerminal.exe"),
            win(6, "brave.exe"),
            win(7, "Spotify.exe"),
        ];
        let actions = plan_sweep(&cfg, true, &windows);
        let closed_hwnds: Vec<isize> = actions.iter().map(|a| a.hwnd).collect();
        assert_eq!(closed_hwnds, vec![2, 3, 4, 6]);
    }

    #[test]
    fn sweep_respects_user_selected_windows_and_temp_free_apps() {
        let cfg = Config::default();
        let windows = vec![
            win(1, "Code.exe"),
            win(2, "Antigravity IDE.exe"),
            win(3, "WindowsTerminal.exe"),
            win(4, "brave.exe"),
            win(5, "Discord.exe"),
        ];
        // User explicitly picked Antigravity (hwnd=2), Brave (hwnd=4), and allowed Discord for this session
        let actions = plan_sweep_with_preferences(
            &cfg,
            true,
            &windows,
            &[2, 4],
            &["Discord.exe".to_string()],
        );
        let closed_hwnds: Vec<isize> = actions.iter().map(|a| a.hwnd).collect();
        assert_eq!(closed_hwnds, vec![1, 3]);
    }

    #[test]
    fn protects_docker_wsl_and_devtools_during_active_session() {
        let cfg = Config::default();
        let live = LiveState::default();
        let protected = [
            AppRef {
                name: "Docker Desktop.exe".to_string(),
                path: Some(r"C:\Program Files\Docker\Docker\frontend\Docker Desktop.exe".to_string()),
            },
            AppRef {
                name: "com.docker.backend.exe".to_string(),
                path: Some(r"C:\Program Files\Docker\Docker\resources\com.docker.backend.exe".to_string()),
            },
            AppRef::from_name("wslservice.exe"),
            AppRef::from_name("node.exe"),
            AppRef::from_name("PowerToys.PowerLauncher.exe"),
            AppRef::from_name("Raycast.exe"),
        ];
        for app in protected {
            assert_eq!(
                decide(&cfg, true, &live, None, 0, &app, None),
                Decision::Allow,
                "expected {} to remain protected",
                app.name
            );
        }
        assert_eq!(
            decide(&cfg, true, &live, None, 0, &AppRef::from_name("Discord.exe"), None),
            Decision::Deny(Reason::NotInProfile)
        );
    }

    #[test]
    fn strict_allowed_only_closes_unchecked_profile_and_free_apps() {
        let cfg = Config::default();
        let windows = vec![
            win(1, "brave.exe"),
            win(2, "Code.exe"),
            win(3, "Spotify.exe"),
            win(4, "Docker Desktop.exe"),
        ];
        let allowed = vec!["brave.exe".to_string()];
        let actions = plan_sweep_with_mode(&cfg, true, &windows, &[1], &allowed, true);
        let closed: Vec<isize> = actions.iter().map(|a| a.hwnd).collect();
        assert_eq!(closed, vec![2, 3]);
    }
}
