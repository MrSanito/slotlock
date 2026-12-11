use crate::log::{
    civil_from_days, days_from_civil, decompose_local, format_local_date, local_hour,
    unix_seconds_now, weekday_mon0,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const LEDGER_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_RETENTION_DAYS: u32 = 90;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LedgerKind {
    Flow,
    Break,
    Block,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LedgerRecord {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub id: String,
    pub kind: LedgerKind,
    #[serde(default)]
    pub started_at: u64,
    #[serde(default)]
    pub ended_at: u64,
    #[serde(default)]
    pub duration_secs: u64,
    #[serde(default)]
    pub planned_secs: u64,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub local_date: String,
    #[serde(default)]
    pub local_hour: u32,
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub reason: String,
}

fn default_schema_version() -> u32 {
    LEDGER_SCHEMA_VERSION
}

/// Active checkpoint so crashes/reboots never erase an in-progress flow session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveFlowCheckpoint {
    pub flow_id: String,
    pub profile_id: String,
    pub started_at: u64,
    pub planned_secs: u64,
    pub elapsed_secs: u64,
    pub local_date: String,
    pub local_hour: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PeriodBucket {
    pub label: String,
    pub sub_label: String,
    pub focus_minutes: u64,
    pub flows: u64,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppBlockCount {
    pub app: String,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PeriodStatsSummary {
    pub granularity: String,
    pub offset: i32,
    pub period_label: String,
    pub flows_started: u64,
    pub flows_completed: u64,
    pub focus_minutes: u64,
    pub breaks_started: u64,
    pub breaks_completed: u64,
    pub break_minutes: u64,
    pub blocks_count: u64,
    pub all_time_focus_minutes: u64,
    pub all_time_flows: u64,
    #[serde(default)]
    pub daily_goal_minutes: u64,
    #[serde(default)]
    pub today_focus_minutes: u64,
    #[serde(default)]
    pub current_streak_days: u32,
    #[serde(default)]
    pub longest_streak_days: u32,
    pub buckets: Vec<PeriodBucket>,
    pub top_blocked_apps: Vec<AppBlockCount>,
}

/// Legacy compatibility event struct (for migrating old events.jsonl without losing a single minute).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum LegacyEvent {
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
    #[serde(other)]
    Other,
}

pub fn history_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("history")
}

pub fn ledger_path(data_dir: &Path) -> PathBuf {
    history_dir(data_dir).join("focus_ledger.jsonl")
}

pub fn ledger_backup_path(data_dir: &Path) -> PathBuf {
    history_dir(data_dir).join("focus_ledger.backup.jsonl")
}

pub fn checkpoint_path(data_dir: &Path) -> PathBuf {
    history_dir(data_dir).join("active_flow.json")
}

pub fn legacy_events_path(data_dir: &Path) -> PathBuf {
    data_dir.join("events.jsonl")
}

pub fn append_ledger_record(data_dir: &Path, record: &LedgerRecord) {
    let dir = history_dir(data_dir);
    let _ = fs::create_dir_all(&dir);
    let path = ledger_path(data_dir);
    if let Ok(line) = serde_json::to_string(record) {
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(file, "{}", line);
            let _ = file.sync_data();
        }
        // Keep secondary backup copy synced for resilience across updates.
        let _ = fs::copy(&path, ledger_backup_path(data_dir));
    }
}

pub fn save_active_checkpoint(data_dir: &Path, cp: &ActiveFlowCheckpoint) {
    let dir = history_dir(data_dir);
    let _ = fs::create_dir_all(&dir);
    let path = checkpoint_path(data_dir);
    let tmp = dir.join("active_flow.json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(cp) {
        if fs::write(&tmp, format!("{}\n", json)).is_ok() {
            let _ = fs::remove_file(&path);
            let _ = fs::rename(&tmp, &path);
        }
    }
}

pub fn clear_active_checkpoint(data_dir: &Path) {
    let _ = fs::remove_file(checkpoint_path(data_dir));
}

/// If a previous run crashed/rebooted while a Flow was active, recover its recorded elapsed seconds
/// into the permanent ledger so no focused minutes are lost.
/// When `resumed_flow_id` matches the checkpoint's `flow_id`, the session is still live and will
/// finalize itself later, so the checkpoint is preserved untouched.
pub fn recover_orphaned_checkpoint(data_dir: &Path, resumed_flow_id: Option<&str>) {
    let path = checkpoint_path(data_dir);
    let Ok(raw) = fs::read_to_string(&path) else {
        return;
    };
    let Ok(cp) = serde_json::from_str::<ActiveFlowCheckpoint>(&raw) else {
        let _ = fs::remove_file(&path);
        return;
    };
    if resumed_flow_id == Some(cp.flow_id.as_str()) {
        return;
    }
    if cp.elapsed_secs >= 10 {
        let existing = load_ledger(data_dir);
        if !existing.iter().any(|r| r.id == cp.flow_id) {
            append_ledger_record(
                data_dir,
                &LedgerRecord {
                    schema_version: LEDGER_SCHEMA_VERSION,
                    id: cp.flow_id,
                    kind: LedgerKind::Flow,
                    started_at: cp.started_at,
                    ended_at: cp.started_at + cp.elapsed_secs,
                    duration_secs: cp.elapsed_secs,
                    planned_secs: cp.planned_secs,
                    completed: cp.planned_secs > 0 && cp.elapsed_secs >= cp.planned_secs,
                    profile_id: cp.profile_id,
                    local_date: cp.local_date,
                    local_hour: cp.local_hour,
                    app: String::new(),
                    reason: String::new(),
                },
            );
        }
    }
    let _ = fs::remove_file(&path);
}

fn legacy_migrated_stamp_path(data_dir: &Path) -> PathBuf {
    history_dir(data_dir).join(".legacy_migrated")
}

/// Idempotently imports any legacy `events.jsonl` records into `history/focus_ledger.jsonl`
/// once per `events.jsonl` size so historical work is preserved without per-query disk scans.
pub fn migrate_legacy_events(data_dir: &Path) {
    let leg_path = legacy_events_path(data_dir);
    let Ok(meta) = fs::metadata(&leg_path) else {
        return;
    };
    let sig = format!("{}", meta.len());
    let stamp = legacy_migrated_stamp_path(data_dir);
    if fs::read_to_string(&stamp).ok().as_deref() == Some(sig.as_str()) {
        return;
    }

    let Ok(raw) = fs::read_to_string(&leg_path) else {
        return;
    };
    let existing = load_ledger(data_dir);
    let mut known_ids: HashSet<String> = existing.into_iter().map(|r| r.id).collect();
    let mut new_records = Vec::new();

    let mut open_start: Option<(u64, String)> = None;
    for (idx, line) in raw.lines().enumerate() {
        let Ok(ev) = serde_json::from_str::<LegacyEvent>(line.trim()) else {
            continue;
        };
        match ev {
            LegacyEvent::SessionStart { ts, profile_id } => {
                if open_start.is_none() {
                    open_start = Some((ts, profile_id));
                }
            }
            LegacyEvent::SessionEnd {
                ts,
                profile_id,
                early_exit,
            } => {
                if let Some((start, pid)) = open_start.take() {
                    let id = format!("legacy_flow_{}_{}", start, ts);
                    if known_ids.insert(id.clone()) {
                        new_records.push(LedgerRecord {
                            schema_version: LEDGER_SCHEMA_VERSION,
                            id,
                            kind: LedgerKind::Flow,
                            started_at: start,
                            ended_at: ts,
                            duration_secs: ts.saturating_sub(start),
                            planned_secs: 0,
                            completed: !early_exit,
                            profile_id: if profile_id.is_empty() { pid } else { profile_id },
                            local_date: format_local_date(start),
                            local_hour: local_hour(start),
                            app: String::new(),
                            reason: String::new(),
                        });
                    }
                }
            }
            LegacyEvent::Block { ts, app, reason } => {
                let id = format!("legacy_block_{}_{}", ts, idx);
                if known_ids.insert(id.clone()) {
                    new_records.push(LedgerRecord {
                        schema_version: LEDGER_SCHEMA_VERSION,
                        id,
                        kind: LedgerKind::Block,
                        started_at: ts,
                        ended_at: ts,
                        duration_secs: 0,
                        planned_secs: 0,
                        completed: false,
                        profile_id: String::new(),
                        local_date: format_local_date(ts),
                        local_hour: local_hour(ts),
                        app,
                        reason,
                    });
                }
            }
            LegacyEvent::Other => {}
        }
    }

    if !new_records.is_empty() {
        let dir = history_dir(data_dir);
        let _ = fs::create_dir_all(&dir);
        let path = ledger_path(data_dir);
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
            for rec in &new_records {
                if let Ok(line) = serde_json::to_string(rec) {
                    let _ = writeln!(file, "{}", line);
                }
            }
            let _ = file.sync_data();
        }
        let _ = fs::copy(&path, ledger_backup_path(data_dir));
    } else {
        let _ = fs::create_dir_all(history_dir(data_dir));
    }
    let _ = fs::write(stamp, sig);
}

