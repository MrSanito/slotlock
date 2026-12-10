import { useEffect, useMemo, useRef, useState } from "react";
import { AppWindow, Lock, RefreshCw, Search, X } from "lucide-react";
import { getAppIcons, listInstalledApps, listOpenWindows } from "../api";
import type { InstalledApp, OpenWindow, SlotLockConfig } from "../types";
import { clampFlowMinutes } from "../utils/format";
import { ClearableInput } from "./ClearableInput";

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

interface PickerItem {
  key: string;
  exe_name: string;
  exe_path: string;
  norm_exe: string;
  primary_title: string;
  icon_data_url?: string | null;
  is_running: boolean;
  hwnds: number[];
  is_protected_devtool: boolean;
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

interface PickerRowStatus {
  kept: boolean;
  typeLabel: string;
  locked: boolean;
}

function PickerAppRow({
  item,
  status,
  onToggle,
}: {
  item: PickerItem;
  status: PickerRowStatus;
  onToggle: () => void;
}) {
  const toneClass = !status.kept
    ? "text-rose-400"
    : status.locked
    ? "text-zinc-400"
    : "text-emerald-400";

  return (
    <label
      className={`grid grid-cols-[1fr_auto] items-center gap-4 px-4 py-2.5 transition ${
        status.locked ? "cursor-default" : "cursor-pointer hover:bg-zinc-800/40"
      }`}
    >
      <div className="flex min-w-0 items-center gap-3">
        {item.icon_data_url ? (
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-zinc-200/15 ring-1 ring-white/15 p-1.5">
            <img src={item.icon_data_url} alt="" className="h-full w-full object-contain" />
          </div>
        ) : (
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-zinc-800/90 ring-1 ring-white/10 text-zinc-400">
            <AppWindow className="h-4 w-4" />
          </div>
        )}
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2 min-w-0">
            <p
              className={`truncate text-sm font-medium ${
                status.kept ? "text-zinc-100" : "text-zinc-200"
              }`}
            >
              {item.primary_title}
            </p>
            {item.is_running && (
              <span className="shrink-0 rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-300">
                Running
              </span>
            )}
          </div>
          <p className="mt-0.5 truncate text-xs text-zinc-400">
            <span className="font-mono text-zinc-300">{item.exe_name}</span>{" "}
            <span className={toneClass}>({status.typeLabel})</span>
          </p>
        </div>
      </div>

      <div className="flex items-center justify-end pl-3">
        <input
          type="checkbox"
          checked={status.kept}
          disabled={status.locked}
          onChange={() => {
            if (!status.locked) onToggle();
          }}
          className={`h-5 w-5 rounded border-zinc-600 accent-emerald-500 ${
            status.locked ? "cursor-not-allowed opacity-55" : "cursor-pointer"
          }`}
        />
      </div>
    </label>
  );
}

function mergePickerItems(
  openWindows: OpenWindow[],
  installedApps: InstalledApp[],
  existingIcons?: Map<string, string>
): PickerItem[] {
  const merged = new Map<string, PickerItem>();

  for (const w of openWindows) {
    const ne = norm(w.exe_name);
    if (!ne || HIDDEN_PICKER_EXES.has(ne)) continue;
    const cachedIcon = w.exe_path ? existingIcons?.get(w.exe_path) : undefined;
    const existing = merged.get(ne);
    if (existing) {
      existing.hwnds.push(w.hwnd);
      if (!existing.exe_path && w.exe_path) {
        existing.exe_path = w.exe_path;
      }
      if (!existing.icon_data_url && (w.icon_data_url || cachedIcon)) {
        existing.icon_data_url = w.icon_data_url ?? cachedIcon;
      }
    } else {
      merged.set(ne, {
        key: ne,
        exe_name: w.exe_name,
        exe_path: w.exe_path ?? "",
        norm_exe: ne,
        primary_title: w.title || w.exe_name.replace(/\.exe$/i, ""),
        icon_data_url: w.icon_data_url ?? cachedIcon ?? null,
        is_running: true,
        hwnds: [w.hwnd],
        is_protected_devtool: Boolean(w.is_protected_devtool),
      });
    }
  }

  for (const app of installedApps) {
    const ne = norm(app.exe_name);
    if (!ne || HIDDEN_PICKER_EXES.has(ne)) continue;
    const cachedIcon = app.exe_path ? existingIcons?.get(app.exe_path) : undefined;
    const existing = merged.get(ne);
    if (existing) {
      if (!existing.exe_path && app.exe_path) {
        existing.exe_path = app.exe_path;
      }
      if (!existing.icon_data_url && (app.icon_data_url || cachedIcon)) {
        existing.icon_data_url = app.icon_data_url ?? cachedIcon;
      }
      existing.is_protected_devtool =
        existing.is_protected_devtool || Boolean(app.is_protected_devtool);
    } else {
      merged.set(ne, {
        key: ne,
        exe_name: app.exe_name,
        exe_path: app.exe_path ?? "",
        norm_exe: ne,
        primary_title: app.display_name,
        icon_data_url: app.icon_data_url ?? cachedIcon ?? null,
        is_running: false,
        hwnds: [],
        is_protected_devtool: Boolean(app.is_protected_devtool),
      });
    }
  }

  return Array.from(merged.values()).sort((a, b) => {
    if (a.is_running !== b.is_running) return a.is_running ? -1 : 1;
    return a.primary_title.toLowerCase().localeCompare(b.primary_title.toLowerCase());
  });
}

export function SessionPickerModal({
  config,
  initialFlowMinutes,
  standalone = false,
  onCancel,
  onConfirm,
}: Props) {
  const [items, setItems] = useState<PickerItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [installedScanning, setInstalledScanning] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [profileId, setProfileId] = useState<string>(config.session.active_profile);
  const defaultMins = initialFlowMinutes ?? config.session.flow_minutes ?? 30;
  const [flowMinutes, setFlowMinutes] = useState<number>(defaultMins);
  const [customMinsInput, setCustomMinsInput] = useState<string>(
    ![30, 60, 90].includes(defaultMins) ? String(defaultMins) : "45"
  );
  const [search, setSearch] = useState("");
  const [onlyRunning, setOnlyRunning] = useState(false);
  // Store normalized exe names so both open apps AND future-launched installed apps stay allowed.
  const [selectedExes, setSelectedExes] = useState<Set<string>>(new Set());
  const loadGenRef = useRef(0);
  const iconCacheRef = useRef<Map<string, string>>(new Map());

  const alwaysSet = useMemo(
    () => new Set(config.always_allowed.map(norm)),
    [config.always_allowed]
  );

  const selectedProfile = useMemo(
    () => config.profiles.find((p) => p.id === profileId) ?? config.profiles[0],
    [config.profiles, profileId]
  );

  const hydrateMissingIcons = async (list: PickerItem[], gen: number) => {
    const missingPaths = Array.from(
      new Set(
        list
          .filter((it) => !it.icon_data_url && it.exe_path && !iconCacheRef.current.has(it.exe_path))
          .map((it) => it.exe_path)
      )
    );
    if (missingPaths.length === 0) return;

    const BATCH_SIZE = 24;
    for (let i = 0; i < missingPaths.length; i += BATCH_SIZE) {
      if (loadGenRef.current !== gen) return;
      const batch = missingPaths.slice(i, i + BATCH_SIZE);
      try {
        const fetched = await getAppIcons(batch);
        if (loadGenRef.current !== gen) return;
        const entries = Object.entries(fetched);
        if (entries.length === 0) continue;
        for (const [p, url] of entries) {
          iconCacheRef.current.set(p, url);
        }
        setItems((prev) =>
          prev.map((it) => {
            if (it.icon_data_url || !it.exe_path) return it;
            const url = iconCacheRef.current.get(it.exe_path);
            return url ? { ...it, icon_data_url: url } : it;
          })
        );
      } catch {
        // Ignore transient icon extraction failures cleanly.
      }
    }
  };

  const loadApps = async (resetSelection: boolean) => {
    const gen = ++loadGenRef.current;
    setLoading(true);
    setInstalledScanning(true);
    setError(null);
    if (resetSelection) {
      setSelectedExes(new Set());
    }

    let openWins: OpenWindow[] = [];
    let installed: InstalledApp[] = [];

    const openPromise = listOpenWindows()
      .then((wins) => {
        if (loadGenRef.current !== gen) return;
        openWins = wins;
        setItems(mergePickerItems(openWins, installed, iconCacheRef.current));
        setLoading(false);
      })
      .catch((e) => {
        if (loadGenRef.current === gen) setError(String(e));
      });

    const installedPromise = listInstalledApps(!resetSelection)
      .then((apps) => {
        if (loadGenRef.current !== gen) return;
        installed = apps;
        const merged = mergePickerItems(openWins, installed, iconCacheRef.current);
        setItems(merged);
        setLoading(false);
        setInstalledScanning(false);
        void hydrateMissingIcons(merged, gen);
      })
      .catch((e) => {
        if (loadGenRef.current === gen) {
          setInstalledScanning(false);
          setLoading(false);
          setError((cur) => cur ?? String(e));
        }
      });

    await Promise.allSettled([openPromise, installedPromise]);
  };

  useEffect(() => {
    void loadApps(true);
    return () => {
      loadGenRef.current += 1;
    };
  }, []);

  const findSlotName = (exeName: string): string | null => {
    if (!selectedProfile) return null;
    const n = norm(exeName);
    const slot = selectedProfile.slots.find((s) => s.apps.some((a) => norm(a) === n));
    return slot ? slot.name : null;
  };

  const toggleExeSelection = (normExe: string) => {
    setSelectedExes((prev) => {
      const next = new Set(prev);
      if (next.has(normExe)) next.delete(normExe);
      else next.add(normExe);
      return next;
    });
  };

  const getItemStatus = (item: PickerItem): PickerRowStatus => {
    if (item.is_protected_devtool || alwaysSet.has(item.norm_exe)) {
      return {
        kept: true,
        typeLabel: "Protected",
        locked: true,
      };
    }

    const slotName = findSlotName(item.exe_name);
    if (selectedExes.has(item.norm_exe)) {
      return {
        kept: true,
        typeLabel: slotName ? `${slotName} · Allowed` : "Allowed",
        locked: false,
      };
    }

    return {
      kept: false,
      typeLabel: item.is_running ? "Will close" : "Blocked",
      locked: false,
    };
  };

  const filteredItems = useMemo(() => {
    const q = search.trim().toLowerCase();
    return items.filter((item) => {
      if (onlyRunning && !item.is_running) return false;
      if (!q) return true;
      return (
        item.primary_title.toLowerCase().includes(q) ||
        item.exe_name.toLowerCase().includes(q)
      );
    });
  }, [items, search, onlyRunning]);

  const { selectedRows, deselectedRows, userSelectedCount } = useMemo(() => {
    const selected: { item: PickerItem; status: PickerRowStatus }[] = [];
    const deselected: { item: PickerItem; status: PickerRowStatus }[] = [];
    let userPicked = 0;

    for (const item of filteredItems) {
      const st = getItemStatus(item);
      if (st.kept) {
        selected.push({ item, status: st });
        if (!st.locked) userPicked++;
      } else {
        deselected.push({ item, status: st });
      }
    }

    selected.sort((a, b) => Number(a.status.locked) - Number(b.status.locked));
    return { selectedRows: selected, deselectedRows: deselected, userSelectedCount: userPicked };
  }, [filteredItems, selectedExes, alwaysSet, selectedProfile]);

  const handleConfirm = async () => {
    setSubmitting(true);
    try {
      const allowAppsOnce: string[] = [];
      const keepHwnds: number[] = [];
      for (const item of items) {
        if (selectedExes.has(item.norm_exe)) {
          allowAppsOnce.push(item.exe_name);
          keepHwnds.push(...item.hwnds);
        }
      }
      await onConfirm({
        profileId,
        keepHwnds,
        allowAppsOnce,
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
                Choose Apps to Keep Open
              </h2>
              <p className="text-xs text-zinc-400">
                Checked apps stay open during your Focus session.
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
                  min={0}
                  max={240}
                  value={
                    ![30, 60, 90].includes(flowMinutes)
                      ? customMinsInput.trim() === ""
                        ? ""
                        : flowMinutes
                      : customMinsInput
                  }
                  onChange={(e) => {
                    const raw = e.target.value;
                    setCustomMinsInput(raw);
                    const parsed = clampFlowMinutes(raw, flowMinutes);
                    if (parsed !== null) setFlowMinutes(parsed);
                  }}
                  onFocus={() => {
                    if ([30, 60, 90].includes(flowMinutes)) {
                      const n = clampFlowMinutes(customMinsInput, 45) ?? 45;
                      setCustomMinsInput(String(n));
                      setFlowMinutes(n);
                    } else {
                      setCustomMinsInput(String(flowMinutes));
                    }
                  }}
                  onBlur={() => {
                    if (customMinsInput.trim() === "") {
                      setCustomMinsInput(String(flowMinutes));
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
              <div className="inline-flex rounded-lg border border-zinc-800 bg-zinc-950 p-0.5 text-[11px]">
                <button
                  onClick={() => setOnlyRunning(false)}
                  className={`rounded-md px-2 py-0.5 font-medium transition cursor-pointer ${
                    !onlyRunning ? "bg-zinc-800 text-zinc-100" : "text-zinc-500 hover:text-zinc-300"
                  }`}
                >
                  All
                </button>
                <button
                  onClick={() => setOnlyRunning(true)}
                  className={`rounded-md px-2 py-0.5 font-medium transition cursor-pointer ${
                    onlyRunning ? "bg-zinc-800 text-zinc-100" : "text-zinc-500 hover:text-zinc-300"
                  }`}
                >
                  Running
                </button>
              </div>
              <ClearableInput
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                onClear={() => setSearch("")}
                placeholder="Search apps..."
                leftIcon={
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-zinc-500" />
                }
                className="w-40 rounded-lg border border-zinc-800 bg-zinc-950 py-1 pl-8 pr-2.5 text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
              />
              <button
                onClick={() => loadApps(false)}
                disabled={installedScanning}
                className="inline-flex items-center gap-1 rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 py-1 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                title="Refresh app list"
              >
                <RefreshCw className={`h-3 w-3 ${installedScanning ? "animate-spin" : ""}`} />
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

          {loading && items.length === 0 ? (
            <div className="py-12 text-center text-sm text-zinc-400">
              Scanning running &amp; installed apps...
            </div>
          ) : filteredItems.length === 0 && !installedScanning ? (
            <div className="py-12 text-center text-sm text-zinc-500">
              No matching apps found.
            </div>
          ) : (
            <div className="space-y-5">
              {installedScanning && (
                <div className="flex items-center justify-between rounded-lg border border-emerald-500/20 bg-emerald-500/5 px-3 py-1.5 text-[11px] text-emerald-300">
                  <span>Showing open apps — loading installed app catalog...</span>
                </div>
              )}
              {/* Section 1: Selected / Allowed Apps */}
              <div className="space-y-2">
                <div className="flex items-center gap-2 px-1">
                  <span className="h-2 w-2 rounded-full bg-emerald-400" />
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-emerald-300">
                    Allowed ({selectedRows.length})
                  </h3>
                </div>

                <div className="overflow-hidden rounded-xl border border-emerald-500/25 bg-zinc-900/50">
                  {selectedRows.length === 0 ? (
                    <div className="px-4 py-4 text-xs text-zinc-500">
                      Nothing selected yet — check any app below to keep it open.
                    </div>
                  ) : (
                    <div className="divide-y divide-zinc-800/60">
                      {selectedRows.map(({ item, status }) => (
                        <PickerAppRow
                          key={item.key}
                          item={item}
                          status={status}
                          onToggle={() => toggleExeSelection(item.norm_exe)}
                        />
                      ))}
                    </div>
                  )}
                </div>
              </div>

              {/* Section 2: Deselected Apps */}
              <div className="space-y-2">
                <div className="flex items-center gap-2 px-1">
                  <span className="h-2 w-2 rounded-full bg-rose-400" />
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-rose-300">
                    Blocked ({deselectedRows.length})
                  </h3>
                </div>

                <div className="overflow-hidden rounded-xl border border-zinc-800 bg-zinc-900/35">
                  {deselectedRows.length === 0 ? (
                    <div className="px-4 py-4 text-xs text-zinc-500">
                      All matching apps are currently allowed.
                    </div>
                  ) : (
                    <div className="divide-y divide-zinc-800/60">
                      {deselectedRows.map(({ item, status }) => (
                        <PickerAppRow
                          key={item.key}
                          item={item}
                          status={status}
                          onToggle={() => toggleExeSelection(item.norm_exe)}
                        />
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
            · Blocked{" "}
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
              disabled={submitting || (loading && items.length === 0)}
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
