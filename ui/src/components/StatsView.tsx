import { useEffect, useState } from "react";
import {
  Bar,
  BarChart,
  CartesianGrid,
  Cell,
  Line,
  LineChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import {
  BarChart2,
  ChevronLeft,
  ChevronRight,
  Download,
  Flame,
  Shield,
  Target,
  TrendingUp,
} from "lucide-react";
import { exportHistoryBackup, queryStats } from "../api";
import type { PeriodBucket, PeriodStatsSummary, StatsGranularity } from "../types";
import { formatDuration } from "../utils/format";

interface Props {
  initialStats: PeriodStatsSummary | null;
  dataDir: string;
  onToast: (msg: string) => void;
}

const EMPTY_STATS: PeriodStatsSummary = {
  granularity: "week",
  offset: 0,
  period_label: "This Week",
  flows_started: 0,
  flows_completed: 0,
  focus_minutes: 0,
  breaks_started: 0,
  breaks_completed: 0,
  break_minutes: 0,
  blocks_count: 0,
  all_time_focus_minutes: 0,
  all_time_flows: 0,
  daily_goal_minutes: 120,
  today_focus_minutes: 0,
  current_streak_days: 0,
  longest_streak_days: 0,
  buckets: [],
  top_blocked_apps: [],
};

type StatsMetric = "minutes" | "sessions";
type ChartKind = "line" | "bar";

const GRANULARITY_TABS: { id: StatsGranularity; label: string }[] = [
  { id: "day", label: "D" },
  { id: "week", label: "W" },
  { id: "month", label: "M" },
  { id: "year", label: "Y" },
];

const METRIC_TABS: { id: StatsMetric; label: string }[] = [
  { id: "minutes", label: "Minutes" },
  { id: "sessions", label: "Sessions" },
];

interface CustomTooltipProps {
  active?: boolean;
  payload?: Array<{ payload: PeriodBucket }>;
}

function ChartTooltip({ active, payload }: CustomTooltipProps) {
  if (!active || !payload || payload.length === 0) return null;
  const bucket = payload[0].payload;
  return (
    <div className="rounded-xl border border-zinc-700 bg-zinc-950/95 px-3 py-2 text-xs shadow-xl">
      <div className="font-semibold text-zinc-100">{bucket.sub_label}</div>
      <div className="mt-1 flex items-center justify-between gap-4 text-emerald-300">
        <span>Focused</span>
        <span className="font-semibold tabular-nums">
          {bucket.focus_minutes} min ({formatDuration(bucket.focus_minutes)})
        </span>
      </div>
      <div className="mt-0.5 flex items-center justify-between gap-4 text-zinc-400">
        <span>Sessions</span>
        <span className="font-semibold text-zinc-200 tabular-nums">{bucket.flows}</span>
      </div>
    </div>
  );
}

export function StatsView({ initialStats, dataDir, onToast }: Props) {
  const [granularity, setGranularity] = useState<StatsGranularity>(
    initialStats?.granularity ?? "week"
  );
  const [metric, setMetric] = useState<StatsMetric>("minutes");
  const [chartKind, setChartKind] = useState<ChartKind>("line");
  const [offset, setOffset] = useState<number>(0);
  const [stats, setStats] = useState<PeriodStatsSummary>(initialStats ?? EMPTY_STATS);
  const [loading, setLoading] = useState(!initialStats);

  const loadPeriod = async (g: StatsGranularity, off: number, silent = false) => {
    if (!silent) setLoading(true);
    try {
      const next = await queryStats(g, off);
      setStats(next);
    } catch (e) {
      if (!silent) onToast(String(e));
    } finally {
      if (!silent) setLoading(false);
    }
  };

  useEffect(() => {
    loadPeriod(granularity, offset);
    const id = setInterval(() => loadPeriod(granularity, offset, true), 5000);
    return () => clearInterval(id);
  }, [granularity, offset]);

  const dataKey = metric === "minutes" ? "focus_minutes" : "flows";
  const maxBlocked = Math.max(1, ...stats.top_blocked_apps.map((b) => b.count));
  const dailyGoal = stats.daily_goal_minutes ?? 120;
  const todayMins = stats.today_focus_minutes ?? 0;
  const goalPct = dailyGoal > 0 ? Math.min(100, Math.round((todayMins / dailyGoal) * 100)) : 0;
  const currentStreak = stats.current_streak_days ?? 0;
  const longestStreak = stats.longest_streak_days ?? 0;

  const handleExport = async () => {
    try {
      const res = await exportHistoryBackup();
      onToast(`Saved CSV & JSON backup in ${res.csv_path}`);
    } catch (e) {
      onToast(String(e));
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <h2 className="text-xl font-semibold text-zinc-100">Statistics</h2>
          <p className="text-xs text-zinc-400 break-words">
            All-time total: {stats.all_time_focus_minutes} min (
            {formatDuration(stats.all_time_focus_minutes)}) across {stats.all_time_flows}{" "}
            {stats.all_time_flows === 1 ? "session" : "sessions"}
          </p>
        </div>
        <button
          onClick={handleExport}
          className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
        >
          <Download className="h-3.5 w-3.5" />
          Export CSV &amp; Backup
        </button>
      </div>

      {/* Daily Goal & Streak Strip */}
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4 sm:col-span-2 space-y-2">
          <div className="flex items-center justify-between text-xs">
            <span className="inline-flex items-center gap-1.5 font-medium text-zinc-300">
              <Target className="h-3.5 w-3.5 text-emerald-400" />
              Today&apos;s Focus Goal
            </span>
            <span className="font-semibold text-zinc-100 tabular-nums">
              {todayMins} / {dailyGoal > 0 ? `${dailyGoal} min (${goalPct}%)` : "No goal set"}
            </span>
          </div>
          {dailyGoal > 0 && (
            <div className="h-2 overflow-hidden rounded-full bg-zinc-800">
              <div
                className="h-full rounded-full bg-emerald-500 transition-all"
                style={{ width: `${goalPct}%` }}
              />
            </div>
          )}
        </div>

        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4 flex items-center justify-between">
          <div>
            <p className="inline-flex items-center gap-1.5 text-xs font-medium text-zinc-400">
              <Flame className="h-3.5 w-3.5 text-amber-400" />
              Current Streak
            </p>
            <p className="mt-1 text-xl font-bold text-zinc-100 tabular-nums">
              {currentStreak} {currentStreak === 1 ? "day" : "days"}
            </p>
          </div>
          <div className="text-right">
            <p className="text-[11px] text-zinc-500">Best</p>
            <p className="text-sm font-semibold text-zinc-300 tabular-nums">{longestStreak}d</p>
          </div>
        </div>
      </div>

      {/* Main Statistics card with Recharts */}
      <div className="rounded-2xl border border-zinc-800 bg-zinc-900/75 p-5 sm:p-6 space-y-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          {/* D | W | M | Y segmented switcher */}
          <div className="grid min-w-[200px] flex-1 max-w-xs grid-cols-4 rounded-xl bg-zinc-950 p-1 border border-zinc-800">
            {GRANULARITY_TABS.map((item) => {
              const active = granularity === item.id;
              return (
                <button
                  key={item.id}
                  onClick={() => {
                    setGranularity(item.id);
                    setOffset(0);
                  }}
                  className={`rounded-lg py-1.5 text-xs font-semibold transition cursor-pointer ${
                    active
                      ? "bg-zinc-800 text-zinc-100 shadow-xs"
                      : "text-zinc-500 hover:text-zinc-300"
                  }`}
                >
                  {item.label}
                </button>
              );
            })}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {/* Minutes (first/default) vs Sessions */}
            <div className="grid grid-cols-2 rounded-xl bg-zinc-950 p-1 border border-zinc-800">
              {METRIC_TABS.map((item) => {
                const active = metric === item.id;
                return (
                  <button
                    key={item.id}
                    onClick={() => setMetric(item.id)}
                    className={`rounded-lg px-3 py-1.5 text-xs font-semibold transition cursor-pointer ${
                      active
                        ? "bg-emerald-500/20 text-emerald-300"
                        : "text-zinc-500 hover:text-zinc-300"
                    }`}
                  >
                    {item.label}
                  </button>
                );
              })}
            </div>

            {/* Line (first/default) vs Bar Chart Switcher */}
            <div className="grid grid-cols-2 rounded-xl bg-zinc-950 p-1 border border-zinc-800">
              <button
                onClick={() => setChartKind("line")}
                className={`inline-flex items-center justify-center rounded-lg px-2.5 py-1.5 text-xs transition cursor-pointer ${
                  chartKind === "line"
                    ? "bg-zinc-800 text-zinc-100"
                    : "text-zinc-500 hover:text-zinc-300"
                }`}
                title="Line Chart"
              >
                <TrendingUp className="h-3.5 w-3.5" />
              </button>
              <button
                onClick={() => setChartKind("bar")}
                className={`inline-flex items-center justify-center rounded-lg px-2.5 py-1.5 text-xs transition cursor-pointer ${
                  chartKind === "bar"
                    ? "bg-zinc-800 text-zinc-100"
                    : "text-zinc-500 hover:text-zinc-300"
                }`}
                title="Bar Chart"
              >
                <BarChart2 className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        </div>

        {/* Hero metric (Minutes first) + Period navigation */}
        <div className="text-center space-y-1.5">
          <div className="text-3xl font-bold tracking-tight text-zinc-100 tabular-nums">
            {metric === "minutes"
              ? `${stats.focus_minutes} ${stats.focus_minutes === 1 ? "Minute" : "Minutes"}`
              : `${stats.flows_started} ${stats.flows_started === 1 ? "Session" : "Sessions"}`}
          </div>
          <div className="text-xs text-zinc-400">
            {metric === "minutes"
              ? `${formatDuration(stats.focus_minutes)} · ${stats.flows_started} ${
                  stats.flows_started === 1 ? "session" : "sessions"
                }`
              : `${stats.focus_minutes} min (${formatDuration(stats.focus_minutes)}) focused`}
          </div>
          <div className="flex items-center justify-center gap-6 pt-1 text-sm text-zinc-400">
            <button
              onClick={() => setOffset((o) => o - 1)}
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 cursor-pointer"
              title="Previous period"
            >
              <ChevronLeft className="h-4 w-4" />
            </button>
            <span className="min-w-[160px] font-medium text-zinc-200">
              {stats.period_label}
            </span>
            <button
              onClick={() => setOffset((o) => Math.min(0, o + 1))}
              disabled={offset >= 0}
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 disabled:opacity-30 cursor-pointer"
              title="Next period"
            >
              <ChevronRight className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Responsive Recharts Container (Line first, then Bar) */}
        <div className={`h-56 w-full ${loading ? "opacity-60" : ""}`}>
          <ResponsiveContainer width="100%" height="100%">
            {chartKind === "line" ? (
              <LineChart
                data={stats.buckets}
                margin={{ top: 10, right: 12, left: -16, bottom: 0 }}
              >
                <CartesianGrid
                  vertical={false}
                  stroke="#27272a"
                  strokeDasharray="3 3"
                />
                <XAxis
                  dataKey="label"
                  axisLine={false}
                  tickLine={false}
                  interval={0}
                  tick={{ fill: "#71717a", fontSize: 11 }}
                />
                <YAxis
                  allowDecimals={false}
                  axisLine={false}
                  tickLine={false}
                  tick={{ fill: "#71717a", fontSize: 11 }}
                  tickFormatter={(v) => (metric === "minutes" ? `${v}m` : `${v}`)}
                />
                <Tooltip content={<ChartTooltip />} />
                <Line
                  type="monotone"
                  dataKey={dataKey}
                  stroke="#34d399"
                  strokeWidth={2.5}
                  dot={{ r: 3.5, fill: "#156145", stroke: "#34d399", strokeWidth: 1.5 }}
                  activeDot={{ r: 5.5, fill: "#34d399", stroke: "#09090b", strokeWidth: 2 }}
                />
              </LineChart>
            ) : (
              <BarChart
                data={stats.buckets}
                margin={{ top: 10, right: 8, left: -16, bottom: 0 }}
              >
                <CartesianGrid
                  vertical={false}
                  stroke="#27272a"
                  strokeDasharray="3 3"
                />
                <XAxis
                  dataKey="label"
                  axisLine={false}
                  tickLine={false}
                  interval={0}
                  tick={{ fill: "#71717a", fontSize: 11 }}
                />
                <YAxis
                  allowDecimals={false}
                  axisLine={false}
                  tickLine={false}
                  tick={{ fill: "#71717a", fontSize: 11 }}
                  tickFormatter={(v) => (metric === "minutes" ? `${v}m` : `${v}`)}
                />
                <Tooltip
                  cursor={{ fill: "rgba(255,255,255,0.04)" }}
                  content={<ChartTooltip />}
                />
                <Bar
                  dataKey={dataKey}
                  radius={[8, 8, 4, 4]}
                  maxBarSize={36}
                  background={{ fill: "#18181b", radius: 8 }}
                >
                  {stats.buckets.map((entry, index) => (
                    <Cell
                      key={`cell-${index}`}
                      fill={entry.is_current ? "#34d399" : "#156145"}
                    />
                  ))}
                </Bar>
              </BarChart>
            )}
          </ResponsiveContainer>
        </div>

        {/* Focus & Sessions + Breaks summary rows */}
        <div className="grid grid-cols-1 gap-6 border-t border-zinc-800 pt-5 md:grid-cols-2">
          <div className="min-w-0 space-y-2.5">
            <h3 className="text-sm font-semibold text-zinc-200">Focus &amp; Sessions</h3>
            <div className="flex items-center justify-between border-b border-zinc-800/60 pb-2 text-sm">
              <span className="text-zinc-400">Minutes Focused</span>
              <span className="font-semibold text-emerald-400 tabular-nums">
                {stats.focus_minutes}m ({formatDuration(stats.focus_minutes)})
              </span>
            </div>
            <div className="flex items-center justify-between border-b border-zinc-800/60 pb-2 text-sm">
              <span className="text-zinc-400">Sessions Started</span>
              <span className="font-semibold text-zinc-100 tabular-nums">
                {stats.flows_started}
              </span>
            </div>
            <div className="flex items-center justify-between text-sm">
              <span className="text-zinc-400">Sessions Completed</span>
              <span className="font-semibold text-zinc-100 tabular-nums">
                {stats.flows_completed}
              </span>
            </div>
          </div>

          <div className="min-w-0 space-y-2.5">
            <h3 className="text-sm font-semibold text-zinc-200">Breaks</h3>
            <div className="flex items-center justify-between border-b border-zinc-800/60 pb-2 text-sm">
              <span className="text-zinc-400">Break Minutes</span>
              <span className="font-semibold text-zinc-100 tabular-nums">
                {stats.break_minutes}m
              </span>
            </div>
            <div className="flex items-center justify-between border-b border-zinc-800/60 pb-2 text-sm">
              <span className="text-zinc-400">Started</span>
              <span className="font-semibold text-zinc-100 tabular-nums">
                {stats.breaks_started}
              </span>
            </div>
            <div className="flex items-center justify-between text-sm">
              <span className="text-zinc-400">Completed</span>
              <span className="font-semibold text-zinc-100 tabular-nums">
                {stats.breaks_completed}
              </span>
            </div>
          </div>
        </div>
      </div>

      {/* Distractions stopped bar list & responsive durable history card */}
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        <div className="min-w-0 rounded-xl border border-zinc-800 bg-zinc-900/60 p-4 space-y-3">
          <h4 className="text-sm font-medium text-zinc-300">
            Distractions Stopped ({stats.blocks_count})
          </h4>
          {stats.top_blocked_apps.length === 0 ? (
            <p className="text-xs text-zinc-500">No distractions blocked in this period.</p>
          ) : (
            <div className="space-y-2">
              {stats.top_blocked_apps.map((item) => {
                const pct = Math.max(8, Math.round((item.count / maxBlocked) * 100));
                return (
                  <div key={item.app} className="space-y-1">
                    <div className="flex items-center justify-between text-xs gap-2">
                      <span className="truncate font-mono text-zinc-200">{item.app}</span>
                      <span className="shrink-0 font-semibold text-zinc-300 tabular-nums">
                        {item.count}
                      </span>
                    </div>
                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-zinc-950">
                      <div
                        style={{ width: `${pct}%` }}
                        className="h-full rounded-full bg-rose-500/75"
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="min-w-0 rounded-xl border border-zinc-800 bg-zinc-900/60 p-4 space-y-2.5">
          <div className="flex items-center gap-2 text-sm font-medium text-emerald-300">
            <Shield className="h-4 w-4 shrink-0" />
            <span>Durable Local History</span>
          </div>
          <p className="text-xs text-zinc-400 leading-relaxed">
            Flow sessions and breaks are stored in an append-only, schema-versioned ledger with automatic backup copies so future app updates never erase your records:
          </p>
          <div className="rounded-lg border border-zinc-800 bg-zinc-950/80 px-2.5 py-1.5 font-mono text-[11px] leading-relaxed text-emerald-300/90 break-all">
            {dataDir}\history\focus_ledger.jsonl
          </div>
        </div>
      </div>
    </div>
  );
}
