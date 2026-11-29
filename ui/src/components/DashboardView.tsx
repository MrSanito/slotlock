import { useState } from "react";
import {
  AlertCircle,
  Clock,
  Coffee,
  Layers,
  Loader2,
  Pause,
  PictureInPicture2,
  Play,
  ShieldOff,
  Zap,
} from "lucide-react";
import type { DaemonStatePayload, SlotLockConfig } from "../types";

interface Props {
  daemonConnected: boolean;
  startingDaemon?: boolean;
  daemonError?: string | null;
  state: DaemonStatePayload | null;
  config: SlotLockConfig;
  selectedMinutes: number;
  onChangeMinutes: (mins: number) => void;
  onStartDaemon: () => void;
  onOpenPicker: () => void;
  onPauseOrResume: () => void;
  onStartBreak: () => void;
  onKillSession: () => void;
  onPopOutTimer: () => void;
  onSwitchProfile: (id: string) => void;
}

function fmtTimer(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

export function DashboardView({
  daemonConnected,
  startingDaemon = false,
  daemonError = null,
  state,
  config,
  selectedMinutes,
  onChangeMinutes,
  onStartDaemon,
  onOpenPicker,
  onPauseOrResume,
  onStartBreak,
  onKillSession,
  onPopOutTimer,
  onSwitchProfile,
}: Props) {
  const activeProfile =
    config.profiles.find((p) => p.id === (state?.profile_id ?? config.session.active_profile)) ??
    config.profiles[0];
  const phase = state?.flow_phase ?? "idle";
  const [customDraft, setCustomDraft] = useState<string>(
    ![30, 60, 90].includes(selectedMinutes) ? String(selectedMinutes) : "45"
  );
  const defaultFlowSecs = (selectedMinutes || config.session.flow_minutes || 30) * 60;
  const displaySecs =
    phase === "idle"
      ? defaultFlowSecs
      : state?.flow_remaining_secs != null
      ? state.flow_remaining_secs
      : state?.flow_elapsed_secs ?? defaultFlowSecs;

  const cycleCount = state?.flow_cycle_count ?? 0;

  return (
    <div className="space-y-6">
      <div className="rounded-2xl border border-zinc-800 bg-zinc-900/75 p-5">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="space-y-1.5">
            <div className="flex items-center gap-2.5">
              <span
                className={`inline-flex h-2.5 w-2.5 rounded-full ${
                  !daemonConnected
                    ? "bg-zinc-500"
                    : phase === "flow_running"
                    ? "bg-emerald-400 animate-pulse"
                    : phase === "break_running" || phase === "flow_paused"
                    ? "bg-amber-400"
                    : "bg-zinc-400"
                }`}
              />
              <h2 className="text-lg font-semibold text-zinc-100">
                {!daemonConnected
                  ? startingDaemon
                    ? "Starting Focus Guard..."
                    : "Focus Guard Stopped"
                  : phase === "flow_running"
                  ? "Flow State Active"
                  : phase === "flow_paused"
                  ? "Flow Paused (Restrictions Lifted)"
                  : phase === "break_running"
                  ? "On Break (All Restrictions Lifted)"
                  : "Ready for Flow"}
              </h2>
              {config.enforcement.dry_run && (
                <span className="rounded-md border border-amber-500/40 bg-amber-500/10 px-2 py-0.5 text-xs font-medium text-amber-300">
                  Dry-run
                </span>
              )}
            </div>
            <p className="text-sm text-zinc-400">
              {!daemonConnected
                ? startingDaemon
                  ? "SlotLock starts automatically in the background — wait a moment..."
                  : "Start the background focus guard so SlotLock can keep distractions closed."
                : phase === "flow_running"
                ? `Only selected apps + Docker/devtools stay alive · ${activeProfile?.name ?? "Focus"} (${config.hotkeys.toggle_session})`
                : phase === "break_running"
                ? "All apps unlocked during your break. Start a new Flow when ready."
                : phase === "flow_paused"
                ? "App restrictions are paused until you resume."
                : `Pick which open windows/apps to keep before starting (${config.hotkeys.toggle_session}).`}
            </p>
          </div>

          {/* Crisp Flow clock + cycle dots */}
          <div className="flex items-center gap-4">
            <div className="text-right">
              <div className="text-3xl font-semibold tracking-tight text-zinc-100 tabular-nums">
                {fmtTimer(displaySecs)}
              </div>
              <div className="mt-1 flex items-center justify-end gap-1.5">
                {[0, 1, 2, 3].map((dot) => (
                  <span
                    key={dot}
                    className={`h-1.5 rounded-full ${
                      dot === cycleCount && phase === "flow_running"
                        ? "w-4 bg-emerald-400"
                        : dot < cycleCount
                        ? "w-1.5 bg-emerald-500"
                        : "w-1.5 bg-zinc-700"
                    }`}
                  />
                ))}
              </div>
            </div>
          </div>
        </div>

        {/* Multiple Timer Presets on Main Screen (30, 60, 90, Custom mins) */}
        {(phase === "idle" || phase === "break_running") && (
          <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-zinc-800/70 pt-3.5">
            <span className="inline-flex items-center gap-1.5 text-xs font-medium text-zinc-400 mr-1">
              <Clock className="h-3.5 w-3.5 text-emerald-400" />
              Timer:
            </span>
            {[30, 60, 90].map((mins) => {
              const active = selectedMinutes === mins;
              return (
                <button
                  key={mins}
                  onClick={() => onChangeMinutes(mins)}
                  className={`rounded-lg border px-3 py-1.5 text-xs font-semibold transition cursor-pointer ${
                    active
                      ? "border-emerald-500/60 bg-emerald-500/20 text-emerald-300"
                      : "border-zinc-800 bg-zinc-950/70 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                  }`}
                >
                  {mins} min
                </button>
              );
            })}
            <div
              className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs transition ${
                ![30, 60, 90].includes(selectedMinutes)
                  ? "border-emerald-500/60 bg-emerald-500/15 text-emerald-200"
                  : "border-zinc-800 bg-zinc-950/70 text-zinc-400"
              }`}
            >
              <span>Custom:</span>
              <input
                type="number"
                min={1}
                max={240}
                value={![30, 60, 90].includes(selectedMinutes) ? selectedMinutes : customDraft}
                onFocus={() => {
                  if ([30, 60, 90].includes(selectedMinutes)) {
                    const n = Math.max(1, Math.min(240, Number(customDraft) || 45));
                    onChangeMinutes(n);
                  }
                }}
                onChange={(e) => {
                  setCustomDraft(e.target.value);
                  const parsed = Math.max(1, Math.min(240, Number(e.target.value) || 30));
                  onChangeMinutes(parsed);
                }}
                className="w-12 rounded bg-zinc-900 px-1.5 py-0.5 text-center font-semibold text-zinc-100 focus:outline-none focus:ring-1 focus:ring-emerald-500"
              />
              <span>min</span>
            </div>
          </div>
        )}

        <div className="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-zinc-800/80 pt-4">
          <div className="flex flex-wrap items-center gap-2">
            {!daemonConnected ? (
              <button
                onClick={onStartDaemon}
                disabled={startingDaemon}
                className="inline-flex items-center gap-2 rounded-lg bg-emerald-500 px-4 py-2 text-sm font-medium text-zinc-950 hover:bg-emerald-400 disabled:opacity-70 transition cursor-pointer"
              >
                {startingDaemon ? (
                  <>
                    <Loader2 className="h-4 w-4 animate-spin" />
                    Starting SlotLock...
                  </>
                ) : (
                  <>
                    <Play className="h-4 w-4" />
                    {daemonError ? "Retry Start Focus Guard" : "Start Focus Guard"}
                  </>
                )}
              </button>
            ) : (
              <>
                {phase === "idle" || phase === "break_running" ? (
                  <button
                    onClick={onOpenPicker}
                    className="inline-flex items-center gap-2 rounded-lg bg-emerald-500 px-4 py-2 text-sm font-semibold text-zinc-950 hover:bg-emerald-400 transition cursor-pointer"
                  >
                    <Play className="h-4 w-4" />
                    Start Flow (Select Apps)
                  </button>
                ) : (
                  <>
                    <button
                      onClick={onPauseOrResume}
                      className="inline-flex items-center gap-2 rounded-lg border border-zinc-700 bg-zinc-800 px-3.5 py-2 text-sm font-medium text-zinc-100 hover:bg-zinc-700 transition cursor-pointer"
                    >
                      {phase === "flow_running" ? (
                        <>
                          <Pause className="h-4 w-4" />
                          Pause
                        </>
                      ) : (
                        <>
                          <Play className="h-4 w-4" />
                          Resume Flow
                        </>
                      )}
                    </button>

                    {phase === "flow_running" && (
                      <button
                        onClick={onStartBreak}
                        className="inline-flex items-center gap-2 rounded-lg border border-amber-500/40 bg-amber-500/15 px-3.5 py-2 text-sm font-medium text-amber-200 hover:bg-amber-500/25 transition cursor-pointer"
                      >
                        <Coffee className="h-4 w-4" />
                        Take Break
                      </button>
                    )}
                  </>
                )}

                {phase !== "idle" && (
                  <button
                    onClick={onKillSession}
                    className="inline-flex items-center gap-2 rounded-lg bg-rose-500 px-4 py-2 text-sm font-medium text-white hover:bg-rose-400 transition cursor-pointer"
                    title="Immediately ends session and removes all app restrictions"
                  >
                    <ShieldOff className="h-4 w-4" />
                    Kill Session (Unlock All)
                  </button>
                )}
              </>
            )}
          </div>

          <button
            onClick={onPopOutTimer}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-xs font-medium text-zinc-200 hover:bg-zinc-800 transition cursor-pointer"
            title="Show always-on-top Flow State Timer over all windows"
          >
            <PictureInPicture2 className="h-3.5 w-3.5 text-emerald-400" />
            Always-On-Top Timer
          </button>
        </div>

        {!daemonConnected && daemonError && (
          <div className="mt-3 flex items-start gap-2 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
            <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
            <span>{daemonError}</span>
          </div>
        )}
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

      <div className="flex items-center gap-2.5 rounded-xl border border-zinc-800 bg-zinc-900/50 px-4 py-3 text-xs text-zinc-300">
        <Zap className="h-4 w-4 shrink-0 text-emerald-400" />
        Docker, WSL, terminals spawned by editors, and dev runtimes stay protected. Unnecessary blocked apps are killed immediately while a Flow is active, and all restrictions lift the moment you kill or pause the session.
      </div>
    </div>
  );
}