pub fn load_ledger(data_dir: &Path) -> Vec<LedgerRecord> {
    let primary = ledger_path(data_dir);
    let path = if primary.exists() {
        primary
    } else {
        let bak = ledger_backup_path(data_dir);
        if bak.exists() {
            bak
        } else {
            return Vec::new();
        }
    };

    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut records: Vec<LedgerRecord> = Vec::new();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(mut rec) = serde_json::from_str::<LedgerRecord>(trimmed) {
            if rec.local_date.is_empty() && rec.started_at > 0 {
                rec.local_date = format_local_date(rec.started_at);
                rec.local_hour = local_hour(rec.started_at);
            }
            if rec.id.is_empty() {
                records.push(rec);
            } else if let Some(&idx) = index_by_id.get(&rec.id) {
                let existing = &records[idx];
                let should_replace = (rec.completed && !existing.completed)
                    || (rec.completed == existing.completed
                        && rec.duration_secs > existing.duration_secs);
                if should_replace {
                    records[idx] = rec;
                }
            } else {
                index_by_id.insert(rec.id.clone(), records.len());
                records.push(rec);
            }
        }
    }
    records
}

/// Removes ledger records older than `retention_days` (measured from `now_unix`)
/// once at daemon startup, returning the number of pruned records.
pub fn prune_old_ledger_records(data_dir: &Path, now_unix: u64, retention_days: u32) -> usize {
    if retention_days == 0 {
        return 0;
    }
    let cutoff = now_unix.saturating_sub((retention_days as u64) * 86_400);
    let records = load_ledger(data_dir);
    if records.is_empty() {
        return 0;
    }
    let before = records.len();
    let kept: Vec<LedgerRecord> = records
        .into_iter()
        .filter(|r| {
            let ts = r.ended_at.max(r.started_at);
            ts == 0 || ts >= cutoff
        })
        .collect();
    let pruned = before.saturating_sub(kept.len());
    if pruned == 0 {
        return 0;
    }

    let dir = history_dir(data_dir);
    let _ = fs::create_dir_all(&dir);
    let path = ledger_path(data_dir);
    let tmp = dir.join("focus_ledger.jsonl.tmp");
    if let Ok(mut file) = OpenOptions::new().create(true).write(true).truncate(true).open(&tmp) {
        for rec in &kept {
            if let Ok(line) = serde_json::to_string(rec) {
                let _ = writeln!(file, "{}", line);
            }
        }
        let _ = file.sync_data();
        drop(file);
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        if fs::rename(&tmp, &path).is_ok() {
            let _ = fs::copy(&path, ledger_backup_path(data_dir));
        }
    }
    pruned
}

