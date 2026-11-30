import { useEffect, useRef, useState } from "react";
import { emit } from "@tauri-apps/api/event";
import { LogicalSize } from "@tauri-apps/api/dpi";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { BarChart3, Coffee, MoreVertical, Pause, Play, RotateCcw, Square } from "lucide-react";
import {
  getLiveState,
  hideFlowTimer,
  sendDaemonAction,
  showMainWindow,
} from "../api";
import type { DaemonStatePayload } from "../types";
import { formatHMS } from "../utils/format";

type ResizeDirection = Parameters<
  ReturnType<typeof getCurrentWebviewWindow>["startResizeDragging"]
>[0];

const WIDGET_SIZE_KEY = "slotlock.widgetSize.v1";

const RESIZE_HANDLES: { dir: ResizeDirection; className: string; ariaLabel: string }[] = [
  {
    dir: "North",
    className: "left-3 right-3 top-0 h-2.5 cursor-n-resize",
    ariaLabel: "Resize top edge",
  },
  {
    dir: "South",
    className: "left-3 right-3 bottom-0 h-2.5 cursor-s-resize",
    ariaLabel: "Resize bottom edge",
  },
  {
    dir: "West",
    className: "top-3 bottom-3 left-0 w-2.5 cursor-w-resize",
    ariaLabel: "Resize left edge",
  },
  {
    dir: "East",
    className: "top-3 bottom-3 right-0 w-2.5 cursor-e-resize",
    ariaLabel: "Resize right edge",
  },
  {
    dir: "NorthWest",
    className: "top-0 left-0 h-4 w-4 cursor-nwse-resize",
    ariaLabel: "Resize top-left corner",
  },
  {
    dir: "NorthEast",
    className: "top-0 right-0 h-4 w-4 cursor-nesw-resize",
    ariaLabel: "Resize top-right corner",
  },
  {
    dir: "SouthWest",
    className: "bottom-0 left-0 h-4 w-4 cursor-nesw-resize",
    ariaLabel: "Resize bottom-left corner",
  },
  {
    dir: "SouthEast",
    className: "bottom-0 right-0 h-4 w-4 cursor-nwse-resize",
    ariaLabel: "Resize bottom-right corner",
  },
];

function startWidgetResize(dir: ResizeDirection, e: React.MouseEvent) {
  e.preventDefault();
  e.stopPropagation();
  void getCurrentWebviewWindow()
    .startResizeDragging(dir)
    .catch(() => {});
}

