import { useEffect, useRef, useState } from "react";
import { emit } from "@tauri-apps/api/event";
import { BarChart3, Coffee, MoreVertical, Pause, Play, RotateCcw, Square } from "lucide-react";
import {
  getSnapshot,
  hideFlowTimer,
  sendDaemonAction,
  showMainWindow,
} from "../api";
import type { UiSnapshot } from "../types";

function fmtTimer(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

export function FlowTimerWidget() {
  const [snap, setSnap] = useState<UiSnapshot | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [confirmKill, setConfirmKill] = useState(false);
  const prevPhaseRef = useRef<string | undefined>(undefined);
  const lastSummaryIdRef = useRef<string | null>(null);

  const refresh = async () => {
    try {
      const next = await getSnapshot();
      setSnap(next);

      const nextPhase = next.state?.flow_phase;
      const summary = next.state?.last_completed_summary;
      if (
        prevPhaseRef.current === "flow_running" &&
        nextPhase !== "flow_running" &&
        summary &&
        summary.completed &&
        summary.flow_id !== lastSummaryIdRef.current
      ) {
        lastSummaryIdRef.current = summary.flow_id;
        await emit("flow-summary", summary);
        await showMainWindow("dashboard");
      }
      prevPhaseRef.current = nextPhase;
    } catch {
      // ignore transient reconnect ticks
    }
  };

  useEffect(() => {
    refresh();
    const id = setInterval(refresh, 1000);
    return () => clearInterval(id);
  }, []);

  const st = snap?.state;
  const phase = st?.flow_phase ?? "idle";
  const defaultFlowSecs = ((snap?.config.session.flow_minutes ?? st?.flow_minutes ?? 25) || 25) * 60;

  let displaySecs = defaultFlowSecs;
  if (phase === "flow_running" || phase === "flow_paused") {
    displaySecs =
      st?.flow_remaining_secs != null
        ? st.flow_remaining_secs
        : st?.flow_elapsed_secs ?? defaultFlowSecs;
  } else if (phase === "break_running") {
    displaySecs = st?.flow_remaining_secs ?? 0;
  }

  const cycleCount = st?.flow_cycle_count ?? 0;
  const label =
    phase === "break_running"
      ? "Break"
      : phase === "flow_paused"
      ? "Paused"
      : "Flow";

  const handlePrimaryToggle = async () => {
    if (phase === "flow_running") {
      await sendDaemonAction({ type: "pause_flow" });
    } else if (phase === "flow_paused") {
      await sendDaemonAction({ type: "resume_flow" });
    } else if (phase === "break_running") {
      await sendDaemonAction({ type: "skip_break" });
      await showMainWindow("dashboard");
    } else {
      await showMainWindow("dashboard");
    }
    await refresh();
  };

  const requestKillConfirmation = () => {
    setMenuOpen(false);
    setConfirmKill(true);
  };

  const handleConfirmKill = async () => {
    setConfirmKill(false);
    await sendDaemonAction({ type: "force_end_session" });
    const next = await getSnapshot().catch(() => null);
    if (next) setSnap(next);
    const summary = next?.state?.last_completed_summary;
    if (summary) {
      lastSummaryIdRef.current = summary.flow_id;
      await emit("flow-summary", summary);
    }
    await showMainWindow("dashboard");
  };

  const handleReset = async () => {
    if (phase === "flow_running" || phase === "flow_paused") {
      await sendDaemonAction({ type: "reset_flow" });
      await refresh();
    }
  };

  const handleTakeBreak = async () => {
    await sendDaemonAction({ type: "start_break" });
    setMenuOpen(false);
    await refresh();
  };

  return (
    <div className="flex h-screen w-screen items-center justify-center bg-transparent p-3 select-none">
      <div className="relative flex h-full w-full flex-col justify-between rounded-[22px] border border-zinc-900/12 bg-[#f7faf8] px-3.5 py-2.5 text-zinc-900 shadow-[0_4px_12px_rgba(15,23,42,0.18)]">
        {/* Top bar (draggable region) */}
        <div
          data-tauri-drag-region
          className="flex items-center justify-between cursor-move"
        >
          <div data-tauri-drag-region className="flex items-center gap-1.5">
            <span
              className={`h-2 w-2 rounded-full ${
                phase === "flow_running"
                  ? "bg-emerald-700 animate-pulse"
                  : phase === "break_running"
                  ? "bg-amber-500"
                  : phase === "flow_paused"
                  ? "bg-amber-400"
                  : "bg-zinc-400"
              }`}
            />
            <span
              data-tauri-drag-region
              className="text-[10px] font-medium text-zinc-500"
            >
              {phase === "flow_running"
                ? "Locked"
                : phase === "break_running"
                ? "Free Break"
                : phase === "flow_paused"
                ? "Unlocked"
                : "Ready"}
            </span>
          </div>

          <div className="flex items-center gap-0.5">
            <button
              onClick={handleReset}
              disabled={phase !== "flow_running" && phase !== "flow_paused"}
              className="rounded-md p-1 text-zinc-500 hover:bg-emerald-900/10 hover:text-zinc-800 disabled:opacity-35 cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-emerald-700/40"
              title="Reset flow timer"
            >
              <RotateCcw className="h-3.5 w-3.5" />
            </button>
            <button
              onClick={() => showMainWindow("stats")}
              className="rounded-md p-1 text-zinc-500 hover:bg-emerald-900/10 hover:text-zinc-800 cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-emerald-700/40"
              title="Open Statistics"
            >
              <BarChart3 className="h-3.5 w-3.5" />
            </button>
            <button
              onClick={() => setMenuOpen((o) => !o)}
              className="rounded-md p-1 text-zinc-500 hover:bg-emerald-900/10 hover:text-zinc-800 cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-emerald-700/40"
              title="Options"
            >
              <MoreVertical className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {/* Center label + big timer + 4 progress dots */}
        <div
          data-tauri-drag-region
          className="flex flex-col items-center justify-center cursor-move"
        >
          <span
            data-tauri-drag-region
            className="text-xs font-medium tracking-wide text-zinc-600"
          >
            {label}
          </span>
          <div
            data-tauri-drag-region
            className="text-[33px] font-semibold leading-none tracking-tight text-zinc-950 tabular-nums"
          >
            {fmtTimer(displaySecs)}
          </div>
          <div className="mt-1.5 flex items-center gap-1.5">
            {[0, 1, 2, 3].map((dot) => {
              const filled = dot < cycleCount;
              const active = dot === cycleCount && phase === "flow_running";
              return (
                <span
                  key={dot}
                  className={`h-1.5 rounded-full transition-all ${
                    active
                      ? "w-4 bg-[#14533c]"
                      : filled
                      ? "w-1.5 bg-[#14533c]"
                      : "w-1.5 bg-zinc-300"
                  }`}
                />
              );
            })}
          </div>
        </div>

        {/* Controls matching screenshot */}
        <div className="flex items-center justify-center gap-2">
          <button
            onClick={handlePrimaryToggle}
            className="flex h-7 w-7 items-center justify-center rounded-full border border-emerald-900/20 bg-emerald-900/10 text-[#14533c] hover:bg-emerald-900/20 transition cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-emerald-700/40"
            title={
              phase === "flow_running"
                ? "Pause Flow"
                : phase === "flow_paused"
                ? "Resume Flow"
                : "Open SlotLock"
            }
          >
            {phase === "flow_running" ? (
              <Pause className="h-3.5 w-3.5" />
            ) : (
              <Play className="h-3.5 w-3.5 ml-0.5" />
            )}
          </button>

          {phase !== "idle" && (
            <button
              onClick={requestKillConfirmation}
              className="inline-flex h-7 items-center gap-1 rounded-full bg-rose-600/10 px-2.5 text-[11px] font-medium text-rose-700 hover:bg-rose-600/20 transition cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-rose-600/40"
              title="End Flow session"
            >
              <Square className="h-2.5 w-2.5 fill-current" />
              Kill
            </button>
          )}
        </div>

        {confirmKill && (
          <div className="absolute inset-0 z-30 flex flex-col justify-between rounded-[22px] bg-[#f7faf8]/98 p-3.5 text-center backdrop-blur-xs">
            <div className="mt-1 space-y-1">
              <p className="text-xs font-semibold text-zinc-900">
                Are you sure you want to exit?
              </p>
              <p className="text-[11px] text-zinc-600">
                All app restrictions will be lifted right away.
              </p>
            </div>
            <div className="flex items-center justify-center gap-2">
              <button
                onClick={() => setConfirmKill(false)}
                className="rounded-lg border border-zinc-300 bg-white px-3 py-1.5 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 cursor-pointer focus:outline-none"
              >
                Keep Focusing
              </button>
              <button
                onClick={handleConfirmKill}
                className="rounded-lg bg-rose-600 px-3 py-1.5 text-[11px] font-semibold text-white hover:bg-rose-500 cursor-pointer focus:outline-none"
              >
                Yes, Exit
              </button>
            </div>
          </div>
        )}

        {menuOpen && (
          <div className="absolute right-2 top-8 z-20 w-44 rounded-xl border border-zinc-200 bg-white p-1 text-xs text-zinc-700 shadow-xl">
            <button
              onClick={() => {
                setMenuOpen(false);
                showMainWindow("dashboard");
              }}
              className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left hover:bg-zinc-100 cursor-pointer"
            >
              Open Dashboard
            </button>
            {phase === "flow_running" && (
              <button
                onClick={handleTakeBreak}
                className="flex w-full items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-left hover:bg-zinc-100 cursor-pointer"
              >
                <Coffee className="h-3.5 w-3.5 text-amber-600" />
                Take Break (Unlock)
              </button>
            )}
            {phase !== "idle" && (
              <button
                onClick={requestKillConfirmation}
                className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left text-rose-600 hover:bg-rose-50 cursor-pointer"
              >
                Kill Session (Unlock All)
              </button>
            )}
            <button
              onClick={() => {
                setMenuOpen(false);
                hideFlowTimer();
              }}
              className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left text-zinc-500 hover:bg-zinc-100 cursor-pointer"
            >
              Hide Timer Overlay
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
