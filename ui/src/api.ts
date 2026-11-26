import { invoke } from "@tauri-apps/api/core";
import type { OpenWindow, RunningApp, SlotLockConfig, UiSnapshot } from "./types";

export async function getSnapshot(): Promise<UiSnapshot> {
  return invoke<UiSnapshot>("get_snapshot");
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

export async function startDaemon(): Promise<void> {
  return invoke("start_daemon");
}

export async function exportStatsCsv(): Promise<string> {
  return invoke<string>("export_stats_csv");
}

export async function closeApp(): Promise<void> {
  return invoke("close_app");
}
