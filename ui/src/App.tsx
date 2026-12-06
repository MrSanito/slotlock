import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { LayoutDashboard, Sliders, AppWindow, Settings, BarChart3, Lock } from "lucide-react";
import {
  getLiveState,
  getSnapshot,
  saveConfig,
  sendDaemonAction,
  showFlowTimer,
  startDaemon,
  closeApp,
} from "./api";
import type { CompletedFlowSummary, SlotLockConfig, UiSnapshot } from "./types";
import { DashboardView } from "./components/DashboardView";

const ProfilesView = lazy(() =>
  import("./components/ProfilesView").then((m) => ({ default: m.ProfilesView }))
);
const AppsView = lazy(() =>
  import("./components/AppsView").then((m) => ({ default: m.AppsView }))
);
const SettingsView = lazy(() =>
  import("./components/SettingsView").then((m) => ({ default: m.SettingsView }))
);
const StatsView = lazy(() =>
  import("./components/StatsView").then((m) => ({ default: m.StatsView }))
);
const SessionPickerModal = lazy(() =>
  import("./components/SessionPickerModal").then((m) => ({ default: m.SessionPickerModal }))
);
const ConfirmKillModal = lazy(() =>
  import("./components/ConfirmKillModal").then((m) => ({ default: m.ConfirmKillModal }))
);
const CongratsModal = lazy(() =>
  import("./components/CongratsModal").then((m) => ({ default: m.CongratsModal }))
);

type Tab = "dashboard" | "profiles" | "apps" | "settings" | "stats";

