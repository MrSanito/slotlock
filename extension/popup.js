function formatRelativeTime(ts) {
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return `${diffSec}s ago`;
  const m = Math.floor(diffSec / 60);
  if (m < 60) return `${m}m ago`;
  const h = Math.floor(m / 60);
  return `${h}h ago`;
}

function formatRemainingMs(ms) {
  const secs = Math.max(0, Math.ceil(ms / 1000));
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

function showToast(text) {
  const el = document.getElementById("toast");
  el.textContent = text;
  el.style.display = "block";
  setTimeout(() => {
    if (el.textContent === text) el.style.display = "none";
  }, 2600);
}

let cachedState = null;

async function refreshPopup() {
  const res = await chrome.runtime.sendMessage({ type: "get_popup_state" });
  if (!res || !res.ok) return;
  cachedState = res;

  const { settings, pendingChange, parkedTabs, daemonState, effective, currentTabCount } = res;
  const subStatus = document.getElementById("subStatus");
  const daemonPill = document.getElementById("daemonPill");
  const daemonLabel = document.getElementById("daemonLabel");
  const counterEl = document.getElementById("tabCounter");
  const ruleSummary = document.getElementById("ruleSummary");
  const toggleBtn = document.getElementById("toggleEnabledBtn");

  if (effective.daemonFresh) {
    daemonPill.classList.add("linked");
    const prof = daemonState.profile_name || daemonState.profile_id || "Synced";
    daemonLabel.textContent = daemonState.session_active ? `Flow · ${prof}` : `Daemon · ${prof}`;
  } else {
    daemonPill.classList.remove("linked");
    daemonLabel.textContent = "Standalone";
  }

  subStatus.textContent = effective.effectiveEnabled
    ? "Enforcing tab & window cap"
    : settings.enforceOnlyInDaemonSession && !daemonState.session_active
    ? "Waiting for Flow session"
    : "Paused";

  counterEl.innerHTML = `${currentTabCount} / ${effective.effectiveMaxTabs} <span>tabs</span>`;
  const modeLabel = settings.overflowMode === "block_new" ? "Block new" : "Close oldest";
  ruleSummary.textContent = `Max ${effective.effectiveMaxTabs} tabs · ${effective.effectiveMaxWindows} win · ${modeLabel}`;

  toggleBtn.textContent = settings.enabled ? "Pause" : "Enable";
  toggleBtn.className = settings.enabled ? "btn" : "btn btn-primary";

  const banner = document.getElementById("pendingBanner");
  const pendingText = document.getElementById("pendingText");
  if (pendingChange && pendingChange.applyAt > Date.now()) {
    banner.style.display = "flex";
    const rem = formatRemainingMs(pendingChange.applyAt - Date.now());
    pendingText.textContent = `Loosening change applies in ${rem}`;
  } else {
    banner.style.display = "none";
  }

  const countEl = document.getElementById("parkedCount");
  const listEl = document.getElementById("parkedList");
  const clearBtn = document.getElementById("clearParkedBtn");
  const reopenLastBtn = document.getElementById("reopenLastBtn");
  const searchInput = document.getElementById("parkedSearch");
  const items = Array.isArray(parkedTabs) ? parkedTabs : [];
  countEl.textContent = String(items.length);
  clearBtn.style.display = items.length > 0 ? "inline-flex" : "none";
  reopenLastBtn.style.display = items.length > 0 ? "inline-flex" : "none";
  searchInput.style.display = items.length > 1 ? "block" : "none";

  const query = (searchInput.value || "").trim().toLowerCase();
  const filtered = query
    ? items.filter(
        (it) =>
          (it.title || "").toLowerCase().includes(query) ||
          (it.url || "").toLowerCase().includes(query)
      )
    : items;

  listEl.innerHTML = "";
  if (items.length === 0) {
    const empty = document.createElement("div");
    empty.className = "empty-state";
    empty.textContent = "No parked tabs yet. Tabs closed by SlotLock are saved here.";
    listEl.appendChild(empty);
    return;
  }

  if (filtered.length === 0) {
    const empty = document.createElement("div");
    empty.className = "empty-state";
    empty.textContent = "No parked tabs match your filter.";
    listEl.appendChild(empty);
    return;
  }

  for (const item of filtered) {
    const row = document.createElement("div");
    row.className = "parked-item";

    const meta = document.createElement("div");
    meta.className = "parked-meta";

    const title = document.createElement("p");
    title.className = "parked-title";
    title.textContent = item.title || item.url;
    title.title = item.title || item.url;

    const url = document.createElement("p");
    url.className = "parked-url";
    url.textContent = `${formatRelativeTime(item.closedAt)} · ${item.url}`;
    url.title = item.url;

    meta.appendChild(title);
    meta.appendChild(url);

    const actions = document.createElement("div");
    actions.className = "parked-actions";

    const reopenBtn = document.createElement("button");
    reopenBtn.className = "btn btn-primary";
    reopenBtn.textContent = "Reopen";
    reopenBtn.onclick = async () => {
      await chrome.runtime.sendMessage({ type: "reopen_parked", id: item.id });
      await refreshPopup();
    };

    const dropBtn = document.createElement("button");
    dropBtn.className = "btn btn-ghost";
    dropBtn.textContent = "×";
    dropBtn.title = "Remove from list";
    dropBtn.onclick = async () => {
      await chrome.runtime.sendMessage({ type: "remove_parked", id: item.id });
      await refreshPopup();
    };

    actions.appendChild(reopenBtn);
    actions.appendChild(dropBtn);

    row.appendChild(meta);
    row.appendChild(actions);
    listEl.appendChild(row);
  }
}

document.getElementById("openOptions").addEventListener("click", () => {
  chrome.runtime.openOptionsPage();
});

document.getElementById("toggleEnabledBtn").addEventListener("click", async () => {
  if (!cachedState) return;
  const next = { ...cachedState.settings, enabled: !cachedState.settings.enabled };
  const res = await chrome.runtime.sendMessage({ type: "update_settings", settings: next });
  if (res && !res.applied && res.pendingChange) {
    showToast(`Pause scheduled in ${cachedState.settings.cooldownMinutes} min`);
  }
  await refreshPopup();
});

document.getElementById("cancelPendingBtn").addEventListener("click", async () => {
  await chrome.runtime.sendMessage({ type: "cancel_pending" });
  showToast("Cancelled pending change");
  await refreshPopup();
});

document.getElementById("clearParkedBtn").addEventListener("click", async () => {
  await chrome.runtime.sendMessage({ type: "clear_parked" });
  await refreshPopup();
});

document.getElementById("reopenLastBtn").addEventListener("click", async () => {
  await chrome.runtime.sendMessage({ type: "reopen_last_parked" });
  await refreshPopup();
});

document.getElementById("parkedSearch").addEventListener("input", () => {
  void refreshPopup();
});

refreshPopup();
setInterval(() => {
  if (cachedState && cachedState.pendingChange) {
    refreshPopup();
  }
}, 1000);
