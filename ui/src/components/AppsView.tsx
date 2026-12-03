import { useEffect, useState } from "react";
import { RefreshCw, Plus, ShieldCheck, Sparkles, AppWindow } from "lucide-react";
import { listRunningApps } from "../api";
import type { RunningApp, SlotLockConfig } from "../types";
import { ClearableInput } from "./ClearableInput";

interface Props {
  config: SlotLockConfig;
  daemonConnected: boolean;
  targetSlot: { profileId: string; slotIndex: number } | null;
  onSaveConfig: (next: SlotLockConfig) => Promise<void>;
}

const PROTECTED_ESSENTIALS = new Set([
  "explorer.exe",
  "taskmgr.exe",
  "systemsettings.exe",
  "slotlock.exe",
  "slotlock-ui.exe",
]);

export function AppsView({ config, daemonConnected, targetSlot, onSaveConfig }: Props) {
  const [apps, setApps] = useState<RunningApp[]>([]);
  const [loading, setLoading] = useState(false);
  const [freeInput, setFreeInput] = useState("");
  const [alwaysInput, setAlwaysInput] = useState("");
  const [draft, setDraft] = useState<SlotLockConfig>(() => structuredClone(config));

  useEffect(() => {
    setDraft(structuredClone(config));
  }, [config]);

  const refreshApps = async () => {
    setLoading(true);
    try {
      const list = await listRunningApps();
      setApps(list);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    refreshApps();
  }, [daemonConnected]);

  const addUnique = (list: string[], exe: string) => {
    const lower = exe.toLowerCase();
    if (list.some((x) => x.toLowerCase() === lower)) return list;
    return [...list, exe];
  };

  const addToFree = async (exe: string) => {
    const next = { ...draft, free_apps: addUnique(draft.free_apps, exe) };
    setDraft(next);
    await onSaveConfig(next);
  };

  const addToAlways = async (exe: string) => {
    const next = { ...draft, always_allowed: addUnique(draft.always_allowed, exe) };
    setDraft(next);
    await onSaveConfig(next);
  };

  const addToTargetSlot = async (exe: string) => {
    if (!targetSlot) return;
    const next = {
      ...draft,
      profiles: draft.profiles.map((p) =>
        p.id === targetSlot.profileId
          ? {
              ...p,
              slots: p.slots.map((s, idx) =>
                idx === targetSlot.slotIndex
                  ? { ...s, apps: addUnique(s.apps, exe) }
                  : s
              ),
            }
          : p
      ),
    };
    setDraft(next);
    await onSaveConfig(next);
  };

  const targetProfile = targetSlot
    ? draft.profiles.find((p) => p.id === targetSlot.profileId)
    : null;
  const targetSlotObj =
    targetProfile && targetSlot ? targetProfile.slots[targetSlot.slotIndex] : null;
  const totalMemoryMb = apps.reduce((sum, a) => sum + (a.memory_mb ?? 0), 0);

  return (
    <div className="space-y-6">
      <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <div className="flex items-center gap-2">
              <h3 className="font-medium text-zinc-100">Running Apps</h3>
              {totalMemoryMb > 0 && (
                <span className="rounded-md border border-zinc-700/80 bg-zinc-800/80 px-2 py-0.5 text-[11px] font-medium text-zinc-300 tabular-nums">
                  {totalMemoryMb} MB RAM
                </span>
              )}
            </div>
            <p className="text-xs text-zinc-400">
              {targetSlotObj
                ? `Adding to "${targetSlotObj.name}" in ${targetProfile?.name}`
                : "Add currently open apps directly to Free or Always Allowed."}
            </p>
          </div>
          <button
            onClick={refreshApps}
            disabled={loading}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-700 disabled:opacity-50 cursor-pointer"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            Refresh
          </button>
        </div>

        {!daemonConnected && apps.length === 0 ? (
          <p className="text-sm text-zinc-400">
            Connecting background guard — click Refresh to scan your open windows.
          </p>
        ) : apps.length === 0 ? (
          <p className="text-sm text-zinc-400">No visible user windows detected.</p>
        ) : (
          <div className="divide-y divide-zinc-800/70 rounded-lg border border-zinc-800 bg-zinc-950/60">
            {apps.map((app) => (
              <div
                key={app.exe_name}
                className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5"
              >
                <div className="flex items-center gap-3 min-w-0">
                  {app.icon_data_url ? (
                    <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-zinc-200/15 ring-1 ring-white/15 p-1.5">
                      <img
                        src={app.icon_data_url}
                        alt=""
                        className="h-full w-full object-contain"
                      />
                    </div>
                  ) : (
                    <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-zinc-800 ring-1 ring-white/10 text-zinc-400">
                      <AppWindow className="h-4 w-4" />
                    </div>
                  )}
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="font-mono text-sm text-zinc-100">{app.exe_name}</span>
                      <span className="text-xs text-zinc-500">
                        {app.window_count} win
                      </span>
                      {typeof app.memory_mb === "number" && (
                        <span className="rounded bg-zinc-800/90 px-1.5 py-0.5 text-[11px] text-zinc-300 tabular-nums">
                          {app.memory_mb} MB
                        </span>
                      )}
                    </div>
                    <p className="truncate text-xs text-zinc-500 max-w-md">
                      {app.sample_title || app.exe_path}
                    </p>
                  </div>
                </div>

                <div className="flex items-center gap-2">
                  {targetSlotObj && (
                    <button
                      onClick={() => addToTargetSlot(app.exe_name)}
                      className="rounded-md bg-emerald-500/20 px-2.5 py-1 text-xs font-medium text-emerald-300 hover:bg-emerald-500/30 cursor-pointer"
                    >
                      + {targetSlotObj.name}
                    </button>
                  )}
                  <button
                    onClick={() => addToFree(app.exe_name)}
                    className="rounded-md border border-zinc-700 px-2.5 py-1 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                  >
                    + Free
                  </button>
                  <button
                    onClick={() => addToAlways(app.exe_name)}
                    className="rounded-md border border-zinc-700 px-2.5 py-1 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                  >
                    + Always
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4 space-y-3">
          <div className="flex items-center gap-2">
            <Sparkles className="h-4 w-4 text-emerald-400" />
            <h3 className="font-medium text-zinc-100">Free Apps</h3>
          </div>
          <p className="text-xs text-zinc-400">
            Allowed during sessions without consuming any slot.
          </p>
          <div className="flex flex-wrap gap-1.5">
            {draft.free_apps.map((exe) => (
              <span
                key={exe}
                className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1 font-mono text-xs text-zinc-200"
              >
                {exe}
                <button
                  onClick={async () => {
                    const next = {
                      ...draft,
                      free_apps: draft.free_apps.filter((x) => x !== exe),
                    };
                    setDraft(next);
                    await onSaveConfig(next);
                  }}
                  className="text-zinc-500 hover:text-rose-400 cursor-pointer"
                >
                  ×
                </button>
              </span>
            ))}
          </div>
          <div className="flex gap-2">
            <ClearableInput
              value={freeInput}
              onChange={(e) => setFreeInput(e.target.value)}
              onClear={() => setFreeInput("")}
              placeholder="e.g. Spotify.exe"
              containerClassName="relative flex-1"
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 font-mono text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
            <button
              onClick={async () => {
                if (!freeInput.trim()) return;
                await addToFree(freeInput.trim());
                setFreeInput("");
              }}
              className="inline-flex items-center gap-1 rounded-lg bg-zinc-800 px-3 py-1.5 text-xs text-zinc-200 hover:bg-zinc-700 cursor-pointer"
            >
              <Plus className="h-3.5 w-3.5" />
              Add
            </button>
          </div>
        </div>

        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4 space-y-3">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-4 w-4 text-sky-400" />
            <h3 className="font-medium text-zinc-100">Always Allowed</h3>
          </div>
          <p className="text-xs text-zinc-400">
            OS essentials and SlotLock binaries that are never closed.
          </p>
          <div className="flex flex-wrap gap-1.5">
            {draft.always_allowed.map((exe) => {
              const locked = PROTECTED_ESSENTIALS.has(exe.toLowerCase());
              return (
                <span
                  key={exe}
                  className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-950 px-2.5 py-1 font-mono text-xs text-zinc-200"
                >
                  {exe}
                  {!locked && (
                    <button
                      onClick={async () => {
                        const next = {
                          ...draft,
                          always_allowed: draft.always_allowed.filter((x) => x !== exe),
                        };
                        setDraft(next);
                        await onSaveConfig(next);
                      }}
                      className="text-zinc-500 hover:text-rose-400 cursor-pointer"
                    >
                      ×
                    </button>
                  )}
                </span>
              );
            })}
          </div>
          <div className="flex gap-2">
            <ClearableInput
              value={alwaysInput}
              onChange={(e) => setAlwaysInput(e.target.value)}
              onClear={() => setAlwaysInput("")}
              placeholder="e.g. Raycast.exe"
              containerClassName="relative flex-1"
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 font-mono text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
            <button
              onClick={async () => {
                if (!alwaysInput.trim()) return;
                await addToAlways(alwaysInput.trim());
                setAlwaysInput("");
              }}
              className="inline-flex items-center gap-1 rounded-lg bg-zinc-800 px-3 py-1.5 text-xs text-zinc-200 hover:bg-zinc-700 cursor-pointer"
            >
              <Plus className="h-3.5 w-3.5" />
              Add
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
