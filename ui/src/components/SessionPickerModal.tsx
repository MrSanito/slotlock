import { useEffect, useMemo, useState } from "react";
import {
  AppWindow,
  Check,
  Lock,
  RefreshCw,
  Search,
  ShieldCheck,
  Sparkles,
  X,
} from "lucide-react";
import { listOpenWindows } from "../api";
import type { OpenWindow, Profile, SlotLockConfig } from "../types";

interface Props {
  config: SlotLockConfig;
  standalone?: boolean;
  onCancel: () => void;
  onConfirm: (payload: {
    profileId: string;
    keepHwnds: number[];
    allowAppsOnce: string[];
    newPermanentFreeApps: string[];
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
  standalone = false,
  onCancel,
  onConfirm,
}: Props) {
  const [windows, setWindows] = useState<OpenWindow[]>([]);
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [profileId, setProfileId] = useState<string>(config.session.active_profile);
  const [search, setSearch] = useState("");
  const [selectedBySlot, setSelectedBySlot] = useState<Record<number, number[]>>({});
  const [sessionFreeApps, setSessionFreeApps] = useState<Set<string>>(new Set());
  const [permanentFreeApps, setPermanentFreeApps] = useState<Map<string, string>>(new Map());

  const alwaysSet = useMemo(
    () => new Set(config.always_allowed.map(norm)),
    [config.always_allowed]
  );
  const freeSet = useMemo(() => {
    const s = new Set(config.free_apps.map(norm));
    permanentFreeApps.forEach((_, k) => s.add(k));
    return s;
  }, [config.free_apps, permanentFreeApps]);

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

  const togglePermanentFree = (exeName: string) => {
    const n = norm(exeName);
    setPermanentFreeApps((prev) => {
      const next = new Map(prev);
      if (next.has(n)) {
        next.delete(n);
      } else {
        next.set(n, exeName);
        setSessionFreeApps((s) => {
          const copy = new Set(s);
          copy.delete(n);
          return copy;
        });
      }
      return next;
    });
  };

  const getWindowStatus = (
    win: OpenWindow
  ): {
    kept: boolean;
    badge: string;
    tone: "emerald" | "sky" | "zinc" | "rose";
    slotIdx: number | null;
    isSystemOrFree: boolean;
  } => {
    const n = norm(win.exe_name);
    if (alwaysSet.has(n)) {
      return { kept: true, badge: "Always Allowed", tone: "zinc", slotIdx: null, isSystemOrFree: true };
    }
    if (freeSet.has(n)) {
      return { kept: true, badge: "Free App", tone: "sky", slotIdx: null, isSystemOrFree: true };
    }
    const slotIdx = findSlotForExe(win.exe_name);
    if (slotIdx !== null && selectedProfile) {
      const kept = (selectedBySlot[slotIdx] ?? []).includes(win.hwnd);
      const slotName = selectedProfile.slots[slotIdx].name;
      return {
        kept,
        badge: kept ? `Keep · ${slotName}` : `Will Close (${slotName})`,
        tone: kept ? "emerald" : "rose",
        slotIdx,
        isSystemOrFree: false,
      };
    }
    const tempKept = sessionFreeApps.has(n);
    return {
      kept: tempKept,
      badge: tempKept ? "Keep · This Session" : "Will Close",
      tone: tempKept ? "sky" : "rose",
      slotIdx: null,
      isSystemOrFree: false,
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

  const counts = useMemo(() => {
    let keeping = 0;
    let closing = 0;
    for (const w of windows) {
      if (getWindowStatus(w).kept) keeping++;
      else closing++;
    }
    return { keeping, closing };
  }, [windows, selectedBySlot, sessionFreeApps, freeSet, alwaysSet, selectedProfile]);

  const handleConfirm = async () => {
    setSubmitting(true);
    try {
      const keepHwnds = Object.values(selectedBySlot).flat();
      const allowAppsOnce = Array.from(sessionFreeApps);
      const newPermanentFreeApps = Array.from(permanentFreeApps.values());
      await onConfirm({
        profileId,
        keepHwnds,
        allowAppsOnce,
        newPermanentFreeApps,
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
            <div className="divide-y divide-zinc-800/70 rounded-xl border border-zinc-800 bg-zinc-900/40">
              {filteredWindows.map((win) => {
                const status = getWindowStatus(win);
                const permAdded = permanentFreeApps.has(norm(win.exe_name));

                const badgeClass =
                  status.tone === "emerald"
                    ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
                    : status.tone === "sky"
                    ? "border-sky-500/40 bg-sky-500/15 text-sky-300"
                    : status.tone === "rose"
                    ? "border-rose-500/30 bg-rose-500/10 text-rose-300"
                    : "border-zinc-700 bg-zinc-800 text-zinc-300";

                return (
                  <div
                    key={win.hwnd}
                    className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5"
                  >
                    <div className="flex min-w-0 flex-1 items-center gap-3">
                      {win.icon_data_url ? (
                        <img
                          src={win.icon_data_url}
                          alt=""
                          className="h-7 w-7 shrink-0 rounded bg-zinc-900 object-contain p-0.5"
                        />
                      ) : (
                        <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded bg-zinc-800 text-zinc-400">
                          <AppWindow className="h-4 w-4" />
                        </div>
                      )}

                      <div className="min-w-0 flex-1">
                        <p className="truncate text-sm font-medium text-zinc-100">
                          {win.title || win.exe_name}
                        </p>
                        <div className="flex items-center gap-2 text-xs text-zinc-400">
                          <span className="font-mono text-zinc-300">{win.exe_name}</span>
                        </div>
                      </div>
                    </div>

                    <div className="flex items-center gap-2">
                      <span
                        className={`rounded-md border px-2 py-0.5 text-[11px] font-medium ${badgeClass}`}
                      >
                        {status.badge}
                      </span>

                      {status.isSystemOrFree ? (
                        permAdded ? (
                          <button
                            onClick={() => togglePermanentFree(win.exe_name)}
                            className="rounded-lg border border-sky-500/40 bg-sky-500/15 px-2.5 py-1 text-xs text-sky-200 hover:bg-sky-500/25 cursor-pointer"
                          >
                            Undo +Free
                          </button>
                        ) : (
                          <span className="inline-flex h-7 w-7 items-center justify-center text-zinc-500">
                            <ShieldCheck className="h-4 w-4" />
                          </span>
                        )
                      ) : status.slotIdx !== null ? (
                        <button
                          onClick={() => toggleSlotWindow(win, status.slotIdx!)}
                          className={`inline-flex items-center gap-1 rounded-lg px-3 py-1 text-xs font-medium transition cursor-pointer ${
                            status.kept
                              ? "border border-emerald-500/50 bg-emerald-500/20 text-emerald-200 hover:bg-emerald-500/30"
                              : "border border-zinc-700 bg-zinc-800 text-zinc-200 hover:bg-zinc-700"
                          }`}
                        >
                          <Check className="h-3.5 w-3.5" />
                          {status.kept ? "Selected" : "Use Window"}
                        </button>
                      ) : (
                        <>
                          <button
                            onClick={() => toggleSessionFree(win.exe_name)}
                            className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium transition cursor-pointer ${
                              status.kept
                                ? "border border-sky-500/50 bg-sky-500/20 text-sky-200 hover:bg-sky-500/30"
                                : "border border-zinc-700 bg-zinc-800 text-zinc-200 hover:bg-zinc-700"
                            }`}
                          >
                            <Check className="h-3.5 w-3.5" />
                            {status.kept ? "Keep Once" : "Allow Session"}
                          </button>
                          <button
                            onClick={() => togglePermanentFree(win.exe_name)}
                            className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                            title="Add permanently to Free Apps"
                          >
                            <Sparkles className="h-3 w-3 text-emerald-400" />
                            + Free
                          </button>
                        </>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-zinc-800 bg-zinc-900/50 px-5 py-3.5">
          <p className="text-xs text-zinc-400">
            Keeping <span className="font-medium text-emerald-300">{counts.keeping}</span>{" "}
            window(s) · Closing{" "}
            <span className="font-medium text-rose-300">{counts.closing}</span> window(s)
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
