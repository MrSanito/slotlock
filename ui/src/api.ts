import { invoke } from "@tauri-apps/api/core";
import type {
  DaemonStatePayload,
  InstalledApp,
  OpenWindow,
  PeriodStatsSummary,
  RunningApp,
  SlotLockConfig,
  StatsGranularity,
  UiSnapshot,
} from "./types";

export async function getLiveState(): Promise<DaemonStatePayload | null> {
  return invoke<DaemonStatePayload | null>("get_live_state");
}

export async function getSnapshot(includeStats = false): Promise<UiSnapshot> {
  return invoke<UiSnapshot>("get_snapshot", { includeStats });
}

export async function queryStats(
  granularity: StatsGranularity,
  offset: number
): Promise<PeriodStatsSummary> {
  return invoke<PeriodStatsSummary>("query_stats", { granularity, offset });
}

export async function sendDaemonAction(
  action: Record<string, unknown>
): Promise<{ ok?: boolean; message?: string }> {
  return invoke("send_daemon_action", { action });
}

export async function saveConfig(
  config: SlotLockConfig
): Promise<{ ok: boolean; cooldown_started?: boolean; message: string }> {
  return invoke("set_config", { config });
}

export async function listRunningApps(): Promise<RunningApp[]> {
  return invoke<RunningApp[]>("list_running_apps");
}

export async function listOpenWindows(): Promise<OpenWindow[]> {
  return invoke<OpenWindow[]>("list_open_windows");
}

export async function listInstalledApps(forceRefresh = false): Promise<InstalledApp[]> {
  return invoke<InstalledApp[]>("list_installed_apps", { forceRefresh });
}

export async function startDaemon(): Promise<void> {
  return invoke("start_daemon");
}

export async function exportStatsCsv(): Promise<string> {
  return invoke<string>("export_stats_csv");
}

export async function exportHistoryBackup(): Promise<{ csv_path: string; json_path: string }> {
  return invoke("export_history_backup");
}

export async function showFlowTimer(hideMain = false): Promise<void> {
  return invoke("show_flow_timer", { hideMain });
}

export async function hideFlowTimer(): Promise<void> {
  return invoke("hide_flow_timer");
}

export async function showMainWindow(tab?: string): Promise<void> {
  return invoke("show_main_window", { tab: tab ?? null });
}

export async function closeApp(): Promise<void> {
  return invoke("close_app");
}

export async function getAppIcons(paths: string[]): Promise<Record<string, string>> {
  return invoke<Record<string, string>>("get_app_icons", { paths });
}
