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

export interface SessionConfig {
  cooldown_minutes: number;
  active_profile: string;
  autostart: boolean;
  prompt_picker_on_start?: boolean;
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

export interface DaemonStatePayload {
  session_active: boolean;
  mode: "idle" | "active" | "ending_countdown";
  profile_id: string;
  profile_name: string;
  max_tabs?: number | null;
  max_windows?: number | null;
  cooldown_minutes: number;
  countdown_remaining_secs?: number | null;
  pending_config_remaining_secs?: number | null;
  dry_run: boolean;
  autostart: boolean;
  active_slots: ActiveSlotStatus[];
}

export interface RunningApp {
  exe_name: string;
  exe_path: string;
  window_count: number;
  sample_title: string;
  icon_data_url?: string | null;
}

export interface OpenWindow {
  hwnd: number;
  exe_name: string;
  exe_path: string;
  title: string;
  icon_data_url?: string | null;
}

export interface DailyMetric {
  date: string;
  focus_minutes: number;
  blocks: number;
}

export interface AppBlockCount {
  app: string;
  count: number;
}

export interface StatsSummary {
  days: DailyMetric[];
  top_blocked_apps: AppBlockCount[];
  total_focus_minutes: number;
  total_blocks: number;
  early_exits: number;
}

export interface UiSnapshot {
  daemon_connected: boolean;
  picker_mode: boolean;
  state: DaemonStatePayload | null;
  config: SlotLockConfig;
  stats: StatsSummary;
  data_dir: string;
}
