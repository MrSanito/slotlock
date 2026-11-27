import { useEffect, useState } from "react";
import { LayoutDashboard, Sliders, AppWindow, Settings, BarChart3, Lock } from "lucide-react";
import {
  closeApp,
  exportStatsCsv,
  getSnapshot,
  saveConfig,
  sendDaemonAction,
  startDaemon,
} from "./api";
import type { SlotLockConfig, UiSnapshot } from "./types";
import { DashboardView } from "./components/DashboardView";
import { ProfilesView } from "./components/ProfilesView";
import { AppsView } from "./components/AppsView";
import { SettingsView } from "./components/SettingsView";
import { StatsView } from "./components/StatsView";
import { SessionPickerModal } from "./components/SessionPickerModal";

type Tab = "dashboard" | "profiles" | "apps" | "settings" | "stats";

export default function App() {
  const [tab, setTab] = useState<Tab>("dashboard");
  const [snapshot, setSnapshot] = useState<UiSnapshot | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [showPicker, setShowPicker] = useState(false);
  const [targetSlot, setTargetSlot] = useState<{ profileId: string; slotIndex: number } | null>(
    null
  );

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3500);
  };

  const refresh = async () => {
    try {
      const next = await getSnapshot();
      setSnapshot(next);
    } catch (e) {
      showToast(String(e));
    }
  };

  useEffect(() => {
    refresh();
  }, []);

  useEffect(() => {
    const countdownActive =
      snapshot?.state?.countdown_remaining_secs != null ||
      snapshot?.state?.pending_config_remaining_secs != null;
    if (!countdownActive) return;
    const timer = setInterval(refresh, 1000);
    return () => clearInterval(timer);
  }, [
    snapshot?.state?.countdown_remaining_secs,
    snapshot?.state?.pending_config_remaining_secs,
  ]);

  const handleSaveConfig = async (next: SlotLockConfig) => {
    try {
      const res = await saveConfig(next);
      showToast(res.message);
      await refresh();
    } catch (e) {
      showToast(String(e));
    }
  };

  const handleAction = async (action: Record<string, unknown>, feedback?: string) => {
    try {
      const res = await sendDaemonAction(action);
      if (feedback || res.message) {
        showToast(res.message ?? feedback ?? "Done");
      }
      await refresh();
    } catch (e) {
      showToast(String(e));
    }
  };

  if (!snapshot) {
    return (
      <div className="flex h-screen items-center justify-center bg-zinc-950 text-sm text-zinc-400">
        Loading SlotLock...
      </div>
    );
  }

  const handleConfirmSessionPicker = async (payload: {
    profileId: string;
    keepHwnds: number[];
    allowAppsOnce: string[];
    newPermanentFreeApps: string[];
  }) => {
    if (payload.newPermanentFreeApps.length > 0) {
      const existing = new Set(snapshot.config.free_apps.map((a) => a.toLowerCase()));
      const merged = [...snapshot.config.free_apps];
      for (const app of payload.newPermanentFreeApps) {
        if (!existing.has(app.toLowerCase())) {
          merged.push(app);
        }
      }
      await saveConfig({ ...snapshot.config, free_apps: merged });
    }

    await sendDaemonAction({
      type: "start_session",
      profile_id: payload.profileId,
      keep_hwnds: payload.keepHwnds,
      allow_apps_once: payload.allowAppsOnce,
    });

    if (snapshot.picker_mode) {
      await closeApp();
      return;
    }

    setShowPicker(false);
    showToast("Focus session started");
    await refresh();
  };

  if (snapshot.picker_mode) {
    return (
      <SessionPickerModal
        config={snapshot.config}
        standalone
        onCancel={() => closeApp()}
        onConfirm={handleConfirmSessionPicker}
      />
    );
  }

  const navItems: { id: Tab; label: string; icon: React.ComponentType<{ className?: string }> }[] =
    [
      { id: "dashboard", label: "Dashboard", icon: LayoutDashboard },
      { id: "profiles", label: "Profiles", icon: Sliders },
      { id: "apps", label: "Apps", icon: AppWindow },
      { id: "settings", label: "Settings", icon: Settings },
      { id: "stats", label: "Stats", icon: BarChart3 },
    ];

  return (
    <div className="flex h-screen flex-col bg-zinc-950 text-zinc-100">
      <header className="flex items-center justify-between border-b border-zinc-800/80 px-5 py-3">
        <div className="flex items-center gap-2.5">
          <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-emerald-500/15 text-emerald-400">
            <Lock className="h-4 w-4" />
          </div>
          <div>
            <h1 className="text-sm font-semibold leading-none text-zinc-100">SlotLock</h1>
            <p className="mt-1 text-[11px] text-zinc-500">
              {snapshot.daemon_connected ? "Daemon connected" : "Daemon offline"} ·{" "}
              {snapshot.data_dir}
            </p>
          </div>
        </div>

        <nav className="flex items-center gap-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = tab === item.id;
            return (
              <button
                key={item.id}
                onClick={() => setTab(item.id)}
                className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition cursor-pointer ${
                  active
                    ? "bg-zinc-800 text-zinc-100"
                    : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200"
                }`}
              >
                <Icon className="h-3.5 w-3.5" />
                {item.label}
              </button>
            );
          })}
        </nav>
      </header>

      <main className="flex-1 overflow-y-auto p-6">
        <div className="mx-auto max-w-4xl">
          {tab === "dashboard" && (
            <DashboardView
              daemonConnected={snapshot.daemon_connected}
              state={snapshot.state}
              config={snapshot.config}
              onStartDaemon={async () => {
                try {
                  await startDaemon();
                  await refresh();
                  showToast("Daemon started");
                } catch (e) {
                  showToast(String(e));
                }
              }}
              onToggleSession={() => {
                if (snapshot.state?.session_active) {
                  handleAction({ type: "end_session" });
                } else {
                  setShowPicker(true);
                }
              }}
              onForceStop={() => handleAction({ type: "force_end_session" }, "Focus blocker stopped")}
              onCancelCountdown={() => handleAction({ type: "cancel_countdown" })}
              onSwitchProfile={(profile_id) =>
                handleAction({ type: "switch_profile", profile_id })
              }
            />
          )}

          {tab === "profiles" && (
            <ProfilesView
              config={snapshot.config}
              onSaveConfig={handleSaveConfig}
              onJumpToAppsPicker={(profileId, slotIndex) => {
                setTargetSlot({ profileId, slotIndex });
                setTab("apps");
              }}
            />
          )}

          {tab === "apps" && (
            <AppsView
              config={snapshot.config}
              daemonConnected={snapshot.daemon_connected}
              targetSlot={targetSlot}
              onSaveConfig={handleSaveConfig}
            />
          )}

          {tab === "settings" && (
            <SettingsView
              config={snapshot.config}
              autostart={snapshot.state?.autostart ?? snapshot.config.session.autostart}
              onSaveConfig={handleSaveConfig}
              onToggleAutostart={async (enabled) => {
                if (snapshot.daemon_connected) {
                  await handleAction({ type: "set_autostart", enabled });
                } else {
                  await handleSaveConfig({
                    ...snapshot.config,
                    session: { ...snapshot.config.session, autostart: enabled },
                  });
                }
              }}
            />
          )}

          {tab === "stats" && (
            <StatsView
              stats={snapshot.stats}
              onExportCsv={async () => {
                try {
                  const path = await exportStatsCsv();
                  showToast(`Exported CSV to ${path}`);
                } catch (e) {
                  showToast(String(e));
                }
              }}
            />
          )}
        </div>
      </main>

      {showPicker && (
        <SessionPickerModal
          config={snapshot.config}
          onCancel={() => setShowPicker(false)}
          onConfirm={handleConfirmSessionPicker}
        />
      )}

      {toast && (
        <div className="fixed bottom-4 right-4 rounded-lg border border-zinc-700 bg-zinc-900 px-4 py-2.5 text-xs text-zinc-100 shadow-xl">
          {toast}
        </div>
      )}
    </div>
  );
}
