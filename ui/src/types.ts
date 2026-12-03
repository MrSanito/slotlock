export interface Slot {
  name: string;
  apps: string[];
  max_windows: number;
  max_tabs?: number | null;
}

export interface Profile {
  id: string;
  name: string;
  slots: Slot[];
}

export interface ScheduleRule {
  id: string;
  name: string;
  enabled: boolean;
  days: number[];
  start_time: string;
  end_time: string;
  profile_id: string;
}

export interface SessionConfig {
  cooldown_minutes: number;
  active_profile: string;
  autostart: boolean;
  prompt_picker_on_start?: boolean;
  flow_minutes?: number;
  break_minutes?: number;
  daily_goal_minutes?: number;
  schedules?: ScheduleRule[];
}

export interface EnforcementConfig {
  grace_ms: number;
  hard_kill: boolean;
  toast: boolean;
  dry_run: boolean;
}

export interface HotkeysConfig {
  toggle_session: string;
  next_profile: string;
}

export interface SlotLockConfig {
  version: number;
  session: SessionConfig;
  always_allowed: string[];
  free_apps: string[];
  profiles: Profile[];
  enforcement: EnforcementConfig;
  hotkeys: HotkeysConfig;
}

export interface ActiveSlotStatus {
  slot_name: string;
  allowed_apps: string[];
  max_windows: number;
  max_tabs?: number | null;
  occupied_by?: string | null;
  open_windows: number;
}

export type FlowPhase = "idle" | "flow_running" | "flow_paused" | "break_running";

export interface CompletedFlowApp {
  exe_name: string;
  exe_path: string;
}

export interface CompletedFlowSummary {
  flow_id: string;
  profile_id: string;
  profile_name: string;
  started_at: number;
  ended_at: number;
  duration_secs: number;
  planned_secs: number;
  completed: boolean;
  apps_used: CompletedFlowApp[];
  blocks_count: number;
}

export interface DaemonStatePayload {
  session_active: boolean;
  mode: string;
  flow_phase: FlowPhase;
  profile_id: string;
  profile_name: string;
  max_tabs?: number | null;
  max_windows?: number | null;
  cooldown_minutes: number;
  flow_minutes: number;
  break_minutes: number;
  flow_remaining_secs?: number | null;
  flow_elapsed_secs: number;
  flow_planned_secs: number;
  flow_cycle_count: number;
  countdown_remaining_secs?: number | null;
  pending_config_remaining_secs?: number | null;
  dry_run: boolean;
  autostart: boolean;
  active_slots: ActiveSlotStatus[];
  active_schedule_name?: string | null;
  last_completed_summary?: CompletedFlowSummary | null;
}

export interface RunningApp {
  exe_name: string;
  exe_path: string;
  window_count: number;
  sample_title: string;
  icon_data_url?: string | null;
  memory_mb?: number | null;
}

export interface OpenWindow {
  hwnd: number;
  exe_name: string;
  exe_path: string;
  title: string;
  icon_data_url?: string | null;
  is_protected_devtool?: boolean;
}

export interface InstalledApp {
  exe_name: string;
  display_name: string;
  exe_path: string;
  icon_data_url?: string | null;
  is_protected_devtool?: boolean;
}

export interface PeriodBucket {
  label: string;
  sub_label: string;
  focus_minutes: number;
  flows: number;
  is_current: boolean;
}

export interface AppBlockCount {
  app: string;
  count: number;
}

export type StatsGranularity = "day" | "week" | "month" | "year";

export interface PeriodStatsSummary {
  granularity: StatsGranularity;
  offset: number;
  period_label: string;
  flows_started: number;
  flows_completed: number;
  focus_minutes: number;
  breaks_started: number;
  breaks_completed: number;
  break_minutes: number;
  blocks_count: number;
  all_time_focus_minutes: number;
  all_time_flows: number;
  daily_goal_minutes?: number;
  today_focus_minutes?: number;
  current_streak_days?: number;
  longest_streak_days?: number;
  buckets: PeriodBucket[];
  top_blocked_apps: AppBlockCount[];
}

export interface UiSnapshot {
  daemon_connected: boolean;
  picker_mode: boolean;
  state: DaemonStatePayload | null;
  config: SlotLockConfig;
  stats?: PeriodStatsSummary | null;
  data_dir: string;
}