pub fn query_period_with_goal(
    data_dir: &Path,
    granularity: &str,
    offset: i32,
    live_flow: Option<(u64, u64, String)>, // (started_at, elapsed_secs, profile_id)
    daily_goal_minutes: u64,
) -> PeriodStatsSummary {
    migrate_legacy_events(data_dir);
    let mut records = load_ledger(data_dir);
    let now_unix = unix_seconds_now();

    if let Some((started_at, elapsed_secs, profile_id)) = live_flow {
        if elapsed_secs > 0 {
            records.push(LedgerRecord {
                schema_version: LEDGER_SCHEMA_VERSION,
                id: "__live_flow__".to_string(),
                kind: LedgerKind::Flow,
                started_at,
                ended_at: started_at + elapsed_secs,
                duration_secs: elapsed_secs,
                planned_secs: 0,
                completed: false,
                profile_id,
                local_date: format_local_date(started_at),
                local_hour: local_hour(started_at),
                app: String::new(),
                reason: String::new(),
            });
        }
    }

    compute_period_stats_with_goal(&records, now_unix, granularity, offset, daily_goal_minutes)
}

#[allow(dead_code)]
pub fn compute_period_stats(
    records: &[LedgerRecord],
    now_unix: u64,
    granularity: &str,
    offset: i32,
) -> PeriodStatsSummary {
    compute_period_stats_with_goal(records, now_unix, granularity, offset, 0)
}

