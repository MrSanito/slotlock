use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Persisted running/paused session is only resumed if updated within 12 hours.
const RESUME_MAX_AGE_SECS: u64 = 12 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SessionState {
    Idle {
        #[serde(default)]
        flow_cycle_count: u32,
    },
    FlowRunning {
        flow_id: String,
        profile_id: String,
        started_at: u64,
        last_resumed_at: u64,
        ends_at: u64, // 0 means open-ended count-up flow
        planned_secs: u64,
        accumulated_secs: u64,
        #[serde(default)]
        flow_cycle_count: u32,
        #[serde(default)]
        allow_apps_once: Vec<String>,
        #[serde(default)]
        strict_allowed_only: bool,
    },
    FlowPaused {
        flow_id: String,
        profile_id: String,
        started_at: u64,
        remaining_secs: u64,
        planned_secs: u64,
        accumulated_secs: u64,
        #[serde(default)]
        flow_cycle_count: u32,
        #[serde(default)]
        allow_apps_once: Vec<String>,
        #[serde(default)]
        strict_allowed_only: bool,
    },
    BreakRunning {
        break_id: String,
        profile_id: String,
        started_at: u64,
        ends_at: u64,
        planned_secs: u64,
        #[serde(default)]
        flow_cycle_count: u32,
    },
}

impl Default for SessionState {
    fn default() -> Self {
        Self::Idle {
            flow_cycle_count: 0,
        }
    }
}

impl SessionState {
    /// Only active Flow sessions enforce app restrictions.
    /// Idle, Paused, and Breaks have ZERO app restrictions!
    pub fn is_enforcing(&self) -> bool {
        matches!(self, SessionState::FlowRunning { .. })
    }

