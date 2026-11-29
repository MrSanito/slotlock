import { useEffect, useMemo, useState } from "react";
import { AppWindow, Lock, RefreshCw, Search, X } from "lucide-react";
import { listOpenWindows } from "../api";
import type { OpenWindow, SlotLockConfig } from "../types";

interface Props {
  config: SlotLockConfig;
  initialFlowMinutes?: number;
  standalone?: boolean;
  onCancel: () => void;
  onConfirm: (payload: {
    profileId: string;
    keepHwnds: number[];
    allowAppsOnce: string[];
    newPermanentFreeApps: string[];
    flowMinutes: number;
    strictAllowedOnly: boolean;
  }) => Promise<void>;
}

const HIDDEN_PICKER_EXES = new Set([
  "slotlock.exe",
  "slotlock-ui.exe",
  "searchhost.exe",
  "startmenuexperiencehost.exe",
  "shellhost.exe",
  "textinputhost.exe",
  "applicationframehost.exe",
  "shellexperiencehost.exe",
  "lockapp.exe",
]);

function norm(exe: string): string {
  return exe.trim().toLowerCase();
}

export function SessionPickerModal({
  config,
  initialFlowMinutes,
  standalone = false,
  onCancel,
  onConfirm,
}: Props) {
  const [windows, setWindows] = useState<OpenWindow[]>([]);
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [profileId, setProfileId] = useState<string>(config.session.active_profile);
  const defaultMins = initialFlowMinutes ?? config.session.flow_minutes ?? 30;
  const [flowMinutes, setFlowMinutes] = useState<number>(defaultMins);
  const [customMinsInput, setCustomMinsInput] = useState<string>(
    ![30, 60, 90].includes(defaultMins) ? String(defaultMins) : "45"
  );
  const [search, setSearch] = useState("");
  // Start EMPTY by default so every user app appears in Deselected Apps ready to pick.
  const [selectedHwnds, setSelectedHwnds] = useState<Set<number>>(new Set());

  const alwaysSet = useMemo(
    () => new Set(config.always_allowed.map(norm)),
    [config.always_allowed]
  );

  const selectedProfile = useMemo(
    () => config.profiles.find((p) => p.id === profileId) ?? config.profiles[0],
    [config.profiles, profileId]
  );

  const loadWindows = async (resetSelection: boolean) => {
    setLoading(true);
    setError(null);
    try {
      const list = await listOpenWindows();
      const visible = list.filter((w) => !HIDDEN_PICKER_EXES.has(norm(w.exe_name)));
      setWindows(visible);
      if (resetSelection) {
        setSelectedHwnds(new Set());
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadWindows(true);
  }, []);

  const findSlotName = (exeName: string): string | null => {
    if (!selectedProfile) return null;
    const n = norm(exeName);
    const slot = selectedProfile.slots.find((s) => s.apps.some((a) => norm(a) === n));
    return slot ? slot.name : null;
  };

  const toggleWindowSelection = (hwnd: number) => {
    setSelectedHwnds((prev) => {
      const next = new Set(prev);
      if (next.has(hwnd)) next.delete(hwnd);
      else next.add(hwnd);
      return next;
    });
  };

  const getWindowStatus = (
    win: OpenWindow
  ): {
    kept: boolean;
    typeLabel: string;
    typeTone: "emerald" | "sky" | "zinc" | "rose";
    locked: boolean;
  } => {
    const n = norm(win.exe_name);
    if (win.is_protected_devtool || alwaysSet.has(n)) {
      return {
        kept: true,
        typeLabel: "DevTool / System · Protected",
        typeTone: "zinc",
        locked: true,
      };
    }

    const slotName = findSlotName(win.exe_name);
    const isChecked = selectedHwnds.has(win.hwnd);
    if (isChecked) {
      return {
        kept: true,
        typeLabel: slotName ? `${slotName} · Allowed` : "Allowed",
        typeTone: "emerald",
        locked: false,
      };
    }

    return {
      kept: false,
      typeLabel: slotName ? `${slotName} · Will Close` : "App · Will Close",
      typeTone: "rose",
      locked: false,
    };
  };

  const filteredWindows = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return windows;
    return windows.filter(
      (w) =>
        w.title.toLowerCase().includes(q) ||
        w.exe_name.toLowerCase().includes(q)
    );
  }, [windows, search]);

  const { selectedRows, deselectedRows, userSelectedCount } = useMemo(() => {
    const selected: { win: OpenWindow; status: ReturnType<typeof getWindowStatus> }[] = [];
    const deselected: { win: OpenWindow; status: ReturnType<typeof getWindowStatus> }[] = [];
    let userPicked = 0;

    for (const w of filteredWindows) {
      const st = getWindowStatus(w);
      if (st.kept) {
        selected.push({ win: w, status: st });
        if (!st.locked) userPicked++;
      } else {
        deselected.push({ win: w, status: st });
      }
    }

    selected.sort((a, b) => Number(a.status.locked) - Number(b.status.locked));
    return { selectedRows: selected, deselectedRows: deselected, userSelectedCount: userPicked };
  }, [filteredWindows, selectedHwnds, alwaysSet, selectedProfile]);

  const handleConfirm = async () => {
    setSubmitting(true);
    try {
      const keepHwnds = Array.from(selectedHwnds);
      const allowSet = new Set<string>();
      for (const hw of keepHwnds) {
        const w = windows.find((item) => item.hwnd === hw);
        if (w) allowSet.add(w.exe_name);
      }
      await onConfirm({
        profileId,
        keepHwnds,
        allowAppsOnce: Array.from(allowSet),
        newPermanentFreeApps: [],
        flowMinutes,
        strictAllowedOnly: true,
      });
    } catch (e) {
      setError(String(e));
      setSubmitting(false);
    }
  };

  return (
    <div
      className={
        standalone
          ? "flex h-screen flex-col bg-zinc-950 text-zinc-100"
          : "fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs"
      }
    >
      <div
        className={
          standalone
            ? "flex h-full flex-col"
            : "flex max-h-[90vh] w-full max-w-3xl flex-col rounded-2xl border border-zinc-800 bg-zinc-950 shadow-2xl"
        }
      >
        <div className="flex items-center justify-between border-b border-zinc-800 px-5 py-4">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-emerald-500/15 text-emerald-400">
              <Lock className="h-4 w-4" />
            </div>
            <div>
              <h2 className="text-base font-semibold text-zinc-100">
                Select Apps to Keep Open
              </h2>
              <p className="text-xs text-zinc-400">
                All your apps start in Deselected below — check the ones you want to use and they shift up.
              </p>
            </div>
          </div>

          <button
            onClick={onCancel}
            className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200 cursor-pointer"
            title="Cancel"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="border-b border-zinc-800/80 bg-zinc-900/40 px-5 py-3 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-1.5">
              {config.profiles.map((p) => (
                <button
                  key={p.id}
                  onClick={() => setProfileId(p.id)}
                  className={`rounded-lg border px-3 py-1 text-xs font-medium transition cursor-pointer ${
                    p.id === profileId
                      ? "border-emerald-500/60 bg-emerald-500/15 text-emerald-200"
                      : "border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {p.name}
                </button>
              ))}
              <span className="mx-1 h-4 w-px bg-zinc-800" />
              {[30, 60, 90].map((mins) => (
                <button
                  key={mins}
                  onClick={() => setFlowMinutes(mins)}
                  className={`rounded-lg border px-2.5 py-1 text-xs font-medium transition cursor-pointer ${
                    flowMinutes === mins
                      ? "border-emerald-500/60 bg-emerald-500/20 text-emerald-200"
                      : "border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {mins}m
                </button>
              ))}
              <div className="inline-flex items-center gap-1 rounded-lg border border-zinc-800 bg-zinc-900 px-2 py-0.5 text-xs">
                <span className="text-zinc-500">Custom</span>
                <input
                  type="number"
                  min={1}
                  max={240}
                  value={![30, 60, 90].includes(flowMinutes) ? flowMinutes : customMinsInput}
                  onChange={(e) => {
                    setCustomMinsInput(e.target.value);
                    const n = Math.max(1, Math.min(240, Number(e.target.value) || 30));
                    setFlowMinutes(n);
                  }}
                  onFocus={() => {
                    if ([30, 60, 90].includes(flowMinutes)) {
                      const n = Math.max(1, Math.min(240, Number(customMinsInput) || 45));
                      setFlowMinutes(n);
                    }
                  }}
                  className={`w-12 bg-transparent text-center font-medium focus:outline-none ${
                    ![30, 60, 90].includes(flowMinutes) ? "text-emerald-300" : "text-zinc-300"
                  }`}
                />
                <span className="text-zinc-500">m</span>
              </div>
            </div>

            <div className="flex items-center gap-2">
              <div className="relative">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-zinc-500" />
                <input
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder="Filter apps..."
                  className="w-44 rounded-lg border border-zinc-800 bg-zinc-950 py-1 pl-8 pr-2.5 text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <button
                onClick={() => loadWindows(false)}
                disabled={loading}
                className="inline-flex items-center gap-1 rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 py-1 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
              >
                <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
                Refresh
              </button>
            </div>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto px-5 py-4">
          {error && (
            <div className="mb-3 rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
              {error}
            </div>
          )}

          {loading ? (
            <div className="py-12 text-center text-sm text-zinc-400">
              Scanning open desktop apps...
            </div>
          ) : filteredWindows.length === 0 ? (
            <div className="py-12 text-center text-sm text-zinc-500">
              No matching visible windows found.
            </div>
          ) : (
            <div className="space-y-5">
              {/* Section 1: Selected / Allowed Apps */}
              <div className="space-y-2">
                <div className="flex items-center justify-between px-1">
                  <div className="flex items-center gap-2">
                    <span className="h-2 w-2 rounded-full bg-emerald-400" />
                    <h3 className="text-xs font-semibold uppercase tracking-wider text-emerald-300">
                      Selected Apps · Allowed ({selectedRows.length})
                    </h3>
                  </div>
                  <span className="text-[11px] text-zinc-500">
                    Uncheck any app to move it down to Deselected
                  </span>
                </div>

                <div className="overflow-hidden rounded-xl border border-emerald-500/25 bg-zinc-900/50">
                  <div className="grid grid-cols-[1fr_auto] items-center border-b border-zinc-800/80 bg-zinc-950/60 px-4 py-2 text-[11px] font-medium uppercase tracking-wider text-zinc-500">
                    <span>App</span>
                    <span className="text-right">Allow</span>
                  </div>
                  {selectedRows.length === 0 ? (
                    <div className="px-4 py-4 text-xs text-zinc-500">
                      Nothing selected yet — tick any checkbox in Deselected Apps below to shift it here.
                    </div>
                  ) : (
                    <div className="divide-y divide-zinc-800/60">
                      {selectedRows.map(({ win, status }) => (
                        <label
                          key={win.hwnd}
                          className={`grid grid-cols-[1fr_auto] items-center gap-4 px-4 py-2.5 transition ${
                            status.locked
                              ? "cursor-default"
                              : "cursor-pointer hover:bg-zinc-800/40"
                          }`}
                        >
                          <div className="flex min-w-0 items-center gap-3">
                            {win.icon_data_url ? (
                              <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-zinc-200/15 ring-1 ring-white/15 p-1.5">
                                <img
                                  src={win.icon_data_url}
                                  alt=""
                                  className="h-full w-full object-contain"
                                />
                              </div>
                            ) : (
                              <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-zinc-800/90 ring-1 ring-white/10 text-zinc-400">
                                <AppWindow className="h-4 w-4" />
                              </div>
                            )}
                            <div className="min-w-0 flex-1">
                              <p className="truncate text-sm font-medium text-zinc-100">
                                {win.title || win.exe_name}
                              </p>
                              <p className="mt-0.5 truncate text-xs text-zinc-400">
                                <span className="font-mono text-zinc-300">{win.exe_name}</span>{" "}
                                <span
                                  className={
                                    status.locked ? "text-zinc-400" : "text-emerald-400"
                                  }
                                >
                                  ({status.typeLabel})
                                </span>
                              </p>
                            </div>
                          </div>

                          <div className="flex items-center justify-end pl-3">
                            <input
                              type="checkbox"
                              checked={true}
                              disabled={status.locked}
                              onChange={() => {
                                if (!status.locked) toggleWindowSelection(win.hwnd);
                              }}
                              className={`h-5 w-5 rounded border-zinc-600 accent-emerald-500 ${
                                status.locked
                                  ? "cursor-not-allowed opacity-55"
                                  : "cursor-pointer"
                              }`}
                            />
                          </div>
                        </label>
                      ))}
                    </div>
                  )}
                </div>
              </div>

              {/* Section 2: Deselected Apps (Default for all user apps) */}
              <div className="space-y-2">
                <div className="flex items-center justify-between px-1">
                  <div className="flex items-center gap-2">
                    <span className="h-2 w-2 rounded-full bg-rose-400" />
                    <h3 className="text-xs font-semibold uppercase tracking-wider text-rose-300">
                      Deselected Apps · Will Close ({deselectedRows.length})
                    </h3>
                  </div>
                  <span className="text-[11px] text-zinc-500">
                    Check any app to allow it &amp; shift up
                  </span>
                </div>

                <div className="overflow-hidden rounded-xl border border-zinc-800 bg-zinc-900/35">
                  <div className="grid grid-cols-[1fr_auto] items-center border-b border-zinc-800/80 bg-zinc-950/60 px-4 py-2 text-[11px] font-medium uppercase tracking-wider text-zinc-500">
                    <span>App</span>
                    <span className="text-right">Allow</span>
                  </div>
                  {deselectedRows.length === 0 ? (
                    <div className="px-4 py-4 text-xs text-zinc-500">
                      All visible apps have been moved to Selected Apps.
                    </div>
                  ) : (
                    <div className="divide-y divide-zinc-800/60">
                      {deselectedRows.map(({ win, status }) => (
                        <label
                          key={win.hwnd}
                          className="grid grid-cols-[1fr_auto] items-center gap-4 px-4 py-2.5 cursor-pointer hover:bg-zinc-800/40 transition"
                        >
                          <div className="flex min-w-0 items-center gap-3">
                            {win.icon_data_url ? (
                              <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-zinc-200/15 ring-1 ring-white/15 p-1.5">
                                <img
                                  src={win.icon_data_url}
                                  alt=""
                                  className="h-full w-full object-contain"
                                />
                              </div>
                            ) : (
                              <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-zinc-800/90 ring-1 ring-white/10 text-zinc-400">
                                <AppWindow className="h-4 w-4" />
                              </div>
                            )}
                            <div className="min-w-0 flex-1">
                              <p className="truncate text-sm font-medium text-zinc-200">
                                {win.title || win.exe_name}
                              </p>
                              <p className="mt-0.5 truncate text-xs text-zinc-400">
                                <span className="font-mono text-zinc-300">{win.exe_name}</span>{" "}
                                <span className="text-rose-400">({status.typeLabel})</span>
                              </p>
                            </div>
                          </div>

                          <div className="flex items-center justify-end pl-3">
                            <input
                              type="checkbox"
                              checked={false}
                              onChange={() => toggleWindowSelection(win.hwnd)}
                              className="h-5 w-5 rounded border-zinc-600 accent-emerald-500 cursor-pointer"
                            />
                          </div>
                        </label>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-zinc-800 bg-zinc-900/50 px-5 py-3.5">
          <p className="text-xs text-zinc-400">
            Selected <span className="font-medium text-emerald-300">{userSelectedCount}</span> app(s)
            {selectedRows.length > userSelectedCount
              ? ` (+${selectedRows.length - userSelectedCount} protected)`
              : ""}{" "}
            · Closing{" "}
            <span className="font-medium text-rose-300">{deselectedRows.length}</span> app(s) ·{" "}
            <span className="font-medium text-zinc-200">{flowMinutes}m</span>
          </p>

          <div className="flex items-center gap-2.5">
            <button
              onClick={onCancel}
              className="rounded-lg border border-zinc-700 bg-zinc-900 px-4 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800 cursor-pointer"
            >
              Cancel
            </button>
            <button
              onClick={handleConfirm}
              disabled={submitting || loading}
              className="inline-flex items-center gap-2 rounded-lg bg-emerald-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-emerald-400 disabled:opacity-50 cursor-pointer"
            >
              <Lock className="h-3.5 w-3.5" />
              {submitting ? "Starting..." : "Lock & Start Session"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