pub fn compute_period_stats_with_goal(
    records: &[LedgerRecord],
    now_unix: u64,
    granularity: &str,
    offset: i32,
    daily_goal_minutes: u64,
) -> PeriodStatsSummary {
    let (now_y, now_m, now_d, now_h, _, _) = decompose_local(now_unix);

    let mut all_time_focus_secs = 0u64;
    let mut all_time_flows = 0u64;
    for r in records {
        if r.kind == LedgerKind::Flow {
            all_time_focus_secs += r.duration_secs;
            all_time_flows += 1;
        }
    }

    let gran = match granularity {
        "day" | "week" | "month" | "year" => granularity,
        _ => "week",
    };

    let (period_label, mut buckets, target_keys): (String, Vec<PeriodBucket>, Vec<String>) =
        match gran {
            "day" => {
                let (y, m, d) = shift_days(now_y, now_m, now_d, offset);
                let date_str = fmt_ymd(y, m, d);
                let label = format!("{} {}, {}", month_short(m), d, y);
                let mut b = Vec::with_capacity(24);
                let mut keys = Vec::with_capacity(24);
                let is_today = y == now_y && m == now_m && d == now_d;
                for h in 0..24u32 {
                    let short = if h % 3 == 0 {
                        match h {
                            0 => "12a".to_string(),
                            12 => "12p".to_string(),
                            1..=11 => format!("{}a", h),
                            _ => format!("{}p", h - 12),
                        }
                    } else {
                        String::new()
                    };
                    b.push(PeriodBucket {
                        label: short,
                        sub_label: format!("{:02}:00", h),
                        focus_minutes: 0,
                        flows: 0,
                        is_current: is_today && h == now_h,
                    });
                    keys.push(format!("{}#{:02}", date_str, h));
                }
                (label, b, keys)
            }
            "month" => {
                let (y, m) = shift_months(now_y, now_m, offset);
                let dim = days_in_month(y, m);
                let label = format!("{} {}", month_full(m), y);
                let mut b = Vec::with_capacity(dim as usize);
                let mut keys = Vec::with_capacity(dim as usize);
                let is_cur_month = y == now_y && m == now_m;
                for day in 1..=dim {
                    let show_lbl = day == 1 || day % 5 == 0 || day == dim;
                    b.push(PeriodBucket {
                        label: if show_lbl { day.to_string() } else { String::new() },
                        sub_label: format!("{} {}", month_short(m), day),
                        focus_minutes: 0,
                        flows: 0,
                        is_current: is_cur_month && day == now_d,
                    });
                    keys.push(fmt_ymd(y, m, day));
                }
                (label, b, keys)
            }
            "year" => {
                let y = now_y + offset;
                let label = y.to_string();
                let short_months = ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"];
                let mut b = Vec::with_capacity(12);
                let mut keys = Vec::with_capacity(12);
                for m in 1..=12u32 {
                    b.push(PeriodBucket {
                        label: short_months[(m - 1) as usize].to_string(),
                        sub_label: format!("{} {}", month_full(m), y),
                        focus_minutes: 0,
                        flows: 0,
                        is_current: y == now_y && m == now_m,
                    });
                    keys.push(format!("{:04}-{:02}", y, m));
                }
                (label, b, keys)
            }
            _ => {
                // "week": Monday -> Sunday
                let wd = weekday_mon0(now_y, now_m, now_d) as i32;
                let (mon_y, mon_m, mon_d) = shift_days(now_y, now_m, now_d, -wd + offset * 7);
                let (sun_y, sun_m, sun_d) = shift_days(mon_y, mon_m, mon_d, 6);
                let label = if mon_y == sun_y && mon_m == sun_m {
                    format!("{} {}–{}, {}", month_full(mon_m), mon_d, sun_d, sun_y)
                } else if mon_y == sun_y {
                    format!(
                        "{} {} – {} {}, {}",
                        month_short(mon_m),
                        mon_d,
                        month_short(sun_m),
                        sun_d,
                        sun_y
                    )
                } else {
                    format!(
                        "{} {}, {} – {} {}, {}",
                        month_short(mon_m),
                        mon_d,
                        mon_y,
                        month_short(sun_m),
                        sun_d,
                        sun_y
                    )
                };
                let day_letters = ["M", "T", "W", "T", "F", "S", "S"];
                let today_str = fmt_ymd(now_y, now_m, now_d);
                let mut b = Vec::with_capacity(7);
                let mut keys = Vec::with_capacity(7);
                for i in 0..7i32 {
                    let (dy, dm, dd) = shift_days(mon_y, mon_m, mon_d, i);
                    let k = fmt_ymd(dy, dm, dd);
                    b.push(PeriodBucket {
                        label: day_letters[i as usize].to_string(),
                        sub_label: format!("{} {}", month_short(dm), dd),
                        focus_minutes: 0,
                        flows: 0,
                        is_current: k == today_str,
                    });
                    keys.push(k);
                }
                (label, b, keys)
            }
        };

    let key_index: HashMap<&str, usize> = target_keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();

    let mut bucket_secs = vec![0u64; buckets.len()];
    let mut flows_started = 0u64;
    let mut flows_completed = 0u64;
    let mut period_focus_secs = 0u64;
    let mut breaks_started = 0u64;
    let mut breaks_completed = 0u64;
    let mut period_break_secs = 0u64;
    let mut blocks_count = 0u64;
    let mut app_blocks: HashMap<String, u64> = HashMap::new();

    for r in records {
        let rec_date = if !r.local_date.is_empty() {
            r.local_date.as_str()
        } else {
            continue;
        };
        let lookup_key = match gran {
            "day" => format!("{}#{:02}", rec_date, r.local_hour),
            "year" => rec_date.get(0..7).unwrap_or("").to_string(),
            _ => rec_date.to_string(),
        };
        let Some(&b_idx) = key_index.get(lookup_key.as_str()) else {
            continue;
        };

        match r.kind {
            LedgerKind::Flow => {
                flows_started += 1;
                if r.completed {
                    flows_completed += 1;
                }
                period_focus_secs += r.duration_secs;
                bucket_secs[b_idx] += r.duration_secs;
                buckets[b_idx].flows += 1;
            }
            LedgerKind::Break => {
                breaks_started += 1;
                if r.completed {
                    breaks_completed += 1;
                }
                period_break_secs += r.duration_secs;
            }
            LedgerKind::Block => {
                blocks_count += 1;
                if !r.app.is_empty() {
                    *app_blocks.entry(r.app.clone()).or_default() += 1;
                }
            }
            LedgerKind::Unknown => {}
        }
    }

    for (i, secs) in bucket_secs.into_iter().enumerate() {
        buckets[i].focus_minutes = secs / 60;
    }

    let mut top_blocked_apps: Vec<AppBlockCount> = app_blocks
        .into_iter()
        .map(|(app, count)| AppBlockCount { app, count })
        .collect();
    top_blocked_apps.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.app.cmp(&b.app)));
    top_blocked_apps.truncate(10);

    let (today_focus_minutes, current_streak_days, longest_streak_days) =
        compute_goal_and_streaks(records, now_y, now_m, now_d, daily_goal_minutes);

    PeriodStatsSummary {
        granularity: gran.to_string(),
        offset,
        period_label,
        flows_started,
        flows_completed,
        focus_minutes: period_focus_secs / 60,
        breaks_started,
        breaks_completed,
        break_minutes: period_break_secs / 60,
        blocks_count,
        all_time_focus_minutes: all_time_focus_secs / 60,
        all_time_flows,
        daily_goal_minutes,
        today_focus_minutes,
        current_streak_days,
        longest_streak_days,
        buckets,
        top_blocked_apps,
    }
}

