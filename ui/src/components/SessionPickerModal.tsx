import { useEffect, useMemo, useState } from "react";
import {
  AppWindow,
  Lock,
  RefreshCw,
  Search,
  X,
} from "lucide-react";
import { listOpenWindows } from "../api";
import type { OpenWindow, Profile, SlotLockConfig } from "../types";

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
  }) => Promise<void>;
}

function norm(exe: string): string {
  return exe.trim().toLowerCase();
}

function buildInitialSelections(
  profile: Profile | undefined,
  windows: OpenWindow[],
  alwaysAllowed: Set<string>,
  freeApps: Set<string>
): Record<number, number[]> {
  const result: Record<number, number[]> = {};
  if (!profile) return result;

  profile.slots.forEach((slot, sIdx) => {
    const slotApps = slot.apps.map(norm);
    const matching = windows.filter(
      (w) =>
        slotApps.includes(norm(w.exe_name)) &&
        !alwaysAllowed.has(norm(w.exe_name)) &&
        !freeApps.has(norm(w.exe_name))
    );
    if (matching.length === 0) {
      result[sIdx] = [];
      return;
    }
    const chosenExe = norm(matching[0].exe_name);
    result[sIdx] = matching
      .filter((w) => norm(w.exe_name) === chosenExe)
      .slice(0, slot.max_windows)
      .map((w) => w.hwnd);
  });

  return result;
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
  const [selectedBySlot, setSelectedBySlot] = useState<Record<number, number[]>>({});
  const [sessionFreeApps, setSessionFreeApps] = useState<Set<string>>(new Set());

  const alwaysSet = useMemo(
    () => new Set(config.always_allowed.map(norm)),
    [config.always_allowed]
  );
  const freeSet = useMemo(
    () => new Set(config.free_apps.map(norm)),
    [config.free_apps]
  );

  const selectedProfile = useMemo(
    () => config.profiles.find((p) => p.id === profileId) ?? config.profiles[0],
    [config.profiles, profileId]
  );

  const loadWindows = async (reinitSelection: boolean) => {
    setLoading(true);
    setError(null);
    try {
      const list = await listOpenWindows();
      setWindows(list);
      if (reinitSelection) {
        setSelectedBySlot(buildInitialSelections(selectedProfile, list, alwaysSet, freeSet));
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

  useEffect(() => {
    if (windows.length > 0) {
      setSelectedBySlot(buildInitialSelections(selectedProfile, windows, alwaysSet, freeSet));
    }
  }, [profileId]);

  const findSlotForExe = (exeName: string): number | null => {
    if (!selectedProfile) return null;
    const n = norm(exeName);
    const idx = selectedProfile.slots.findIndex((s) => s.apps.some((a) => norm(a) === n));
    return idx >= 0 ? idx : null;
  };

  const toggleSlotWindow = (win: OpenWindow, slotIdx: number) => {
    if (!selectedProfile) return;
    const slot = selectedProfile.slots[slotIdx];
    const winNorm = norm(win.exe_name);

    setSelectedBySlot((prev) => {
      const current = prev[slotIdx] ?? [];
      if (current.includes(win.hwnd)) {
        return { ...prev, [slotIdx]: current.filter((id) => id !== win.hwnd) };
      }

      if (slot.max_windows <= 1) {
        return { ...prev, [slotIdx]: [win.hwnd] };
      }

      // If switching to a different app in the same multi-window slot, replace old app's windows
      const sameAppKept = current.filter((id) => {
        const w = windows.find((item) => item.hwnd === id);
        return w && norm(w.exe_name) === winNorm;
      });
      const next = [...sameAppKept, win.hwnd].slice(-slot.max_windows);
      return { ...prev, [slotIdx]: next };
    });
  };

  const toggleSessionFree = (exeName: string) => {
    const n = norm(exeName);
    setSessionFreeApps((prev) => {
      const next = new Set(prev);
      if (next.has(n)) next.delete(n);
      else next.add(n);
      return next;
    });
  };

  const getWindowStatus = (
    win: OpenWindow
  ): {
    kept: boolean;
    typeLabel: string;
    typeTone: "emerald" | "sky" | "zinc" | "rose";
    slotIdx: number | null;
    locked: boolean;
  } => {
    const n = norm(win.exe_name);
    if (win.is_protected_devtool) {
      return {
        kept: true,
        typeLabel: "DevTool / System · Protected",
        typeTone: "zinc",
        slotIdx: null,
        locked: true,
      };
    }
    if (alwaysSet.has(n)) {
      return {
        kept: true,
        typeLabel: "Always Allowed",
        typeTone: "zinc",
        slotIdx: null,
        locked: true,
      };
    }
    if (freeSet.has(n)) {
      return {
        kept: true,
        typeLabel: "Free App",
        typeTone: "sky",
        slotIdx: null,
        locked: true,
      };
    }
    const slotIdx = findSlotForExe(win.exe_name);
    if (slotIdx !== null && selectedProfile) {
      const kept = (selectedBySlot[slotIdx] ?? []).includes(win.hwnd);
      const slotName = selectedProfile.slots[slotIdx].name;
      return {
        kept,
        typeLabel: kept ? `Selected (${slotName})` : `${slotName} Slot`,
        typeTone: kept ? "emerald" : "rose",
        slotIdx,
        locked: false,
      };
    }
    const tempKept = sessionFreeApps.has(n);
    return {
      kept: tempKept,
      typeLabel: tempKept ? "Allowed (This Session)" : "Unlisted · Will Close",
      typeTone: tempKept ? "sky" : "rose",
      slotIdx: null,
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

  const { selectedRows, deselectedRows } = useMemo(() => {
    const selected: { win: OpenWindow; status: ReturnType<typeof getWindowStatus> }[] = [];
    const deselected: { win: OpenWindow; status: ReturnType<typeof getWindowStatus> }[] = [];
    for (const w of filteredWindows) {
      const st = getWindowStatus(w);
      if (st.kept) selected.push({ win: w, status: st });
      else deselected.push({ win: w, status: st });
    }
    // Show user-selectable kept items before locked system/devtools at the top of Selected Apps
    selected.sort((a, b) => Number(a.status.locked) - Number(b.status.locked));
    return { selectedRows: selected, deselectedRows: deselected };
  }, [filteredWindows, selectedBySlot, sessionFreeApps, freeSet, alwaysSet, selectedProfile]);

  const handleConfirm = async () => {
    setSubmitting(true);
    try {
      const keepHwnds = Object.values(selectedBySlot).flat();
      const allowAppsOnce = Array.from(sessionFreeApps);
      await onConfirm({
        profileId,
        keepHwnds,
        allowAppsOnce,
        newPermanentFreeApps: [],
        flowMinutes,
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
                Select Windows & Apps to Keep
              </h2>
              <p className="text-xs text-zinc-400">
                Choose which open windows fill your slots before locking the focus session.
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
                  placeholder="Filter windows..."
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

          {selectedProfile && (
            <div className="flex flex-wrap gap-2">
              {selectedProfile.slots.map((slot, sIdx) => {
                const picked = (selectedBySlot[sIdx] ?? [])
                  .map((hw) => windows.find((w) => w.hwnd === hw))
                  .filter((w): w is OpenWindow => Boolean(w));
                return (
                  <div
                    key={slot.name}
                    className="rounded-lg border border-zinc-800 bg-zinc-950/70 px-3 py-1.5 text-xs"
                  >
                    <span className="text-zinc-400">{slot.name}: </span>
                    {picked.length > 0 ? (
                      <span className="font-mono text-emerald-300">
                        {picked.map((w) => w.exe_name).join(", ")}
                      </span>
                    ) : (
                      <span className="text-zinc-500">
                        Empty (allows {slot.apps.join(" / ")})
                      </span>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="flex-1 overflow-y-auto px-5 py-4">
          {error && (
            <div className="mb-3 rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
              {error}
            </div>
          )}

          {loading ? (
            <div className="py-12 text-center text-sm text-zinc-400">
              Scanning open desktop windows...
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
                    Uncheck to move down to closed list
                  </span>
                </div>

                <div className="overflow-hidden rounded-xl border border-emerald-500/25 bg-zinc-900/50">
                  <div className="grid grid-cols-[1fr_auto] items-center border-b border-zinc-800/80 bg-zinc-950/60 px-4 py-2 text-[11px] font-medium uppercase tracking-wider text-zinc-500">
                    <span>App</span>
                    <span className="text-right">Allow</span>
                  </div>
                  {selectedRows.length === 0 ? (
                    <div className="px-4 py-4 text-xs text-zinc-500">
                      No apps currently selected. Check any app below to allow it.
                    </div>
                  ) : (
                    <div className="divide-y divide-zinc-800/60">
                      {selectedRows.map(({ win, status }) => {
                        const toneText =
                          status.typeTone === "emerald"
                            ? "text-emerald-400"
                            : status.typeTone === "sky"
                            ? "text-sky-400"
                            : "text-zinc-400";
                        return (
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
                                  <span className={toneText}>({status.typeLabel})</span>
                                </p>
                              </div>
                            </div>

                            <div className="flex items-center justify-end pl-3">
                              <input
                                type="checkbox"
                                checked={true}
                                disabled={status.locked}
                                onChange={() => {
                                  if (status.locked) return;
                                  if (status.slotIdx !== null) {
                                    toggleSlotWindow(win, status.slotIdx);
                                  } else {
                                    toggleSessionFree(win.exe_name);
                                  }
                                }}
                                className={`h-5 w-5 rounded border-zinc-600 accent-emerald-500 ${
                                  status.locked
                                    ? "cursor-not-allowed opacity-55"
                                    : "cursor-pointer"
                                }`}
                              />
                            </div>
                          </label>
                        );
                      })}
                    </div>
                  )}
                </div>
              </div>

              {/* Section 2: Deselected Apps (Will Close) */}
              <div className="space-y-2">
                <div className="flex items-center justify-between px-1">
                  <div className="flex items-center gap-2">
                    <span className="h-2 w-2 rounded-full bg-rose-400" />
                    <h3 className="text-xs font-semibold uppercase tracking-wider text-rose-300">
                      Deselected Apps · Will Close ({deselectedRows.length})
                    </h3>
                  </div>
                  <span className="text-[11px] text-zinc-500">
                    Check any app to shift it up into Selected Apps
                  </span>
                </div>

                <div className="overflow-hidden rounded-xl border border-zinc-800 bg-zinc-900/35">
                  <div className="grid grid-cols-[1fr_auto] items-center border-b border-zinc-800/80 bg-zinc-950/60 px-4 py-2 text-[11px] font-medium uppercase tracking-wider text-zinc-500">
                    <span>App</span>
                    <span className="text-right">Allow</span>
                  </div>
                  {deselectedRows.length === 0 ? (
                    <div className="px-4 py-4 text-xs text-zinc-500">
                      No deselected apps right now.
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
                              onChange={() => {
                                if (status.slotIdx !== null) {
                                  toggleSlotWindow(win, status.slotIdx);
                                } else {
                                  toggleSessionFree(win.exe_name);
                                }
                              }}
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
            Selected <span className="font-medium text-emerald-300">{selectedRows.length}</span>{" "}
            allowed · Closing{" "}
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
