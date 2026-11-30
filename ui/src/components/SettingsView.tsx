import { useEffect, useState } from "react";
import { ChevronDown, Save } from "lucide-react";
import type { SlotLockConfig } from "../types";
import { ClearableInput } from "./ClearableInput";

interface Props {
  config: SlotLockConfig;
  autostart: boolean;
  onSaveConfig: (next: SlotLockConfig) => Promise<void>;
  onToggleAutostart: (enabled: boolean) => Promise<void>;
}

function ToggleRow({
  title,
  description,
  checked,
  onChange,
}: {
  title: string;
  description: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="flex items-center justify-between gap-4 py-2 cursor-pointer">
      <div>
        <p className="text-sm font-medium text-zinc-200">{title}</p>
        <p className="text-xs text-zinc-400">{description}</p>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        onClick={() => onChange(!checked)}
        className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition cursor-pointer ${
          checked ? "bg-emerald-500" : "bg-zinc-700"
        }`}
      >
        <span
          className={`inline-block h-3.5 w-3.5 transform rounded-full bg-white transition ${
            checked ? "translate-x-4.5" : "translate-x-1"
          }`}
        />
      </button>
    </label>
  );
}

export function SettingsView({
  config,
  autostart,
  onSaveConfig,
  onToggleAutostart,
}: Props) {
  const [draft, setDraft] = useState<SlotLockConfig>(() => structuredClone(config));
  const [saving, setSaving] = useState(false);
  const [showAdvanced, setShowAdvanced] = useState(false);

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
    <div className="space-y-5">
      <div className="rounded-2xl border border-zinc-800 bg-zinc-900/60 p-5 space-y-5">
        <div className="flex items-center justify-between gap-3">
          <div>
            <h3 className="text-base font-semibold text-zinc-100">Focus &amp; Timing</h3>
            <p className="text-xs text-zinc-400">
              During active sessions, rule changes wait for the cooldown timer.
            </p>
          </div>
          <button
            onClick={handleSave}
            disabled={saving}
            className="inline-flex items-center gap-2 rounded-xl bg-emerald-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-emerald-400 disabled:opacity-50 cursor-pointer"
          >
            <Save className="h-3.5 w-3.5" />
            {saving ? "Saving..." : "Save"}
          </button>
        </div>

        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <label className="space-y-1 text-sm">
            <span className="text-xs text-zinc-400">Default Focus duration (min, 0 = open)</span>
            <input
              type="number"
              min={0}
              max={180}
              value={draft.session.flow_minutes ?? 30}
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
            <span className="text-xs text-zinc-400">Default Break duration (min)</span>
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

          <label className="space-y-1.5 text-sm sm:col-span-2">
            <div className="flex items-center justify-between text-xs text-zinc-400">
              <span>Friction cooldown when loosening rules</span>
              <span className="font-medium text-zinc-200">{draft.session.cooldown_minutes} min</span>
            </div>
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
        </div>

        <div className="divide-y divide-zinc-800/70 border-t border-zinc-800 pt-2">
          <ToggleRow
            title="Show app picker before starting"
            description="Choose which open apps stay alive before locking in."
            checked={draft.session.prompt_picker_on_start ?? true}
            onChange={(checked) =>
              setDraft((p) => ({
                ...p,
                session: { ...p.session, prompt_picker_on_start: checked },
              }))
            }
          />
          <ToggleRow
            title="Start with Windows"
            description="Run SlotLock silently in the system tray at logon."
            checked={autostart}
            onChange={(checked) => void onToggleAutostart(checked)}
          />
        </div>
      </div>

      {/* Collapsible Advanced Settings */}
      <div className="rounded-2xl border border-zinc-800 bg-zinc-900/40">
        <button
          type="button"
          onClick={() => setShowAdvanced((v) => !v)}
          className="flex w-full items-center justify-between px-5 py-3.5 text-left text-sm font-medium text-zinc-300 hover:text-zinc-100 cursor-pointer"
        >
          <span>Advanced &amp; Hotkeys</span>
          <ChevronDown
            className={`h-4 w-4 text-zinc-500 transition-transform ${
              showAdvanced ? "rotate-180" : ""
            }`}
          />
        </button>

        {showAdvanced && (
          <div className="border-t border-zinc-800 px-5 py-4 space-y-4">
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
              <label className="space-y-1 text-sm">
                <span className="text-xs text-zinc-400">Close delay (ms)</span>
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
                <span className="text-xs text-zinc-400">Toggle Focus hotkey</span>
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

            <div className="divide-y divide-zinc-800/70 border-t border-zinc-800 pt-2">
              <ToggleRow
                title="Show notifications"
                description="Show a brief notice when a window is closed."
                checked={draft.enforcement.toast}
                onChange={(checked) =>
                  setDraft((p) => ({
                    ...p,
                    enforcement: { ...p.enforcement, toast: checked },
                  }))
                }
              />
              <ToggleRow
                title="Force-kill blocked apps (RAM saver)"
                description="Terminate blocked apps immediately so tray processes don't use RAM."
                checked={draft.enforcement.hard_kill}
                onChange={(checked) =>
                  setDraft((p) => ({
                    ...p,
                    enforcement: { ...p.enforcement, hard_kill: checked },
                  }))
                }
              />
              <ToggleRow
                title="Dry-run mode"
                description="Log blocks without actually closing any windows."
                checked={draft.enforcement.dry_run}
                onChange={(checked) =>
                  setDraft((p) => ({
                    ...p,
                    enforcement: { ...p.enforcement, dry_run: checked },
                  }))
                }
              />
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