fn parse_ymd_days(ymd: &str) -> Option<i64> {
    let mut parts = ymd.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || m == 0 || m > 12 || d == 0 || d > 31 {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

fn compute_goal_and_streaks(
    records: &[LedgerRecord],
    now_y: i32,
    now_m: u32,
    now_d: u32,
    daily_goal_minutes: u64,
) -> (u64, u32, u32) {
    let mut secs_by_day: BTreeMap<i64, u64> = BTreeMap::new();
    for r in records {
        if r.kind != LedgerKind::Flow || r.local_date.is_empty() {
            continue;
        }
        if let Some(day_num) = parse_ymd_days(&r.local_date) {
            *secs_by_day.entry(day_num).or_default() += r.duration_secs;
        }
    }

    let today_num = days_from_civil(now_y, now_m, now_d);
    let today_focus_minutes = secs_by_day.get(&today_num).copied().unwrap_or(0) / 60;
    let min_goal = daily_goal_minutes.max(1);

    let qualifying_days: Vec<i64> = secs_by_day
        .iter()
        .filter_map(|(&day, &secs)| ((secs / 60) >= min_goal).then_some(day))
        .collect();

    let mut longest = 0u32;
    let mut run = 0u32;
    let mut prev_day: Option<i64> = None;
    for day in &qualifying_days {
        if prev_day == Some(*day - 1) {
            run += 1;
        } else {
            run = 1;
        }
        longest = longest.max(run);
        prev_day = Some(*day);
    }

    let qual_set: HashSet<i64> = qualifying_days.into_iter().collect();
    let mut cursor = if qual_set.contains(&today_num) {
        today_num
    } else {
        today_num - 1
    };
    let mut current = 0u32;
    while qual_set.contains(&cursor) {
        current += 1;
        cursor -= 1;
    }

    (today_focus_minutes, current, longest)
}

pub fn export_history_files(data_dir: &Path) -> Result<(String, String), String> {
    migrate_legacy_events(data_dir);
    let records = load_ledger(data_dir);
    let dir = history_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let json_path = dir.join("slotlock-history-backup.json");
    let json_pretty = serde_json::to_string_pretty(&records).map_err(|e| e.to_string())?;
    fs::write(&json_path, format!("{}\n", json_pretty)).map_err(|e| e.to_string())?;

    // Also build daily CSV summary
    let mut daily: BTreeMap<String, (u64, u64, u64, u64)> = BTreeMap::new();
    for r in &records {
        let entry = daily.entry(r.local_date.clone()).or_insert((0, 0, 0, 0));
        match r.kind {
            LedgerKind::Flow => {
                entry.0 += 1;
                if r.completed {
                    entry.1 += 1;
                }
                entry.2 += r.duration_secs / 60;
            }
            LedgerKind::Block => entry.3 += 1,
            _ => {}
        }
    }
    let mut csv = String::from("date,flows_started,flows_completed,focus_minutes,blocks\n");
    for (date, (fs_cnt, fc_cnt, mins, blk)) in daily {
        csv.push_str(&format!("{},{},{},{},{}\n", date, fs_cnt, fc_cnt, mins, blk));
    }
    let csv_path = data_dir.join("slotlock-stats.csv");
    fs::write(&csv_path, csv).map_err(|e| e.to_string())?;

    Ok((csv_path.display().to_string(), json_path.display().to_string()))
}

fn fmt_ymd(y: i32, m: u32, d: u32) -> String {
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn shift_days(y: i32, m: u32, d: u32, delta: i32) -> (i32, u32, u32) {
    let total = days_from_civil(y, m, d) + (delta as i64);
    civil_from_days(total)
}

fn shift_months(y: i32, m: u32, delta: i32) -> (i32, u32) {
    let total = y * 12 + ((m as i32) - 1) + delta;
    let ny = total.div_euclid(12);
    let nm = (total.rem_euclid(12) + 1) as u32;
    (ny, nm)
}

fn month_short(m: u32) -> &'static str {
    match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

fn month_full(m: u32) -> &'static str {
    match m {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_daily_weekly_monthly_yearly_buckets() {
        let base_ts = 1_795_922_322u64; // 2026-11-29 in +05:30 local
        let local_d = format_local_date(base_ts);
        let h = local_hour(base_ts);

        let records = vec![
            LedgerRecord {
                schema_version: 1,
                id: "f1".to_string(),
                kind: LedgerKind::Flow,
                started_at: base_ts,
                ended_at: base_ts + 1500,
                duration_secs: 1500,
                planned_secs: 1500,
                completed: true,
                profile_id: "focus".to_string(),
                local_date: local_d.clone(),
                local_hour: h,
                app: String::new(),
                reason: String::new(),
            },
            LedgerRecord {
                schema_version: 1,
                id: "b1".to_string(),
                kind: LedgerKind::Break,
                started_at: base_ts + 1500,
                ended_at: base_ts + 1800,
                duration_secs: 300,
                planned_secs: 300,
                completed: true,
                profile_id: "focus".to_string(),
                local_date: local_d.clone(),
                local_hour: h,
                app: String::new(),
                reason: String::new(),
            },
            LedgerRecord {
                schema_version: 1,
                id: "k1".to_string(),
                kind: LedgerKind::Block,
                started_at: base_ts + 100,
                ended_at: base_ts + 100,
                duration_secs: 0,
                planned_secs: 0,
                completed: false,
                profile_id: "focus".to_string(),
                local_date: local_d,
                local_hour: h,
                app: "Discord.exe".to_string(),
                reason: "not_in_profile".to_string(),
            },
        ];

        for gran in ["day", "week", "month", "year"] {
            let s = compute_period_stats(&records, base_ts + 2000, gran, 0);
            assert_eq!(s.flows_started, 1);
            assert_eq!(s.flows_completed, 1);
            assert_eq!(s.focus_minutes, 25);
            assert_eq!(s.break_minutes, 5);
            assert_eq!(s.blocks_count, 1);
        }
    }

    #[test]
    fn preserves_unknown_future_schema_lines() {
        let line = r#"{"schema_version":2,"id":"future1","kind":"super_flow","started_at":1700000000,"extra_field":true}"#;
        let parsed: LedgerRecord = serde_json::from_str(line).expect("future schema should parse safely");
        assert_eq!(parsed.kind, LedgerKind::Unknown);
        assert_eq!(parsed.id, "future1");
    }

    #[test]
    fn computes_daily_goal_and_streaks_across_days() {
        let day_secs = 86_400u64;
        let base_ts = 1_795_922_322u64; // 2026-11-29 in +05:30 local

        let make_flow = |id: &str, ts: u64, mins: u64| LedgerRecord {
            schema_version: 1,
            id: id.to_string(),
            kind: LedgerKind::Flow,
            started_at: ts,
            ended_at: ts + mins * 60,
            duration_secs: mins * 60,
            planned_secs: mins * 60,
            completed: true,
            profile_id: "focus".to_string(),
            local_date: format_local_date(ts),
            local_hour: local_hour(ts),
            app: String::new(),
            reason: String::new(),
        };

        // Historical 3-day streak (days 0, 1, 2), gap on day 3, 2-day current streak (days 4, 5)
        // Checking on day 6 before today's session should keep current_streak_days == 2.
        let records = vec![
            make_flow("f0", base_ts, 60),
            make_flow("f1", base_ts + day_secs, 60),
            make_flow("f2", base_ts + 2 * day_secs, 60),
            make_flow("f3_short", base_ts + 3 * day_secs, 30), // below 60m goal
            make_flow("f4", base_ts + 4 * day_secs, 75),
            make_flow("f5", base_ts + 5 * day_secs, 60),
            make_flow("f6_partial", base_ts + 6 * day_secs, 25),
        ];

        let summary = compute_period_stats_with_goal(&records, base_ts + 6 * day_secs + 120, "day", 0, 60);
        assert_eq!(summary.daily_goal_minutes, 60);
        assert_eq!(summary.today_focus_minutes, 25);
        assert_eq!(summary.current_streak_days, 2);
        assert_eq!(summary.longest_streak_days, 3);
    }

    #[test]
    fn prunes_ledger_records_older_than_retention_window() {
        let now = 1_800_000_000u64;
        let dir = std::env::temp_dir().join(format!("slotlock_prune_test_{}", now));
        let _ = fs::remove_dir_all(&dir);

        let old_rec = LedgerRecord {
            schema_version: 1,
            id: "old_1".to_string(),
            kind: LedgerKind::Flow,
            started_at: now - 100 * 86_400,
            ended_at: now - 100 * 86_400 + 600,
            duration_secs: 600,
            planned_secs: 600,
            completed: true,
            profile_id: "focus".to_string(),
            local_date: "2026-08-01".to_string(),
            local_hour: 10,
            app: String::new(),
            reason: String::new(),
        };
        let recent_rec = LedgerRecord {
            id: "recent_1".to_string(),
            started_at: now - 5 * 86_400,
            ended_at: now - 5 * 86_400 + 1200,
            duration_secs: 1200,
            ..old_rec.clone()
        };
        append_ledger_record(&dir, &old_rec);
        append_ledger_record(&dir, &recent_rec);

        let pruned = prune_old_ledger_records(&dir, now, DEFAULT_RETENTION_DAYS);
        assert_eq!(pruned, 1);
        let remaining = load_ledger(&dir);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "recent_1");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recover_checkpoint_skips_active_resumed_flow_and_prefers_complete_duplicate() {
        let now = 1_800_000_000u64;
        let dir = std::env::temp_dir().join(format!("slotlock_cp_test_{}", now));
        let _ = fs::remove_dir_all(&dir);

        let cp = ActiveFlowCheckpoint {
            flow_id: "flow_live_1".to_string(),
            profile_id: "focus".to_string(),
            started_at: now - 120,
            planned_secs: 1500,
            elapsed_secs: 120,
            local_date: format_local_date(now - 120),
            local_hour: local_hour(now - 120),
        };
        save_active_checkpoint(&dir, &cp);

        // Resumed active session should preserve checkpoint and avoid premature ledger write.
        recover_orphaned_checkpoint(&dir, Some("flow_live_1"));
        assert!(checkpoint_path(&dir).exists());
        assert!(load_ledger(&dir).is_empty());

        // Non-matching (stale/expired) session recovers checkpoint into ledger and removes file.
        recover_orphaned_checkpoint(&dir, None);
        assert!(!checkpoint_path(&dir).exists());
        assert_eq!(load_ledger(&dir).len(), 1);

        // Appending final completed record with same id replaces partial record on load.
        append_ledger_record(
            &dir,
            &LedgerRecord {
                schema_version: 1,
                id: "flow_live_1".to_string(),
                kind: LedgerKind::Flow,
                started_at: now - 120,
                ended_at: now + 1380,
                duration_secs: 1500,
                planned_secs: 1500,
                completed: true,
                profile_id: "focus".to_string(),
                local_date: format_local_date(now - 120),
                local_hour: local_hour(now - 120),
                app: String::new(),
                reason: String::new(),
            },
        );
        let loaded = load_ledger(&dir);
        assert_eq!(loaded.len(), 1);
        assert!(loaded[0].completed);
        assert_eq!(loaded[0].duration_secs, 1500);

        let _ = fs::remove_dir_all(&dir);
    }
}
