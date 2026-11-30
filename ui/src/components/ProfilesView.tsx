import { useState } from "react";
import { Plus, Trash2, Save } from "lucide-react";
import type { Profile, Slot, SlotLockConfig } from "../types";
import { ClearableInput } from "./ClearableInput";

interface Props {
  config: SlotLockConfig;
  onSaveConfig: (next: SlotLockConfig) => Promise<void>;
  onJumpToAppsPicker: (profileId: string, slotIndex: number) => void;
}

export function ProfilesView({ config, onSaveConfig, onJumpToAppsPicker }: Props) {
  const [draft, setDraft] = useState<SlotLockConfig>(() => structuredClone(config));
  const [selectedId, setSelectedId] = useState<string>(config.session.active_profile);
  const [newAppInputs, setNewAppInputs] = useState<Record<number, string>>({});
  const [saving, setSaving] = useState(false);

  const selectedIndex = Math.max(
    0,
    draft.profiles.findIndex((p) => p.id === selectedId)
  );
  const selectedProfile: Profile | undefined = draft.profiles[selectedIndex];

  const updateProfile = (updater: (p: Profile) => Profile) => {
    setDraft((prev) => ({
      ...prev,
      profiles: prev.profiles.map((p, idx) => (idx === selectedIndex ? updater(p) : p)),
    }));
  };

  const addProfile = () => {
    const id = `profile_${Date.now().toString().slice(-4)}`;
    const nextProfile: Profile = {
      id,
      name: "New Profile",
      slots: [
        { name: "Primary", apps: ["Code.exe"], max_windows: 1 },
      ],
    };
    setDraft((prev) => ({ ...prev, profiles: [...prev.profiles, nextProfile] }));
    setSelectedId(id);
  };

  const deleteProfile = (id: string) => {
    if (draft.profiles.length <= 1) return;
    const remaining = draft.profiles.filter((p) => p.id !== id);
    setDraft((prev) => ({
      ...prev,
      session: {
        ...prev.session,
        active_profile:
          prev.session.active_profile === id ? remaining[0].id : prev.session.active_profile,
      },
      profiles: remaining,
    }));
    setSelectedId(remaining[0].id);
  };

  const addSlot = () => {
    const slot: Slot = { name: "New Slot", apps: ["WindowsTerminal.exe"], max_windows: 1 };
    updateProfile((p) => ({ ...p, slots: [...p.slots, slot] }));
  };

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
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          {draft.profiles.map((p) => (
            <button
              key={p.id}
              onClick={() => setSelectedId(p.id)}
              className={`rounded-lg border px-3 py-1.5 text-sm font-medium transition cursor-pointer ${
                p.id === selectedProfile?.id
                  ? "border-emerald-500/60 bg-emerald-500/15 text-emerald-200"
                  : "border-zinc-800 bg-zinc-900 text-zinc-300 hover:border-zinc-700"
              }`}
            >
              {p.name}
            </button>
          ))}
          <button
            onClick={addProfile}
            className="inline-flex items-center gap-1 rounded-lg border border-dashed border-zinc-700 px-3 py-1.5 text-sm text-zinc-300 hover:border-zinc-500 cursor-pointer"
          >
            <Plus className="h-4 w-4" />
            Add Profile
          </button>
        </div>

        <button
          onClick={handleSave}
          disabled={saving}
          className="inline-flex items-center gap-2 rounded-lg bg-emerald-500 px-4 py-2 text-sm font-medium text-zinc-950 hover:bg-emerald-400 disabled:opacity-50 cursor-pointer"
        >
          <Save className="h-4 w-4" />
          {saving ? "Saving..." : "Save Profiles"}
        </button>
      </div>

      {selectedProfile && (
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-5 space-y-5">
          <div className="flex flex-wrap items-end justify-between gap-4">
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 flex-1 max-w-lg">
              <label className="space-y-1 text-xs text-zinc-400">
                <span>Profile Name</span>
                <ClearableInput
                  value={selectedProfile.name}
                  onChange={(e) => updateProfile((p) => ({ ...p, name: e.target.value }))}
                  onClear={() => updateProfile((p) => ({ ...p, name: "" }))}
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </label>
              <label className="space-y-1 text-xs text-zinc-400">
                <span>Profile ID</span>
                <ClearableInput
                  value={selectedProfile.id}
                  onChange={(e) => {
                    const nextId = e.target.value;
                    updateProfile((p) => ({ ...p, id: nextId }));
                    setSelectedId(nextId);
                  }}
                  onClear={() => {
                    updateProfile((p) => ({ ...p, id: "" }));
                    setSelectedId("");
                  }}
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </label>
            </div>

            {draft.profiles.length > 1 && (
              <button
                onClick={() => deleteProfile(selectedProfile.id)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/30 px-3 py-2 text-xs text-rose-300 hover:bg-rose-500/10 cursor-pointer"
              >
                <Trash2 className="h-3.5 w-3.5" />
                Delete Profile
              </button>
            )}
          </div>

          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-medium text-zinc-300">Slots</h3>
              <button
                onClick={addSlot}
                className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
              >
                <Plus className="h-3.5 w-3.5" />
                Add Slot
              </button>
            </div>

            {selectedProfile.slots.map((slot, sIdx) => (
              <div
                key={sIdx}
                className="rounded-lg border border-zinc-800 bg-zinc-950/70 p-4 space-y-3"
              >
                <div className="flex flex-wrap items-end gap-3">
                  <label className="flex-1 min-w-[160px] space-y-1 text-xs text-zinc-400">
                    <span>Slot Name</span>
                    <ClearableInput
                      value={slot.name}
                      onChange={(e) =>
                        updateProfile((p) => ({
                          ...p,
                          slots: p.slots.map((s, idx) =>
                            idx === sIdx ? { ...s, name: e.target.value } : s
                          ),
                        }))
                      }
                      onClear={() =>
                        updateProfile((p) => ({
                          ...p,
                          slots: p.slots.map((s, idx) =>
                            idx === sIdx ? { ...s, name: "" } : s
                          ),
                        }))
                      }
                      className="w-full rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
                    />
                  </label>
                  <label className="w-28 space-y-1 text-xs text-zinc-400">
                    <span>Max Windows</span>
                    <input
                      type="number"
                      min={1}
                      max={20}
                      value={slot.max_windows}
                      onChange={(e) =>
                        updateProfile((p) => ({
                          ...p,
                          slots: p.slots.map((s, idx) =>
                            idx === sIdx
                              ? { ...s, max_windows: Math.max(1, Number(e.target.value) || 1) }
                              : s
                          ),
                        }))
                      }
                      className="w-full rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
                    />
                  </label>
                  <label className="w-28 space-y-1 text-xs text-zinc-400">
                    <span>Max Tabs (Brave)</span>
                    <ClearableInput
                      type="number"
                      min={1}
                      max={50}
                      placeholder="None"
                      value={slot.max_tabs ?? ""}
                      onChange={(e) =>
                        updateProfile((p) => ({
                          ...p,
                          slots: p.slots.map((s, idx) =>
                            idx === sIdx
                              ? {
                                  ...s,
                                  max_tabs: e.target.value ? Math.max(1, Number(e.target.value)) : null,
                                }
                              : s
                          ),
                        }))
                      }
                      onClear={() =>
                        updateProfile((p) => ({
                          ...p,
                          slots: p.slots.map((s, idx) =>
                            idx === sIdx ? { ...s, max_tabs: null } : s
                          ),
                        }))
                      }
                      className="w-full rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
                    />
                  </label>
                  <button
                    onClick={() =>
                      updateProfile((p) => ({
                        ...p,
                        slots: p.slots.filter((_, idx) => idx !== sIdx),
                      }))
                    }
                    className="rounded-lg border border-zinc-800 p-2 text-zinc-400 hover:border-rose-500/40 hover:text-rose-300 cursor-pointer"
                    title="Remove slot"
                  >
                    <Trash2 className="h-4 w-4" />
                  </button>
                </div>

                <div className="flex flex-wrap gap-2">
                  {slot.apps.map((app, aIdx) => (
                    <span
                      key={`${app}-${aIdx}`}
                      className="inline-flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-1 font-mono text-xs text-zinc-200"
                    >
                      {app}
                      <button
                        onClick={() =>
                          updateProfile((p) => ({
                            ...p,
                            slots: p.slots.map((s, idx) =>
                              idx === sIdx
                                ? { ...s, apps: s.apps.filter((_, j) => j !== aIdx) }
                                : s
                            ),
                          }))
                        }
                        className="text-zinc-500 hover:text-rose-400 cursor-pointer"
                      >
                        ×
                      </button>
                    </span>
                  ))}
                </div>

                <div className="flex flex-wrap gap-2">
                  <ClearableInput
                    placeholder="Add exe (e.g. Code.exe)"
                    value={newAppInputs[sIdx] ?? ""}
                    onChange={(e) =>
                      setNewAppInputs((prev) => ({ ...prev, [sIdx]: e.target.value }))
                    }
                    onClear={() => setNewAppInputs((prev) => ({ ...prev, [sIdx]: "" }))}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        const val = (newAppInputs[sIdx] ?? "").trim();
                        if (val) {
                          updateProfile((p) => ({
                            ...p,
                            slots: p.slots.map((s, idx) =>
                              idx === sIdx ? { ...s, apps: [...s.apps, val] } : s
                            ),
                          }));
                          setNewAppInputs((prev) => ({ ...prev, [sIdx]: "" }));
                        }
                      }
                    }}
                    containerClassName="relative flex-1 min-w-[180px]"
                    className="w-full rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-mono text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
                  />
                  <button
                    onClick={() => {
                      const val = (newAppInputs[sIdx] ?? "").trim();
                      if (!val) return;
                      updateProfile((p) => ({
                        ...p,
                        slots: p.slots.map((s, idx) =>
                          idx === sIdx ? { ...s, apps: [...s.apps, val] } : s
                        ),
                      }));
                      setNewAppInputs((prev) => ({ ...prev, [sIdx]: "" }));
                    }}
                    className="rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                  >
                    Add Exe
                  </button>
                  <button
                    onClick={() => onJumpToAppsPicker(selectedProfile.id, sIdx)}
                    className="rounded-lg border border-emerald-500/40 bg-emerald-500/10 px-3 py-1.5 text-xs text-emerald-300 hover:bg-emerald-500/20 cursor-pointer"
                  >
                    Pick Running App
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