export default function App() {
  const [tab, setTab] = useState<Tab>("dashboard");
  const [snapshot, setSnapshot] = useState<UiSnapshot | null>(null);
  const [startingDaemon, setStartingDaemon] = useState<boolean>(true);
  const [daemonError, setDaemonError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [showPicker, setShowPicker] = useState(false);
  const [showKillConfirm, setShowKillConfirm] = useState(false);
  const [congratsSummary, setCongratsSummary] = useState<CompletedFlowSummary | null>(null);
  const [customMinutes, setCustomMinutes] = useState<number | null>(null);
  const [targetSlot, setTargetSlot] = useState<{ profileId: string; slotIndex: number } | null>(
    null
  );
  const seenSummaryIdsRef = useRef<Set<string>>(new Set());
  const prevPhaseRef = useRef<string | undefined>(undefined);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3500);
  };

  const showCongratsOnce = (summary?: CompletedFlowSummary | null) => {
    if (!summary || seenSummaryIdsRef.current.has(summary.flow_id)) return;
    seenSummaryIdsRef.current.add(summary.flow_id);
    setCongratsSummary(summary);
  };

  const refresh = async (): Promise<UiSnapshot | null> => {
    try {
      const next = await getSnapshot(false);
      setSnapshot(next);
      if (next.daemon_connected) {
        setStartingDaemon(false);
        setDaemonError(null);
      }
      const nextPhase = next.state?.flow_phase;
      if (
        prevPhaseRef.current === "flow_running" &&
        nextPhase !== "flow_running" &&
        next.state?.last_completed_summary?.completed
      ) {
        showCongratsOnce(next.state.last_completed_summary);
      }
      prevPhaseRef.current = nextPhase;
      return next;
    } catch (e) {
      showToast(String(e));
      return null;
    }
  };

  const handleStartDaemon = async () => {
    setStartingDaemon(true);
    setDaemonError(null);
    try {
      await startDaemon();
      await refresh();
      showToast("SlotLock focus guard ready");
    } catch (e) {
      const msg = String(e);
      setDaemonError(msg);
      showToast(msg);
    } finally {
      setStartingDaemon(false);
    }
  };

  useEffect(() => {
    refresh();
    const unlistenNav = listen<string>("navigate-tab", (event) => {
      const nextTab = event.payload as Tab;
      if (["dashboard", "profiles", "apps", "settings", "stats"].includes(nextTab)) {
        setTab(nextTab);
      }
      refresh();
    });
    const unlistenPicker = listen("open-picker", () => {
      setShowPicker(true);
      refresh();
    });
    const unlistenExitPicker = listen("exit-picker-mode", () => {
      refresh();
    });
    const unlistenDaemon = listen<{ connected: boolean; error: string | null }>(
      "daemon-state-changed",
      (event) => {
        setStartingDaemon(false);
        setDaemonError(event.payload?.error ?? null);
        refresh();
      }
    );
    const unlistenSummary = listen<CompletedFlowSummary>("flow-summary", (event) => {
      showCongratsOnce(event.payload);
      refresh();
    });
    return () => {
      unlistenNav.then((unlisten) => unlisten());
      unlistenPicker.then((unlisten) => unlisten());
      unlistenExitPicker.then((unlisten) => unlisten());
      unlistenDaemon.then((unlisten) => unlisten());
      unlistenSummary.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    if (!snapshot) return;
    const phase = snapshot.state?.flow_phase ?? "idle";
    const ticking =
      !snapshot.daemon_connected ||
      phase === "flow_running" ||
      phase === "break_running" ||
      snapshot.state?.pending_config_remaining_secs != null;
    if (!ticking) return;

    const tick = async () => {
      if (!snapshot.daemon_connected) {
        await refresh();
        return;
      }
      const live = await getLiveState().catch(() => null);
      if (!live) {
        await refresh();
        return;
      }
      if (
        prevPhaseRef.current === "flow_running" &&
        live.flow_phase !== "flow_running" &&
        live.last_completed_summary?.completed
      ) {
        showCongratsOnce(live.last_completed_summary);
      }
      prevPhaseRef.current = live.flow_phase;
      setSnapshot((cur) => (cur ? { ...cur, daemon_connected: true, state: live } : cur));
    };

    const timer = setInterval(tick, 1000);
    return () => clearInterval(timer);
  }, [
    snapshot?.daemon_connected,
    snapshot?.state?.flow_phase,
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

  const handleConfirmedKillSession = async () => {
    setShowKillConfirm(false);
    try {
      await sendDaemonAction({ type: "force_end_session" });
      showToast("Session ended — all restrictions removed");
      const next = await refresh();
      if (next?.state?.last_completed_summary) {
        showCongratsOnce(next.state.last_completed_summary);
      }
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

  const effectiveMinutes = customMinutes ?? snapshot.config.session.flow_minutes ?? 30;

  const handleConfirmSessionPicker = async (payload: {
    profileId: string;
    keepHwnds: number[];
    allowAppsOnce: string[];
    newPermanentFreeApps: string[];
    flowMinutes: number;
    strictAllowedOnly?: boolean;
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
      flow_minutes: payload.flowMinutes,
      strict_allowed_only: payload.strictAllowedOnly ?? true,
    });

    if (snapshot.picker_mode) {
      await showFlowTimer(true);
      return;
    }

    setShowPicker(false);
    showToast("Flow session started");
    void showFlowTimer(false);
    await refresh();
  };

  if (snapshot.picker_mode) {
    return (
      <Suspense fallback={null}>
        <SessionPickerModal
          config={snapshot.config}
          initialFlowMinutes={effectiveMinutes}
          standalone
          onCancel={() => closeApp()}
          onConfirm={handleConfirmSessionPicker}
        />
      </Suspense>
    );
  }

  const navItems: { id: Tab; label: string; icon: React.ComponentType<{ className?: string }> }[] =
    [
      { id: "dashboard", label: "Focus", icon: LayoutDashboard },
      { id: "profiles", label: "Profiles", icon: Sliders },
      { id: "apps", label: "Apps", icon: AppWindow },
      { id: "stats", label: "Stats", icon: BarChart3 },
      { id: "settings", label: "Settings", icon: Settings },
    ];

  const activeProfileName =
    snapshot.state?.profile_name ?? snapshot.config.session.active_profile;

  return (
    <div className="flex h-screen flex-col bg-zinc-950 text-zinc-100">
      <header className="flex items-center justify-between border-b border-zinc-800/80 px-5 py-3">
        <div className="flex items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-emerald-500/15 text-emerald-400">
            <Lock className="h-3.5 w-3.5" />
          </div>
          <span className="text-sm font-semibold text-zinc-100">SlotLock</span>
          <span
            className={`inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium ${
              snapshot.daemon_connected
                ? "border-emerald-500/25 bg-emerald-500/10 text-emerald-300"
                : "border-zinc-800 bg-zinc-900 text-zinc-400"
            }`}
          >
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                snapshot.daemon_connected
                  ? "bg-emerald-400"
                  : startingDaemon
                  ? "bg-amber-400 animate-pulse"
                  : "bg-zinc-500"
              }`}
            />
            {snapshot.daemon_connected
              ? activeProfileName
              : startingDaemon
              ? "Starting..."
              : "Guard Off"}
          </span>
        </div>

        <nav className="flex items-center gap-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = tab === item.id;
            return (
              <button
                key={item.id}
                onClick={() => setTab(item.id)}
                className={`inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium transition cursor-pointer ${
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

      <main className="flex-1 overflow-y-auto px-5 py-6">
        <div className="mx-auto max-w-3xl space-y-4">
          {snapshot.state?.pending_config_remaining_secs != null && (
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-200">
              <span>
                Rule change queued behind friction cooldown — applies in{" "}
                <strong className="font-semibold tabular-nums">
                  {String(Math.floor(snapshot.state.pending_config_remaining_secs / 60)).padStart(
                    2,
                    "0"
                  )}
                  :{String(snapshot.state.pending_config_remaining_secs % 60).padStart(2, "0")}
                </strong>
                .
              </span>
              <button
                type="button"
                onClick={() =>
                  void handleAction({ type: "cancel_countdown" }, "Pending rule change cancelled")
                }
                className="rounded-lg border border-amber-400/40 bg-amber-500/20 px-3 py-1 font-medium text-amber-100 hover:bg-amber-500/30 cursor-pointer"
              >
                Cancel Pending
              </button>
            </div>
          )}
          <Suspense
            fallback={
              <div className="py-12 text-center text-xs text-zinc-500">Loading view...</div>
            }
          >
            {tab === "dashboard" && (
              <DashboardView
                daemonConnected={snapshot.daemon_connected}
                startingDaemon={startingDaemon}
                daemonError={daemonError}
                state={snapshot.state}
                config={snapshot.config}
                selectedMinutes={effectiveMinutes}
                onChangeMinutes={(mins) => setCustomMinutes(mins)}
                onStartDaemon={handleStartDaemon}
                onOpenPicker={() => setShowPicker(true)}
                onPauseOrResume={() => {
                  const phase = snapshot.state?.flow_phase;
                  handleAction({
                    type: phase === "flow_running" ? "pause_flow" : "resume_flow",
                  });
                }}
                onStartBreak={() => handleAction({ type: "start_break" }, "Break started — apps unlocked")}
                onKillSession={() => setShowKillConfirm(true)}
                onPopOutTimer={() => showFlowTimer(false)}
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
                initialStats={snapshot.stats ?? null}
                dataDir={snapshot.data_dir}
                onToast={showToast}
              />
            )}
          </Suspense>
        </div>
      </main>

      <Suspense fallback={null}>
        {showPicker && (
          <SessionPickerModal
            config={snapshot.config}
            initialFlowMinutes={effectiveMinutes}
            onCancel={() => setShowPicker(false)}
            onConfirm={handleConfirmSessionPicker}
          />
        )}

        <ConfirmKillModal
          open={showKillConfirm}
          onCancel={() => setShowKillConfirm(false)}
          onConfirm={handleConfirmedKillSession}
        />

        <CongratsModal
          summary={congratsSummary}
          onClose={() => setCongratsSummary(null)}
          onViewStats={() => {
            setCongratsSummary(null);
            setTab("stats");
          }}
        />
      </Suspense>

      {toast && (
        <div className="fixed bottom-4 right-4 rounded-lg border border-zinc-700 bg-zinc-900 px-4 py-2.5 text-xs text-zinc-100 shadow-xl">
          {toast}
        </div>
      )}
    </div>
  );
}
