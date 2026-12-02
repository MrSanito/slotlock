function showToast(text) {
  const el = document.getElementById("toast");
  el.textContent = text;
  el.style.display = "block";
  setTimeout(() => {
    if (el.textContent === text) el.style.display = "none";
  }, 3200);
}

function formatRemainingMs(ms) {
  const secs = Math.max(0, Math.ceil(ms / 1000));
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

let activePending = null;

async function loadOptions() {
  const res = await chrome.runtime.sendMessage({ type: "get_popup_state" });
  if (!res || !res.ok) return;

  const s = res.settings;
  document.getElementById("maxTabs").value = String(s.maxTabs);
  document.getElementById("maxWindows").value = String(s.maxWindows);
  document.getElementById("overflowMode").value = s.overflowMode;
  document.getElementById("privateMode").value = s.privateMode;
  document.getElementById("cooldownMinutes").value = String(s.cooldownMinutes);
  document.getElementById("enabled").checked = Boolean(s.enabled);
  document.getElementById("countPinned").checked = Boolean(s.countPinned);
  document.getElementById("notifications").checked = Boolean(s.notifications);
  document.getElementById("followDaemon").checked = Boolean(s.followDaemon);
  document.getElementById("enforceOnlyInDaemonSession").checked = Boolean(
    s.enforceOnlyInDaemonSession
  );
  document.getElementById("protectedPrefixes").value = Array.isArray(s.protectedPrefixes)
    ? s.protectedPrefixes.join("\n")
    : "";

  if (res.extensionId) {
    document.getElementById("extIdDisplay").textContent = res.extensionId;
  }

  const syncEl = document.getElementById("daemonSyncStatus");
  if (res.effective.daemonFresh) {
    const prof = res.daemonState.profile_name || res.daemonState.profile_id || "Focus";
    const caps =
      typeof res.daemonState.max_tabs === "number"
        ? ` · max_tabs=${res.daemonState.max_tabs}`
        : "";
    syncEl.textContent = `Connected to SlotLock daemon (Profile: ${prof}${caps})`;
  } else {
    syncEl.textContent = "Daemon offline — using standalone extension settings";
  }

  activePending = res.pendingChange || null;
  renderPendingBanner();
}

function renderPendingBanner() {
  const banner = document.getElementById("pendingBanner");
  const text = document.getElementById("pendingText");
  if (activePending && activePending.applyAt > Date.now()) {
    banner.style.display = "flex";
    text.textContent = `Loosening change queued — applies in ${formatRemainingMs(
      activePending.applyAt - Date.now()
    )}`;
  } else {
    banner.style.display = "none";
    if (activePending) {
      activePending = null;
      void loadOptions();
    }
  }
}

document.getElementById("saveBtn").addEventListener("click", async () => {
  const next = {
    maxTabs: Number(document.getElementById("maxTabs").value) || 3,
    maxWindows: Number(document.getElementById("maxWindows").value) || 1,
    overflowMode: document.getElementById("overflowMode").value,
    privateMode: document.getElementById("privateMode").value,
    cooldownMinutes: Number(document.getElementById("cooldownMinutes").value) || 0,
    enabled: document.getElementById("enabled").checked,
    countPinned: document.getElementById("countPinned").checked,
    allowPopups: true,
    notifications: document.getElementById("notifications").checked,
    followDaemon: document.getElementById("followDaemon").checked,
    enforceOnlyInDaemonSession: document.getElementById("enforceOnlyInDaemonSession").checked,
    protectedPrefixes: document
      .getElementById("protectedPrefixes")
      .value.split(/\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean),
  };

  const res = await chrome.runtime.sendMessage({ type: "update_settings", settings: next });
  if (res && res.applied) {
    showToast("Options saved and applied.");
  } else if (res && res.pendingChange) {
    showToast("Loosening change queued behind friction cooldown.");
  }
  await loadOptions();
});

document.getElementById("cancelPendingBtn").addEventListener("click", async () => {
  await chrome.runtime.sendMessage({ type: "cancel_pending" });
  showToast("Pending change cancelled.");
  await loadOptions();
});

document.getElementById("reconnectBtn").addEventListener("click", async () => {
  await chrome.runtime.sendMessage({ type: "reconnect_daemon" });
  setTimeout(loadOptions, 400);
});

loadOptions();
setInterval(renderPendingBanner, 1000);
