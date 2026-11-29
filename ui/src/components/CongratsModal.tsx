import { useEffect, useState } from "react";
import { AppWindow, BarChart3, Clock, ShieldCheck, Sparkles, Trophy, X } from "lucide-react";
import { getAppIcons } from "../api";
import type { CompletedFlowSummary } from "../types";

interface Props {
  summary: CompletedFlowSummary | null;
  onClose: () => void;
  onViewStats: () => void;
}

function fmtHMS(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

export function CongratsModal({ summary, onClose, onViewStats }: Props) {
  const [icons, setIcons] = useState<Record<string, string>>({});

  useEffect(() => {
    if (!summary || summary.apps_used.length === 0) {
      setIcons({});
      return;
    }
    const paths = summary.apps_used.map((a) => a.exe_path).filter(Boolean);
    if (paths.length === 0) return;
    getAppIcons(paths)
      .then((res) => setIcons(res))
      .catch(() => {});
  }, [summary?.flow_id]);

  if (!summary) return null;

  const mins = Math.round(summary.duration_secs / 60);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs">
      <div className="w-full max-w-lg rounded-2xl border border-emerald-500/30 bg-zinc-950 p-6 shadow-2xl space-y-5">
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-3">
            <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-2xl bg-emerald-500/15 text-emerald-400 ring-1 ring-emerald-500/30">
              {summary.completed ? (
                <Trophy className="h-6 w-6" />
              ) : (
                <Sparkles className="h-6 w-6" />
              )}
            </div>
            <div>
              <h3 className="text-lg font-semibold text-zinc-100">
                {summary.completed
                  ? "Congrats! Focus Session Complete"
                  : "Great Work! Session Wrapped Up"}
              </h3>
              <p className="text-xs text-zinc-400">
                You stayed productive in {summary.profile_name} mode · All restrictions lifted.
              </p>
            </div>
          </div>

          <button
            onClick={onClose}
            className="rounded-lg p-1 text-zinc-500 hover:bg-zinc-900 hover:text-zinc-200 cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="grid grid-cols-3 gap-3">
          <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-3">
            <div className="flex items-center gap-1.5 text-[11px] text-zinc-400">
              <Clock className="h-3.5 w-3.5 text-emerald-400" />
              Time Focused
            </div>
            <div className="mt-1 text-base font-semibold text-zinc-100 tabular-nums">
              {fmtHMS(summary.duration_secs)}
            </div>
            <div className="text-[11px] text-zinc-500">{mins} minute(s)</div>
          </div>

          <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-3">
            <div className="flex items-center gap-1.5 text-[11px] text-zinc-400">
              <ShieldCheck className="h-3.5 w-3.5 text-emerald-400" />
              Blocked
            </div>
            <div className="mt-1 text-base font-semibold text-zinc-100 tabular-nums">
              {summary.blocks_count}
            </div>
            <div className="text-[11px] text-zinc-500">Distraction(s)</div>
          </div>

          <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-3">
            <div className="flex items-center gap-1.5 text-[11px] text-zinc-400">
              <Sparkles className="h-3.5 w-3.5 text-emerald-400" />
              Status
            </div>
            <div className="mt-1 text-base font-semibold text-emerald-300">
              {summary.completed ? "Completed" : "Ended"}
            </div>
            <div className="text-[11px] text-zinc-500">Saved locally</div>
          </div>
        </div>

        <div className="space-y-2.5">
          <p className="text-xs font-medium uppercase tracking-wider text-zinc-400">
            Apps you were productive on
          </p>
          {summary.apps_used.length === 0 ? (
            <div className="rounded-xl border border-zinc-800 bg-zinc-900/40 px-4 py-3 text-xs text-zinc-400">
              Deep workspace session — all protected tools kept running cleanly.
            </div>
          ) : (
            <div className="grid max-h-44 grid-cols-1 gap-2 overflow-y-auto sm:grid-cols-2">
              {summary.apps_used.map((app) => {
                const iconUrl = app.exe_path ? icons[app.exe_path] : undefined;
                return (
                  <div
                    key={app.exe_name}
                    className="flex items-center gap-2.5 rounded-xl border border-zinc-800 bg-zinc-900/60 px-3 py-2"
                  >
                    {iconUrl ? (
                      <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-zinc-200/15 ring-1 ring-white/15 p-1">
                        <img src={iconUrl} alt="" className="h-full w-full object-contain" />
                      </div>
                    ) : (
                      <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-zinc-800 text-zinc-400">
                        <AppWindow className="h-4 w-4" />
                      </div>
                    )}
                    <div className="min-w-0">
                      <p className="truncate text-xs font-medium text-zinc-100">
                        {app.exe_name.replace(/\.exe$/i, "")}
                      </p>
                      <p className="truncate font-mono text-[10px] text-zinc-500">
                        {app.exe_name}
                      </p>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2.5 border-t border-zinc-800/80 pt-4">
          <button
            onClick={onViewStats}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-4 py-2 text-xs font-medium text-zinc-200 hover:bg-zinc-800 cursor-pointer"
          >
            <BarChart3 className="h-3.5 w-3.5 text-emerald-400" />
            View Statistics
          </button>
          <button
            onClick={onClose}
            className="rounded-lg bg-emerald-500 px-5 py-2 text-xs font-semibold text-zinc-950 hover:bg-emerald-400 cursor-pointer"
          >
            Done
          </button>
        </div>
      </div>
    </div>
  );
}
