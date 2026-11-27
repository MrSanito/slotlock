import { Download } from "lucide-react";
import {
  BarChart,
  Bar,
  XAxis,
  YAxis,
  Tooltip,
  ResponsiveContainer,
  CartesianGrid,
} from "recharts";
import type { StatsSummary } from "../types";

interface Props {
  stats: StatsSummary;
  onExportCsv: () => Promise<void>;
}

export function StatsView({ stats, onExportCsv }: Props) {
  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <div>
          <h3 className="font-medium text-zinc-100">Local Focus Stats (90-day retention)</h3>
          <p className="text-xs text-zinc-400">Stored strictly offline in events.jsonl.</p>
        </div>
        <button
          onClick={onExportCsv}
          className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
        >
          <Download className="h-3.5 w-3.5" />
          Export CSV
        </button>
      </div>

      <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4">
          <p className="text-xs text-zinc-400">Total Focus</p>
          <p className="mt-1 text-2xl font-semibold text-emerald-400">
            {stats.total_focus_minutes}m
          </p>
        </div>
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4">
          <p className="text-xs text-zinc-400">Windows Blocked</p>
          <p className="mt-1 text-2xl font-semibold text-zinc-100">{stats.total_blocks}</p>
        </div>
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4">
          <p className="text-xs text-zinc-400">Early Exits</p>
          <p className="mt-1 text-2xl font-semibold text-amber-300">{stats.early_exits}</p>
        </div>
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4">
          <p className="text-xs text-zinc-400">Top Distraction</p>
          <p className="mt-1 truncate font-mono text-sm font-semibold text-zinc-100">
            {stats.top_blocked_apps[0]?.app ?? "—"}
          </p>
        </div>
      </div>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
        <div className="lg:col-span-2 rounded-xl border border-zinc-800 bg-zinc-900/60 p-4 space-y-3">
          <h4 className="text-sm font-medium text-zinc-300">Focus Minutes & Blocks by Day</h4>
          {stats.days.length === 0 ? (
            <div className="flex h-56 items-center justify-center text-sm text-zinc-500">
              Start a focus session to record daily metrics.
            </div>
          ) : (
            <div className="h-56 w-full">
              <ResponsiveContainer width="100%" height="100%">
                <BarChart data={stats.days}>
                  <CartesianGrid strokeDasharray="3 3" stroke="#27272a" />
                  <XAxis dataKey="date" stroke="#a1a1aa" fontSize={11} />
                  <YAxis stroke="#a1a1aa" fontSize={11} />
                  <Tooltip
                    contentStyle={{
                      backgroundColor: "#09090b",
                      borderColor: "#27272a",
                      borderRadius: "8px",
                      fontSize: "12px",
                    }}
                  />
                  <Bar dataKey="focus_minutes" name="Focus (min)" fill="#10b981" radius={[4, 4, 0, 0]} />
                  <Bar dataKey="blocks" name="Blocks" fill="#f59e0b" radius={[4, 4, 0, 0]} />
                </BarChart>
              </ResponsiveContainer>
            </div>
          )}
        </div>

        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4 space-y-3">
          <h4 className="text-sm font-medium text-zinc-300">Top Blocked Apps</h4>
          {stats.top_blocked_apps.length === 0 ? (
            <p className="text-sm text-zinc-500">No blocks recorded yet.</p>
          ) : (
            <div className="space-y-2">
              {stats.top_blocked_apps.map((item) => (
                <div
                  key={item.app}
                  className="flex items-center justify-between rounded-lg bg-zinc-950/60 px-3 py-2 text-xs"
                >
                  <span className="font-mono text-zinc-200">{item.app}</span>
                  <span className="rounded bg-zinc-800 px-2 py-0.5 font-medium text-zinc-300">
                    {item.count}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
