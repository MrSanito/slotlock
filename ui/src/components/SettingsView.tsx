import { useEffect, useState } from "react";
import { Save } from "lucide-react";
import type { SlotLockConfig } from "../types";
import { ClearableInput } from "./ClearableInput";

interface Props {
  config: SlotLockConfig;
  autostart: boolean;
  onSaveConfig: (next: SlotLockConfig) => Promise<void>;
  onToggleAutostart: (enabled: boolean) => Promise<void>;
}

export function SettingsView({
  config,
  autostart,
  onSaveConfig,
  onToggleAutostart,
}: Props) {
  const [draft, setDraft] = useState<SlotLockConfig>(() => structuredClone(config));
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setDraft(structuredClone(config));
  }, [config]);

  const handleSave = async () => {
    setSaving(true);
    try {
      await onSaveConfig(draft);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-5 space-y-5">
        <div className="flex items-center justify-between">
          <div>
            <h3 className="font-medium text-zinc-100">Friction & Hotkeys</h3>
            <p className="text-xs text-zinc-400">
              During an active session, rule edits wait for the cooldown timer.
            </p>
          </div>
          <button
            onClick={handleSave}
            disabled={saving}
            className="inline-flex items-center gap-2 rounded-lg bg-emerald-500 px-4 py-2 text-sm font-medium text-zinc-950 hover:bg-emerald-400 disabled:opacity-50 cursor-pointer"
          >
            <Save className="h-4 w-4" />
            {saving ? "Saving..." : "Save Settings"}
          </button>
        </div>

        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <label className="space-y-1 text-sm">
            <span className="text-xs text-zinc-400">Default Flow duration (minutes, 0 = open)</span>
            <input
              type="number"
              min={0}
              max={180}
              value={draft.session.flow_minutes ?? 25}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  session: {
                    ...p.session,
                    flow_minutes: Math.max(0, Math.min(180, Number(e.target.value) || 0)),
                  },
                }))
              }
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
          </label>

          <label className="space-y-1 text-sm">
            <span className="text-xs text-zinc-400">Default Break duration (minutes)</span>
            <input
              type="number"
              min={0}
              max={60}
              value={draft.session.break_minutes ?? 5}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  session: {
                    ...p.session,
                    break_minutes: Math.max(0, Math.min(60, Number(e.target.value) || 0)),
                  },
                }))
              }
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
          </label>

          <label className="space-y-1.5 text-sm">
            <span className="text-xs text-zinc-400">
              Cooldown (minutes: {draft.session.cooldown_minutes})
            </span>
            <input
              type="range"
              min={0}
              max={60}
              value={draft.session.cooldown_minutes}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  session: { ...p.session, cooldown_minutes: Number(e.target.value) },
                }))
              }
              className="w-full accent-emerald-500"
            />
          </label>

          <label className="space-y-1 text-sm">
            <span className="text-xs text-zinc-400">Close grace delay (ms)</span>
            <input
              type="number"
              min={250}
              max={60000}
              step={250}
              value={draft.enforcement.grace_ms}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  enforcement: {
                    ...p.enforcement,
                    grace_ms: Math.max(250, Number(e.target.value) || 3000),
                  },
                }))
              }
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
          </label>

          <label className="space-y-1 text-sm">
            <span className="text-xs text-zinc-400">Toggle session hotkey</span>
            <ClearableInput
              value={draft.hotkeys.toggle_session}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  hotkeys: { ...p.hotkeys, toggle_session: e.target.value },
                }))
              }
              onClear={() =>
                setDraft((p) => ({
                  ...p,
                  hotkeys: { ...p.hotkeys, toggle_session: "" },
                }))
              }
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
          </label>

          <label className="space-y-1 text-sm">
            <span className="text-xs text-zinc-400">Next profile hotkey</span>
            <ClearableInput
              value={draft.hotkeys.next_profile}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  hotkeys: { ...p.hotkeys, next_profile: e.target.value },
                }))
              }
              onClear={() =>
                setDraft((p) => ({
                  ...p,
                  hotkeys: { ...p.hotkeys, next_profile: "" },
                }))
              }
              className="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
          </label>
        </div>

        <div className="space-y-3 pt-2 border-t border-zinc-800">
          <label className="flex items-center justify-between gap-4 cursor-pointer">
            <div>
              <p className="text-sm font-medium text-zinc-200">
                Show window &amp; app picker before starting session
              </p>
              <p className="text-xs text-zinc-400">
                Pops a modal on Ctrl+Alt+F / Start Session to choose which open windows stay open.
              </p>
            </div>
            <input
              type="checkbox"
              checked={draft.session.prompt_picker_on_start ?? true}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  session: { ...p.session, prompt_picker_on_start: e.target.checked },
                }))
              }
              className="h-4 w-4 accent-emerald-500"
            />
          </label>

          <label className="flex items-center justify-between gap-4 cursor-pointer">
            <div>
              <p className="text-sm font-medium text-zinc-200">Auto-start at Windows logon</p>
              <p className="text-xs text-zinc-400">Writes HKCU Run entry for slotlock.exe --tray.</p>
            </div>
            <input
              type="checkbox"
              checked={autostart}
              onChange={(e) => onToggleAutostart(e.target.checked)}
              className="h-4 w-4 accent-emerald-500"
            />
          </label>

          <label className="flex items-center justify-between gap-4 cursor-pointer">
            <div>
              <p className="text-sm font-medium text-zinc-200">Show balloon notifications</p>
              <p className="text-xs text-zinc-400">Notify when a window is closed and why.</p>
            </div>
            <input
              type="checkbox"
              checked={draft.enforcement.toast}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  enforcement: { ...p.enforcement, toast: e.target.checked },
                }))
              }
              className="h-4 w-4 accent-emerald-500"
            />
          </label>

          <label className="flex items-center justify-between gap-4 cursor-pointer">
            <div>
              <p className="text-sm font-medium text-zinc-200">Dry-run mode</p>
              <p className="text-xs text-zinc-400">Log decisions without closing any windows.</p>
            </div>
            <input
              type="checkbox"
              checked={draft.enforcement.dry_run}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  enforcement: { ...p.enforcement, dry_run: e.target.checked },
                }))
              }
              className="h-4 w-4 accent-emerald-500"
            />
          </label>

          <label className="flex items-center justify-between gap-4 cursor-pointer">
            <div>
              <p className="text-sm font-medium text-zinc-200">
                Force-kill blocked apps immediately (RAM saver)
              </p>
              <p className="text-xs text-zinc-400">
                Terminates blocked apps immediately so background/tray processes do not consume RAM (skips save prompts).
              </p>
            </div>
            <input
              type="checkbox"
              checked={draft.enforcement.hard_kill}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  enforcement: { ...p.enforcement, hard_kill: e.target.checked },
                }))
              }
              className="h-4 w-4 accent-emerald-500"
            />
          </label>
        </div>
      </div>
    </div>
  );
}
