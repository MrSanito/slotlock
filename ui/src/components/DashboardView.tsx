import { Play, Square, XCircle, Layers, Zap, Radio, ShieldOff } from "lucide-react";
import type { DaemonStatePayload, SlotLockConfig } from "../types";

interface Props {
  daemonConnected: boolean;
  state: DaemonStatePayload | null;
  config: SlotLockConfig;
  onStartDaemon: () => void;
  onToggleSession: () => void;
  onForceStop: () => void;
  onCancelCountdown: () => void;
  onSwitchProfile: (id: string) => void;
}

function formatCountdown(secs: number): string {
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export function DashboardView({
  daemonConnected,
  state,
  config,
  onStartDaemon,
  onToggleSession,
  onForceStop,
  onCancelCountdown,
  onSwitchProfile,
}: Props) {
  const activeProfile =
    config.profiles.find((p) => p.id === (state?.profile_id ?? config.session.active_profile)) ??
    config.profiles[0];
  const mode = state?.mode ?? "idle";
  const countdown = state?.countdown_remaining_secs ?? state?.pending_config_remaining_secs ?? null;

  return (
    <div className="space-y-6">
      <div className="rounded-xl border border-zinc-800 bg-zinc-900/70 p-5">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="space-y-1">
            <div className="flex items-center gap-2.5">
              <span
                className={`inline-flex h-2.5 w-2.5 rounded-full ${
                  !daemonConnected
                    ? "bg-zinc-500"
                    : mode === "ending_countdown" || state?.pending_config_remaining_secs != null
                    ? "bg-amber-400 animate-pulse"
                    : state?.session_active
                    ? "bg-emerald-400"
                    : "bg-zinc-400"
                }`}
              />
              <h2 className="text-lg font-semibold text-zinc-100">
                {!daemonConnected
                  ? "Daemon Offline"
                  : mode === "ending_countdown"
                  ? "Ending Session Countdown"
                  : state?.session_active
                  ? "Focus Session Active"
                  : "Focus Session Idle"}
              </h2>
              {config.enforcement.dry_run && (
                <span className="rounded-md border border-amber-500/40 bg-amber-500/10 px-2 py-0.5 text-xs font-medium text-amber-300">
                  Dry-run
                </span>
              )}
            </div>
            <p className="text-sm text-zinc-400">
              {!daemonConnected
                ? "Start the background daemon to enforce slot limits and global hotkeys."
                : countdown !== null
                ? `Remaining cooldown: ${formatCountdown(countdown)} (hotkey ${config.hotkeys.toggle_session})`
                : `Active profile: ${activeProfile?.name ?? "Focus"} · Toggle hotkey: ${config.hotkeys.toggle_session}`}
            </p>
          </div>

          <div className="flex items-center gap-2.5">
            {!daemonConnected ? (
              <button
                onClick={onStartDaemon}
                className="inline-flex items-center gap-2 rounded-lg bg-emerald-500 px-4 py-2 text-sm font-medium text-zinc-950 hover:bg-emerald-400 transition cursor-pointer"
              >
                <Radio className="h-4 w-4" />
                Start Daemon
              </button>
            ) : (
              <>
                {countdown !== null && (
                  <button
                    onClick={onCancelCountdown}
                    className="inline-flex items-center gap-2 rounded-lg border border-amber-500/50 bg-amber-500/15 px-3.5 py-2 text-sm font-medium text-amber-200 hover:bg-amber-500/25 transition cursor-pointer"
                  >
                    <XCircle className="h-4 w-4" />
                    Keep Focus ON ({formatCountdown(countdown)})
                  </button>
                )}
                {state?.session_active && (countdown !== null || config.session.cooldown_minutes > 0) && (
                  <button
                    onClick={onForceStop}
                    className="inline-flex items-center gap-2 rounded-lg bg-rose-500 px-3.5 py-2 text-sm font-medium text-white hover:bg-rose-400 transition cursor-pointer"
                  >
                    <ShieldOff className="h-4 w-4" />
                    Force Stop Now
                  </button>
                )}
                {countdown === null && (
                  <button
                    onClick={onToggleSession}
                    className={`inline-flex items-center gap-2 rounded-lg px-4 py-2 text-sm font-medium transition cursor-pointer ${
                      state?.session_active
                        ? "border border-zinc-700 bg-zinc-800 text-zinc-100 hover:bg-zinc-700"
                        : "bg-emerald-500 text-zinc-950 hover:bg-emerald-400"
                    }`}
                  >
                    {state?.session_active ? (
                      <>
                        <Square className="h-4 w-4" />
                        {config.session.cooldown_minutes === 0 ? "Stop Blocker" : "Start End Timer"}
                      </>
                    ) : (
                      <>
                        <Play className="h-4 w-4" />
                        Start Session
                      </>
                    )}
                  </button>
                )}
              </>
            )}
          </div>
        </div>
      </div>

      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="text-sm font-medium uppercase tracking-wider text-zinc-400">
            Profiles ({config.hotkeys.next_profile} to cycle)
          </h3>
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          {config.profiles.map((profile) => {
            const isSelected = profile.id === (state?.profile_id ?? config.session.active_profile);
            return (
              <button
                key={profile.id}
                onClick={() => onSwitchProfile(profile.id)}
                disabled={!daemonConnected}
                className={`rounded-xl border p-4 text-left transition cursor-pointer disabled:opacity-60 ${
                  isSelected
                    ? "border-emerald-500/60 bg-emerald-500/10"
                    : "border-zinc-800 bg-zinc-900/50 hover:border-zinc-700"
                }`}
              >
                <div className="flex items-center justify-between">
                  <span className="font-medium text-zinc-100">{profile.name}</span>
                  {isSelected && (
                    <span className="rounded bg-emerald-500/20 px-1.5 py-0.5 text-[11px] font-medium text-emerald-300">
                      Active
                    </span>
                  )}
                </div>
                <p className="mt-1 text-xs text-zinc-400">
                  {profile.slots.length} slot(s):{" "}
                  {profile.slots.map((s) => s.name).join(" · ")}
                </p>
              </button>
            );
          })}
        </div>
      </div>

      <div className="space-y-3">
        <h3 className="text-sm font-medium uppercase tracking-wider text-zinc-400">
          Slot Occupancy
        </h3>
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          {(state?.active_slots ??
            activeProfile?.slots.map((s) => ({
              slot_name: s.name,
              allowed_apps: s.apps,
              max_windows: s.max_windows,
              max_tabs: s.max_tabs,
              occupied_by: null,
              open_windows: 0,
            })) ??
            []
          ).map((slot) => (
            <div
              key={slot.slot_name}
              className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-2.5"
            >
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-2">
                  <Layers className="h-4 w-4 text-emerald-400" />
                  <span className="font-medium text-zinc-100">{slot.slot_name}</span>
                </div>
                <span className="text-xs text-zinc-400">
                  Max {slot.max_windows} win{slot.max_tabs ? ` · ${slot.max_tabs} tabs` : ""}
                </span>
              </div>

              <div className="flex items-center justify-between rounded-lg bg-zinc-950/70 px-3 py-2 text-sm">
                <span className="text-zinc-400">Occupied by</span>
                {slot.occupied_by ? (
                  <span className="font-mono text-emerald-300">
                    {slot.occupied_by} ({slot.open_windows})
                  </span>
                ) : (
                  <span className="text-zinc-500">Available</span>
                )}
              </div>

              <div className="flex flex-wrap gap-1.5">
                {slot.allowed_apps.map((app) => (
                  <span
                    key={app}
                    className="rounded-md border border-zinc-800 bg-zinc-950 px-2 py-0.5 font-mono text-xs text-zinc-300"
                  >
                    {app}
                  </span>
                ))}
              </div>
            </div>
          ))}
        </div>
      </div>

      {config.enforcement.hard_kill && (
        <div className="flex items-center gap-2.5 rounded-xl border border-zinc-800 bg-zinc-900/50 px-4 py-3 text-xs text-zinc-300">
          <Zap className="h-4 w-4 shrink-0 text-emerald-400" />
          Force-kill RAM saver is active: blocked apps are terminated immediately so background processes don&apos;t consume RAM.
        </div>
      )}
    </div>
  );
}