export function FlowTimerWidget() {
  const [st, setSt] = useState<DaemonStatePayload | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [confirmKill, setConfirmKill] = useState(false);
  const [cardSize, setCardSize] = useState({ w: 268, h: 184 });
  const cardRef = useRef<HTMLDivElement | null>(null);
  const prevPhaseRef = useRef<string | undefined>(undefined);
  const lastSummaryIdRef = useRef<string | null>(null);

  const refresh = async () => {
    try {
      const next = await getLiveState();
      if (!next) return;
      setSt(next);

      const nextPhase = next.flow_phase;
      const summary = next.last_completed_summary;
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

  useEffect(() => {
    try {
      const raw = localStorage.getItem(WIDGET_SIZE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as { width?: number; height?: number };
        const w = Number(parsed?.width);
        const h = Number(parsed?.height);
        if (Number.isFinite(w) && Number.isFinite(h) && w >= 210 && h >= 152 && w <= 640 && h <= 480) {
          void getCurrentWebviewWindow()
            .setSize(new LogicalSize(Math.round(w), Math.round(h)))
            .catch(() => {});
        }
      }
    } catch {
      // ignore invalid saved widget dimensions
    }

    let saveTimer: ReturnType<typeof setTimeout> | null = null;
    const onResize = () => {
      if (saveTimer) clearTimeout(saveTimer);
      saveTimer = setTimeout(() => {
        try {
          localStorage.setItem(
            WIDGET_SIZE_KEY,
            JSON.stringify({ width: window.innerWidth, height: window.innerHeight })
          );
        } catch {
          // ignore storage quota errors
        }
      }, 200);
    };
    window.addEventListener("resize", onResize);

    const el = cardRef.current;
    const ro =
      el && typeof ResizeObserver !== "undefined"
        ? new ResizeObserver((entries) => {
            const rect = entries[0]?.contentRect;
            if (rect && rect.width > 0 && rect.height > 0) {
              setCardSize({ w: rect.width, h: rect.height });
            }
          })
        : null;
    if (el && ro) ro.observe(el);

    return () => {
      if (saveTimer) clearTimeout(saveTimer);
      window.removeEventListener("resize", onResize);
      ro?.disconnect();
    };
  }, []);

  const phase = st?.flow_phase ?? "idle";
  const defaultFlowSecs = ((st?.flow_minutes ?? 30) || 30) * 60;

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
    const next = await getLiveState().catch(() => null);
    if (next) setSt(next);
    const summary = next?.last_completed_summary;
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

  const scale = Math.max(
    0.75,
    Math.min(2.25, Math.min(cardSize.w / 264, cardSize.h / 180))
  );
  const timerFontPx = Math.round(33 * scale);
  const labelFontPx = Math.round(12 * Math.min(1.5, Math.max(0.88, scale)));
  const statusFontPx = Math.round(10 * Math.min(1.35, Math.max(0.9, scale)));
  const ctlScale = Math.min(1.45, Math.max(0.88, scale));
  const dotHeightPx = Math.max(5, Math.round(6 * Math.min(1.4, ctlScale)));

  return (
    <div className="group relative flex h-screen w-screen items-center justify-center bg-transparent p-2.5 select-none">
      {/* Native-feeling frameless resize zones across all 4 sides and 4 corners */}
      {RESIZE_HANDLES.map((h) => (
        <div
          key={h.dir}
          aria-label={h.ariaLabel}
          onMouseDown={(e) => startWidgetResize(h.dir, e)}
          className={`fixed z-40 bg-black/[0.004] ${h.className}`}
        />
      ))}

      <div
        ref={cardRef}
        className="relative flex h-full w-full flex-col justify-between overflow-hidden rounded-[22px] border border-zinc-900/12 bg-[#f7faf8] px-3.5 py-2.5 text-zinc-900 shadow-[0_4px_12px_rgba(15,23,42,0.18)]"
      >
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
              style={{ fontSize: `${statusFontPx}px` }}
              className="font-medium text-zinc-500"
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

        {/* Center label + scalable timer + 4 progress dots */}
        <div
          data-tauri-drag-region
          className="flex flex-1 flex-col items-center justify-center cursor-move"
        >
          <span
            data-tauri-drag-region
            style={{ fontSize: `${labelFontPx}px` }}
            className="font-medium tracking-wide text-zinc-600"
          >
            {label}
          </span>
          <div
            data-tauri-drag-region
            style={{ fontSize: `${timerFontPx}px` }}
            className="mt-0.5 font-semibold leading-none tracking-tight text-zinc-950 tabular-nums"
          >
            {formatHMS(displaySecs)}
          </div>
          <div className="mt-2 flex items-center gap-1.5">
            {[0, 1, 2, 3].map((dot) => {
              const filled = dot < cycleCount;
              const active = dot === cycleCount && phase === "flow_running";
              return (
                <span
                  key={dot}
                  style={{
                    height: `${dotHeightPx}px`,
                    width: `${active ? dotHeightPx * 2.6 : dotHeightPx}px`,
                  }}
                  className={`rounded-full transition-all ${
                    active || filled ? "bg-[#14533c]" : "bg-zinc-300"
                  }`}
                />
              );
            })}
          </div>
        </div>

        {/* Controls */}
        <div className="flex items-center justify-center gap-2">
          <button
            onClick={handlePrimaryToggle}
            style={{
              height: `${Math.round(28 * ctlScale)}px`,
              width: `${Math.round(28 * ctlScale)}px`,
            }}
            className="flex items-center justify-center rounded-full border border-emerald-900/20 bg-emerald-900/10 text-[#14533c] hover:bg-emerald-900/20 transition cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-emerald-700/40"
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
              style={{
                height: `${Math.round(28 * ctlScale)}px`,
                fontSize: `${Math.round(11 * Math.min(1.25, ctlScale))}px`,
              }}
              className="inline-flex items-center gap-1 rounded-full bg-rose-600/10 px-2.5 font-medium text-rose-700 hover:bg-rose-600/20 transition cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-rose-600/40"
              title="End Flow session"
            >
              <Square className="h-2.5 w-2.5 fill-current" />
              Kill
            </button>
          )}
        </div>

        {/* Subtle corner resize grip cue */}
        <div
          onMouseDown={(e) => startWidgetResize("SouthEast", e)}
          aria-hidden="true"
          className="pointer-events-auto absolute bottom-1.5 right-2 flex h-3 w-3 cursor-nwse-resize items-end justify-end opacity-25 transition-opacity group-hover:opacity-65"
        >
          <span className="block h-1.5 w-1.5 border-b-[1.5px] border-r-[1.5px] border-zinc-500 rounded-br-[2px]" />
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
