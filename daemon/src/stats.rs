use crate::log::{format_utc_date, unix_seconds_now};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const RETENTION_SECONDS: u64 = 90 * 86_400;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StatEvent {
    SessionStart {
        ts: u64,
        profile_id: String,
    },
    SessionEnd {
        ts: u64,
        profile_id: String,
        early_exit: bool,
    },
    Block {
        ts: u64,
        app: String,
        reason: String,
    },
    EarlyExitStarted {
        ts: u64,
        profile_id: String,
        cooldown_minutes: u32,
    },
    EarlyExitCancelled {
        ts: u64,
        profile_id: String,
    },
}

impl StatEvent {
    pub fn ts(&self) -> u64 {
        match self {
            StatEvent::SessionStart { ts, .. }
            | StatEvent::SessionEnd { ts, .. }
            | StatEvent::Block { ts, .. }
            | StatEvent::EarlyExitStarted { ts, .. }
            | StatEvent::EarlyExitCancelled { ts, .. } => *ts,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DailyMetric {
    pub date: String,
    pub focus_minutes: u64,
    pub blocks: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppBlockCount {
    pub app: String,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StatsSummary {
    pub days: Vec<DailyMetric>,
    pub top_blocked_apps: Vec<AppBlockCount>,
    pub total_focus_minutes: u64,
    pub total_blocks: u64,
    pub early_exits: u64,
}

pub fn events_path(dir: &Path) -> PathBuf {
    dir.join("events.jsonl")
}

pub fn append_event(dir: &Path, event: &StatEvent) {
    let _ = fs::create_dir_all(dir);
    let path = events_path(dir);
    if let Ok(line) = serde_json::to_string(event) {
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{}", line);
        }
    }
}

pub fn prune_old_events(dir: &Path, now_ts: u64) {
    let path = events_path(dir);
    if !path.exists() {
        return;
    }
    let cutoff = now_ts.saturating_sub(RETENTION_SECONDS);
    let Ok(raw) = fs::read_to_string(&path) else {
        return;
    };
    let mut kept = Vec::new();
    let mut pruned = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<StatEvent>(trimmed) {
            Ok(ev) if ev.ts() >= cutoff => kept.push(trimmed.to_string()),
            Ok(_) => pruned = true,
            Err(_) => pruned = true,
        }
    }
    if pruned {
        let content = if kept.is_empty() {
            String::new()
        } else {
            format!("{}\n", kept.join("\n"))
        };
        let _ = fs::write(path, content);
    }
}

pub fn load_events(dir: &Path) -> Vec<StatEvent> {
    let path = events_path(dir);
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| serde_json::from_str::<StatEvent>(line.trim()).ok())
        .collect()
}

pub fn summarize(dir: &Path, active_since_ts: Option<u64>) -> StatsSummary {
    let events = load_events(dir);
    aggregate_events(&events, unix_seconds_now(), active_since_ts)
}

pub fn aggregate_events(
    events: &[StatEvent],
    now_ts: u64,
    active_since_ts: Option<u64>,
) -> StatsSummary {
    let mut daily_focus_secs: BTreeMap<String, u64> = BTreeMap::new();
    let mut daily_blocks: BTreeMap<String, u64> = BTreeMap::new();
    let mut app_blocks: HashMap<String, u64> = HashMap::new();
    let mut early_exits: u64 = 0;

    let mut open_session_start: Option<u64> = None;

    for ev in events {
        match ev {
            StatEvent::SessionStart { ts, .. } => {
                if open_session_start.is_none() {
                    open_session_start = Some(*ts);
                }
            }
            StatEvent::SessionEnd { ts, early_exit, .. } => {
                if *early_exit {
                    early_exits += 1;
                }
                if let Some(start) = open_session_start.take() {
                    add_session_span(&mut daily_focus_secs, start, *ts);
                }
            }
            StatEvent::Block { ts, app, .. } => {
                let day = format_utc_date(*ts);
                *daily_blocks.entry(day).or_default() += 1;
                *app_blocks.entry(app.clone()).or_default() += 1;
            }
            StatEvent::EarlyExitStarted { .. } | StatEvent::EarlyExitCancelled { .. } => {}
        }
    }

    if let Some(start) = active_since_ts.or(open_session_start) {
        if now_ts > start {
            add_session_span(&mut daily_focus_secs, start, now_ts);
        }
    }

    let mut all_days: BTreeMap<String, DailyMetric> = BTreeMap::new();
    for (day, secs) in daily_focus_secs {
        let entry = all_days.entry(day.clone()).or_insert_with(|| DailyMetric {
            date: day,
            focus_minutes: 0,
            blocks: 0,
        });
        entry.focus_minutes = secs / 60;
    }
    for (day, count) in daily_blocks {
        let entry = all_days.entry(day.clone()).or_insert_with(|| DailyMetric {
            date: day,
            focus_minutes: 0,
            blocks: 0,
        });
        entry.blocks = count;
    }

    let days: Vec<DailyMetric> = all_days.into_values().collect();
    let total_focus_minutes = days.iter().map(|d| d.focus_minutes).sum();
    let total_blocks = days.iter().map(|d| d.blocks).sum();

    let mut top_blocked_apps: Vec<AppBlockCount> = app_blocks
        .into_iter()
        .map(|(app, count)| AppBlockCount { app, count })
        .collect();
    top_blocked_apps.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.app.cmp(&b.app)));
    top_blocked_apps.truncate(10);

    StatsSummary {
        days,
        top_blocked_apps,
        total_focus_minutes,
        total_blocks,
        early_exits,
    }
}

fn add_session_span(daily_focus_secs: &mut BTreeMap<String, u64>, start: u64, end: u64) {
    if end <= start {
        return;
    }
    let mut cursor = start;
    while cursor < end {
        let day_end = ((cursor / 86_400) + 1) * 86_400;
        let segment_end = end.min(day_end);
        let day = format_utc_date(cursor);
        *daily_focus_secs.entry(day).or_default() += segment_end - cursor;
        cursor = segment_end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_focus_blocks_and_early_exits() {
        let base = 1_700_000_000u64;
        let events = vec![
            StatEvent::SessionStart {
                ts: base,
                profile_id: "focus".to_string(),
            },
            StatEvent::Block {
                ts: base + 60,
                app: "notepad.exe".to_string(),
                reason: "not_in_profile".to_string(),
            },
            StatEvent::Block {
                ts: base + 120,
                app: "notepad.exe".to_string(),
                reason: "not_in_profile".to_string(),
            },
            StatEvent::Block {
                ts: base + 180,
                app: "brave.exe".to_string(),
                reason: "slot_taken".to_string(),
            },
            StatEvent::SessionEnd {
                ts: base + 1500, // 25 minutes
                profile_id: "focus".to_string(),
                early_exit: true,
            },
        ];
        let summary = aggregate_events(&events, base + 2000, None);
        assert_eq!(summary.total_focus_minutes, 25);
        assert_eq!(summary.total_blocks, 3);
        assert_eq!(summary.early_exits, 1);
        assert_eq!(summary.top_blocked_apps[0].app, "notepad.exe");
        assert_eq!(summary.top_blocked_apps[0].count, 2);
    }
}
