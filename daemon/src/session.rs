use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Persisted session is only resumed if its last update was within 12 hours.
const RESUME_MAX_AGE_SECS: u64 = 12 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SessionState {
    Idle,
    Active {
        started_at: u64,
        profile_id: String,
    },
    EndingCountdown {
        started_at: u64,
        profile_id: String,
        ends_at: u64,
    },
}

impl Default for SessionState {
    fn default() -> Self {
        Self::Idle
    }
}

impl SessionState {
    pub fn is_enforcing(&self) -> bool {
        matches!(self, SessionState::Active { .. } | SessionState::EndingCountdown { .. })
    }

    pub fn started_at(&self) -> Option<u64> {
        match self {
            SessionState::Idle => None,
            SessionState::Active { started_at, .. }
            | SessionState::EndingCountdown { started_at, .. } => Some(*started_at),
        }
    }

    pub fn countdown_remaining_secs(&self, now_unix: u64) -> Option<u64> {
        match self {
            SessionState::EndingCountdown { ends_at, .. } => Some(ends_at.saturating_sub(now_unix)),
            _ => None,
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
        return SessionState::Idle;
    };
    let Ok(persisted) = serde_json::from_str::<PersistedSession>(&raw) else {
        return SessionState::Idle;
    };
    if now_unix.saturating_sub(persisted.updated_at) > RESUME_MAX_AGE_SECS {
        return SessionState::Idle;
    }
    match persisted.state {
        SessionState::Idle => SessionState::Idle,
        SessionState::Active {
            started_at,
            profile_id,
        } => SessionState::Active {
            started_at,
            profile_id,
        },
        SessionState::EndingCountdown {
            started_at,
            profile_id,
            ends_at,
        } => {
            if now_unix >= ends_at {
                // Countdown finished while daemon was offline -> start idle so user is never trapped.
                SessionState::Idle
            } else {
                SessionState::EndingCountdown {
                    started_at,
                    profile_id,
                    ends_at,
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
    fn resumes_recent_active_session_and_expires_old_or_finished_countdown() {
        let dir = temp_dir("resume");
        let now = 1_700_000_000u64;

        let active = SessionState::Active {
            started_at: now - 300,
            profile_id: "focus".to_string(),
        };
        save_session(&dir, &active, now);
        assert_eq!(load_resumable_session(&dir, now + 60), active);
        assert_eq!(
            load_resumable_session(&dir, now + RESUME_MAX_AGE_SECS + 1),
            SessionState::Idle
        );

        let ending = SessionState::EndingCountdown {
            started_at: now - 300,
            profile_id: "focus".to_string(),
            ends_at: now + 600,
        };
        save_session(&dir, &ending, now);
        assert_eq!(load_resumable_session(&dir, now + 100), ending);
        assert_eq!(load_resumable_session(&dir, now + 600), SessionState::Idle);

        let _ = fs::remove_dir_all(&dir);
    }
}
