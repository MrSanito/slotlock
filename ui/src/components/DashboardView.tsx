import { useState } from "react";
import {
  AlertCircle,
  Coffee,
  Loader2,
  Pause,
  PictureInPicture2,
  Play,
  ShieldOff,
} from "lucide-react";
import type { DaemonStatePayload, SlotLockConfig } from "../types";
import { clampFlowMinutes, formatHMS } from "../utils/format";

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
  const activeProfileId = state?.profile_id ?? config.session.active_profile;
  const activeProfile =
    config.profiles.find((p) => p.id === activeProfileId) ?? config.profiles[0];
  const phase = state?.flow_phase ?? "idle";
  const [customDraft, setCustomDraft] = useState<string>(
    ![30, 60, 90].includes(selectedMinutes) ? String(selectedMinutes) : "45"
  );

  const defaultFlowSecs = (selectedMinutes ?? config.session.flow_minutes ?? 30) * 60;
  const displaySecs =
    phase === "idle"
      ? defaultFlowSecs
      : state?.flow_remaining_secs != null
      ? state.flow_remaining_secs
      : state?.flow_elapsed_secs ?? defaultFlowSecs;

  const cycleCount = state?.flow_cycle_count ?? 0;

  const slots =
    state?.active_slots ??
    activeProfile?.slots.map((s) => ({
      slot_name: s.name,
      allowed_apps: s.apps,
      max_windows: s.max_windows,
      max_tabs: s.max_tabs,
      occupied_by: null,
      open_windows: 0,
    })) ??
    [];

  const statusTitle = !daemonConnected
    ? startingDaemon
      ? "Starting Focus Guard..."
      : "Focus Guard Stopped"
    : phase === "flow_running"
    ? "Focusing"
    : phase === "flow_paused"
    ? "Paused"
    : phase === "break_running"
    ? "On Break"
    : "Ready to Focus";

  const statusSubtitle = !daemonConnected
    ? startingDaemon
      ? "Starting background guard..."
      : "Start the guard to lock distractions during focus sessions."
    : phase === "flow_running"
    ? `${activeProfile?.name ?? "Focus"} · Distractions are blocked`
    : phase === "flow_paused"
    ? "Restrictions lifted until you resume"
    : phase === "break_running"
    ? "All apps unlocked during break"
    : "Pick a profile, duration, and apps to keep open.";

  return (
    <div className="space-y-5">
      {/* Hero Focus Card */}
      <div className="rounded-2xl border border-zinc-800 bg-zinc-900/70 p-6 space-y-5">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="space-y-1">
            <div className="flex items-center gap-2.5">
              <span
                className={`h-2.5 w-2.5 rounded-full ${
                  !daemonConnected
                    ? "bg-zinc-500"
                    : phase === "flow_running"
                    ? "bg-emerald-400 animate-pulse"
                    : phase === "break_running" || phase === "flow_paused"
                    ? "bg-amber-400"
                    : "bg-zinc-400"
                }`}
              />
              <h2 className="text-xl font-semibold text-zinc-100">{statusTitle}</h2>
              {config.enforcement.dry_run && (
                <span className="rounded-md border border-amber-500/40 bg-amber-500/10 px-2 py-0.5 text-[11px] font-medium text-amber-300">
                  Dry-run
                </span>
              )}
              {state?.active_schedule_name && (
                <span className="rounded-md border border-emerald-500/40 bg-emerald-500/10 px-2 py-0.5 text-[11px] font-medium text-emerald-300">
                  Scheduled: {state.active_schedule_name}
                </span>
              )}
            </div>
            <p className="text-xs text-zinc-400">{statusSubtitle}</p>
          </div>

          <div className="text-right">
            <div className="text-4xl font-semibold tracking-tight text-zinc-100 tabular-nums">
              {formatHMS(displaySecs)}
            </div>
            <div className="mt-1.5 flex items-center justify-end gap-1.5">
              {[0, 1, 2, 3].map((dot) => (
                <span
                  key={dot}
                  className={`h-1.5 rounded-full transition-all ${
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

        {/* Inline Profile + Duration Controls (when idle or on break) */}
        {(phase === "idle" || phase === "break_running") && (
          <div className="grid grid-cols-1 gap-3 border-t border-zinc-800/70 pt-4 sm:grid-cols-2">
            <div className="space-y-1.5">
              <span className="text-[11px] font-medium uppercase tracking-wider text-zinc-500">
                Profile
              </span>
              <div className="flex flex-wrap gap-1.5">
                {config.profiles.map((profile) => {
                  const selected = profile.id === activeProfileId;
                  return (
                    <button
                      key={profile.id}
                      onClick={() => onSwitchProfile(profile.id)}
                      disabled={!daemonConnected}
                      className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition cursor-pointer disabled:opacity-50 ${
                        selected
                          ? "border-emerald-500/60 bg-emerald-500/15 text-emerald-300"
                          : "border-zinc-800 bg-zinc-950/70 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                      }`}
                    >
                      {profile.name}
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="space-y-1.5">
              <span className="text-[11px] font-medium uppercase tracking-wider text-zinc-500">
                Duration
              </span>
              <div className="flex flex-wrap items-center gap-1.5">
                {[30, 60, 90].map((mins) => (
                  <button
                    key={mins}
                    onClick={() => onChangeMinutes(mins)}
                    className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition cursor-pointer ${
                      selectedMinutes === mins
                        ? "border-emerald-500/60 bg-emerald-500/15 text-emerald-300"
                        : "border-zinc-800 bg-zinc-950/70 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                    }`}
                  >
                    {mins}m
                  </button>
                ))}
                <div
                  className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-xs ${
                    ![30, 60, 90].includes(selectedMinutes)
                      ? "border-emerald-500/60 bg-emerald-500/15 text-emerald-200"
                      : "border-zinc-800 bg-zinc-950/70 text-zinc-400"
                  }`}
                >
                  <input
                    type="number"
                    min={0}
                    max={240}
                    value={
                      ![30, 60, 90].includes(selectedMinutes)
                        ? customDraft.trim() === ""
                          ? ""
                          : selectedMinutes
                        : customDraft
                    }
                    onFocus={() => {
                      if ([30, 60, 90].includes(selectedMinutes)) {
                        const n = clampFlowMinutes(customDraft, 45) ?? 45;
                        setCustomDraft(String(n));
                        onChangeMinutes(n);
                      } else {
                        setCustomDraft(String(selectedMinutes));
                      }
                    }}
                    onChange={(e) => {
                      const raw = e.target.value;
                      setCustomDraft(raw);
                      const parsed = clampFlowMinutes(raw, selectedMinutes);
                      if (parsed !== null) onChangeMinutes(parsed);
                    }}
                    onBlur={() => {
                      if (customDraft.trim() === "") {
                        setCustomDraft(String(selectedMinutes));
                      }
                    }}
                    className="w-10 bg-transparent text-center font-medium text-zinc-100 focus:outline-none"
                  />
                  <span className="text-zinc-500">m</span>
                </div>
              </div>
            </div>
          </div>
        )}

        {/* Primary Actions */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-zinc-800/70 pt-4">
          <div className="flex flex-wrap items-center gap-2">
            {!daemonConnected ? (
              <button
                onClick={onStartDaemon}
                disabled={startingDaemon}
                className="inline-flex items-center gap-2 rounded-xl bg-emerald-500 px-5 py-2.5 text-sm font-semibold text-zinc-950 hover:bg-emerald-400 disabled:opacity-70 transition cursor-pointer"
              >
                {startingDaemon ? (
                  <>
                    <Loader2 className="h-4 w-4 animate-spin" />
                    Starting...
                  </>
                ) : (
                  <>
                    <Play className="h-4 w-4" />
                    {daemonError ? "Retry Guard" : "Start Focus Guard"}
                  </>
                )}
              </button>
            ) : phase === "idle" || phase === "break_running" ? (
              <button
                onClick={onOpenPicker}
                className="inline-flex items-center gap-2 rounded-xl bg-emerald-500 px-5 py-2.5 text-sm font-semibold text-zinc-950 hover:bg-emerald-400 transition cursor-pointer"
              >
                <Play className="h-4 w-4" />
                Start Focus
              </button>
            ) : (
              <>
                <button
                  onClick={onPauseOrResume}
                  className="inline-flex items-center gap-2 rounded-xl border border-zinc-700 bg-zinc-800 px-4 py-2 text-sm font-medium text-zinc-100 hover:bg-zinc-700 transition cursor-pointer"
                >
                  {phase === "flow_running" ? (
                    <>
                      <Pause className="h-4 w-4" />
                      Pause
                    </>
                  ) : (
                    <>
                      <Play className="h-4 w-4" />
                      Resume
                    </>
                  )}
                </button>

                {phase === "flow_running" && (
                  <button
                    onClick={onStartBreak}
                    className="inline-flex items-center gap-2 rounded-xl border border-amber-500/40 bg-amber-500/15 px-4 py-2 text-sm font-medium text-amber-200 hover:bg-amber-500/25 transition cursor-pointer"
                  >
                    <Coffee className="h-4 w-4" />
                    Break
                  </button>
                )}

                <button
                  onClick={onKillSession}
                  className="inline-flex items-center gap-2 rounded-xl bg-rose-500/90 px-4 py-2 text-sm font-medium text-white hover:bg-rose-500 transition cursor-pointer"
                >
                  <ShieldOff className="h-4 w-4" />
                  End Session
                </button>
              </>
            )}
          </div>

          <button
            onClick={onPopOutTimer}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs font-medium text-zinc-300 hover:border-zinc-700 hover:text-zinc-100 transition cursor-pointer"
          >
            <PictureInPicture2 className="h-3.5 w-3.5 text-emerald-400" />
            Mini Timer
          </button>
        </div>

        {!daemonConnected && daemonError && (
          <div className="flex items-start gap-2 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
            <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
            <span>{daemonError}</span>
          </div>
        )}
      </div>

      {/* Compact Slots Summary */}
      <div className="space-y-2.5">
        <div className="flex items-center justify-between px-1">
          <h3 className="text-xs font-medium uppercase tracking-wider text-zinc-500">
            {activeProfile?.name ?? "Active"} Slots
          </h3>
          <span className="text-[11px] text-zinc-500">
            Toggle {config.hotkeys.toggle_session} · Profile {config.hotkeys.next_profile}
          </span>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {slots.map((slot) => (
            <div
              key={slot.slot_name}
              className="rounded-xl border border-zinc-800/80 bg-zinc-900/40 px-4 py-3 space-y-2"
            >
              <div className="flex items-center justify-between gap-2">
                <span className="text-sm font-medium text-zinc-100">{slot.slot_name}</span>
                <span className="text-[11px] text-zinc-400">
                  {slot.occupied_by ? (
                    <span className="font-mono text-emerald-400">
                      {slot.occupied_by} ({slot.open_windows})
                    </span>
                  ) : (
                    `Max ${slot.max_windows} win${slot.max_tabs ? ` · ${slot.max_tabs} tabs` : ""}`
                  )}
                </span>
              </div>

              <div className="flex flex-wrap gap-1.5">
                {slot.allowed_apps.map((app) => (
                  <span
                    key={app}
                    className="rounded-md bg-zinc-950 px-2 py-0.5 font-mono text-[11px] text-zinc-400"
                  >
                    {app.replace(/\.exe$/i, "")}
                  </span>
                ))}
              </div>
            </div>
          ))}
        </div>
      </div>

      <p className="text-center text-[11px] text-zinc-500">
        Docker, WSL &amp; editor terminals stay protected automatically.
      </p>
    </div>
  );
}