    pub fn phase_name(&self) -> &'static str {
        match self {
            SessionState::Idle { .. } => "idle",
            SessionState::FlowRunning { .. } => "flow_running",
            SessionState::FlowPaused { .. } => "flow_paused",
            SessionState::BreakRunning { .. } => "break_running",
        }
    }

    pub fn flow_cycle_count(&self) -> u32 {
        match self {
            SessionState::Idle { flow_cycle_count }
            | SessionState::FlowRunning {
                flow_cycle_count, ..
            }
            | SessionState::FlowPaused {
                flow_cycle_count, ..
            }
            | SessionState::BreakRunning {
                flow_cycle_count, ..
            } => *flow_cycle_count,
        }
    }

    pub fn remaining_secs(&self, now_unix: u64) -> Option<u64> {
        match self {
            SessionState::FlowRunning { ends_at, .. } if *ends_at > 0 => {
                Some(ends_at.saturating_sub(now_unix))
            }
            SessionState::FlowPaused { remaining_secs, .. } if *remaining_secs > 0 => {
                Some(*remaining_secs)
            }
            SessionState::BreakRunning { ends_at, .. } => Some(ends_at.saturating_sub(now_unix)),
            _ => None,
        }
    }

    pub fn elapsed_secs(&self, now_unix: u64) -> u64 {
        match self {
            SessionState::Idle { .. } => 0,
            SessionState::FlowRunning {
                accumulated_secs,
                last_resumed_at,
                ..
            } => accumulated_secs.saturating_add(now_unix.saturating_sub(*last_resumed_at)),
            SessionState::FlowPaused {
                accumulated_secs, ..
            } => *accumulated_secs,
            SessionState::BreakRunning { started_at, .. } => now_unix.saturating_sub(*started_at),
        }
    }

    pub fn planned_secs(&self) -> u64 {
        match self {
            SessionState::Idle { .. } => 0,
            SessionState::FlowRunning { planned_secs, .. }
            | SessionState::FlowPaused { planned_secs, .. }
            | SessionState::BreakRunning { planned_secs, .. } => *planned_secs,
        }
    }

    pub fn allowed_overrides(&self) -> (Vec<String>, bool) {
        match self {
            SessionState::FlowRunning {
                allow_apps_once,
                strict_allowed_only,
                ..
            }
            | SessionState::FlowPaused {
                allow_apps_once,
                strict_allowed_only,
                ..
            } => (allow_apps_once.clone(), *strict_allowed_only),
            _ => (Vec::new(), false),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedSession {
    updated_at: u64,
    state: SessionState,
}

#[derive(Debug, Clone)]
pub struct PendingConfigChange {
    pub config: Config,
    pub apply_at: u64,
}

pub fn session_path(dir: &Path) -> PathBuf {
    dir.join("session.json")
}

pub fn load_resumable_session(dir: &Path, now_unix: u64) -> SessionState {
    let path = session_path(dir);
    let Ok(raw) = fs::read_to_string(&path) else {
        return SessionState::default();
    };
    let Ok(persisted) = serde_json::from_str::<PersistedSession>(&raw) else {
        return SessionState::default();
    };
    if now_unix.saturating_sub(persisted.updated_at) > RESUME_MAX_AGE_SECS {
        return SessionState::default();
    }
    match persisted.state {
        SessionState::Idle { flow_cycle_count } => SessionState::Idle { flow_cycle_count },
        SessionState::FlowRunning {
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
        } => {
            if ends_at > 0 && now_unix >= ends_at {
                SessionState::Idle { flow_cycle_count }
            } else {
                SessionState::FlowRunning {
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
                }
            }
        }
        SessionState::FlowPaused {
            flow_id,
            profile_id,
            started_at,
            remaining_secs,
            planned_secs,
            accumulated_secs,
            flow_cycle_count,
            allow_apps_once,
            strict_allowed_only,
        } => SessionState::FlowPaused {
            flow_id,
            profile_id,
            started_at,
            remaining_secs,
            planned_secs,
            accumulated_secs,
            flow_cycle_count,
            allow_apps_once,
            strict_allowed_only,
        },
        SessionState::BreakRunning {
            break_id,
            profile_id,
            started_at,
            ends_at,
            planned_secs,
            flow_cycle_count,
        } => {
            if now_unix >= ends_at {
                SessionState::Idle { flow_cycle_count }
            } else {
                SessionState::BreakRunning {
                    break_id,
                    profile_id,
                    started_at,
                    ends_at,
                    planned_secs,
                    flow_cycle_count,
                }
            }
        }
    }
}

pub fn save_session(dir: &Path, state: &SessionState, now_unix: u64) {
    let _ = fs::create_dir_all(dir);
    let payload = PersistedSession {
        updated_at: now_unix,
        state: state.clone(),
    };
    let path = session_path(dir);
    let tmp = dir.join("session.json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(&payload) {
        if fs::write(&tmp, format!("{}\n", json)).is_ok() {
            let _ = fs::remove_file(&path);
            let _ = fs::rename(&tmp, &path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("slotlock_sess_{}_{}", name, nanos))
    }

    #[test]
    fn resumes_recent_flow_and_expires_old_or_finished() {
        let dir = temp_dir("resume");
        let now = 1_700_000_000u64;

        let active = SessionState::FlowRunning {
            flow_id: "f1".to_string(),
            profile_id: "focus".to_string(),
            started_at: now - 300,
            last_resumed_at: now - 300,
            ends_at: now + 1200,
            planned_secs: 1500,
            accumulated_secs: 0,
            flow_cycle_count: 1,
            allow_apps_once: vec!["mpc-hc64.exe".to_string()],
            strict_allowed_only: true,
        };
        save_session(&dir, &active, now);
        assert_eq!(load_resumable_session(&dir, now + 60), active);
        assert_eq!(
            load_resumable_session(&dir, now + RESUME_MAX_AGE_SECS + 1),
            SessionState::Idle {
                flow_cycle_count: 0
            }
        );

        assert_eq!(
            load_resumable_session(&dir, now + 1300),
            SessionState::Idle {
                flow_cycle_count: 1
            }
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
