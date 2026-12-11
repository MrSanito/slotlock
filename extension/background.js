// SlotLock Brave Extension (MV3) - Event-driven tab & window limit enforcer

const NATIVE_HOST = "com.slotlock.daemon";
const MAX_PARKED = 50;
const STARTUP_QUIET_MS = 3000;
const PENDING_ALARM = "slotlock_pending_apply";
const HEARTBEAT_ALARM = "slotlock_daemon_heartbeat";
const STARTUP_ALARM = "slotlock_startup_trim";

const DEFAULT_SETTINGS = Object.freeze({
  enabled: true,
  maxTabs: 3,
  maxWindows: 1,
  overflowMode: "close_oldest", // "close_oldest" | "block_new"
  countPinned: true,
  allowPopups: true,
  privateMode: "merge", // "merge" | "block" | "ignore"
  notifications: false,
  cooldownMinutes: 10,
  followDaemon: true,
  enforceOnlyInDaemonSession: false,
  protectedPrefixes: [],
});

const DEFAULT_DAEMON_STATE = Object.freeze({
  connected: false,
  session_active: false,
  mode: "idle",
  profile_id: "",
  profile_name: "",
  max_tabs: null,
  max_windows: null,
  lastSeenAt: 0,
});

let nativePort = null;
let queueTail = Promise.resolve();
let startupQuietUntil = 0;
let reopeningUrl = null;
const exemptNewTabIds = new Set();

function clamp(n, min, max) {
  const num = Number(n);
  if (!Number.isFinite(num)) return min;
  return Math.max(min, Math.min(max, Math.round(num)));
}

function sanitizeSettings(raw) {
  const s = { ...DEFAULT_SETTINGS, ...(raw || {}) };
  s.enabled = Boolean(s.enabled);
  s.maxTabs = clamp(s.maxTabs, 1, 10);
  s.maxWindows = clamp(s.maxWindows, 1, 5);
  s.overflowMode = s.overflowMode === "block_new" ? "block_new" : "close_oldest";
  s.countPinned = Boolean(s.countPinned);
  s.allowPopups = Boolean(s.allowPopups);
  s.privateMode = ["merge", "block", "ignore"].includes(s.privateMode) ? s.privateMode : "merge";
  s.notifications = Boolean(s.notifications);
  s.cooldownMinutes = clamp(s.cooldownMinutes, 0, 60);
  s.followDaemon = Boolean(s.followDaemon);
  s.enforceOnlyInDaemonSession = Boolean(s.enforceOnlyInDaemonSession);
  s.protectedPrefixes = Array.isArray(s.protectedPrefixes)
    ? Array.from(
        new Set(
          s.protectedPrefixes
            .map((p) => String(p || "").trim().toLowerCase())
            .filter(Boolean)
        )
      ).slice(0, 50)
    : [];
  return s;
}

async function getStorageState() {
  const local = await chrome.storage.local.get(["settings", "pendingChange", "parkedTabs"]);
  let settings = sanitizeSettings(local.settings);
  let pendingChange = local.pendingChange || null;
  const parkedTabs = Array.isArray(local.parkedTabs) ? local.parkedTabs : [];

  if (pendingChange && Date.now() >= pendingChange.applyAt) {
    settings = sanitizeSettings(pendingChange.nextSettings);
    pendingChange = null;
    await chrome.storage.local.set({ settings, pendingChange: null });
    await chrome.alarms.clear(PENDING_ALARM);
  }

  let daemonState = { ...DEFAULT_DAEMON_STATE };
  try {
    const sess = await chrome.storage.session.get(["daemonState"]);
    if (sess && sess.daemonState) {
      daemonState = { ...DEFAULT_DAEMON_STATE, ...sess.daemonState };
    }
  } catch (_) {}

  return { settings, pendingChange, parkedTabs, daemonState };
}

async function saveDaemonState(patch) {
  let current = { ...DEFAULT_DAEMON_STATE };
  try {
    const sess = await chrome.storage.session.get(["daemonState"]);
    if (sess && sess.daemonState) current = { ...current, ...sess.daemonState };
  } catch (_) {}
  const next = { ...current, ...patch };
  try {
    await chrome.storage.session.set({ daemonState: next });
  } catch (_) {}
  return next;
}

function resolveEffectiveLimits(settings, daemonState) {
  let effectiveEnabled = settings.enabled;
  let effectiveMaxTabs = settings.maxTabs;
  let effectiveMaxWindows = settings.maxWindows;

  const daemonFresh = daemonState.connected && Date.now() - daemonState.lastSeenAt < 120000;
  if (settings.followDaemon && daemonFresh) {
    if (typeof daemonState.max_tabs === "number" && daemonState.max_tabs >= 1) {
      effectiveMaxTabs = clamp(daemonState.max_tabs, 1, 10);
    }
    if (typeof daemonState.max_windows === "number" && daemonState.max_windows >= 1) {
      effectiveMaxWindows = clamp(daemonState.max_windows, 1, 5);
    }
    if (settings.enforceOnlyInDaemonSession) {
      effectiveEnabled = settings.enabled && Boolean(daemonState.session_active);
    }
  } else if (settings.enforceOnlyInDaemonSession) {
    effectiveEnabled = false;
  }

  return { effectiveEnabled, effectiveMaxTabs, effectiveMaxWindows, daemonFresh };
}

function connectNative() {
  if (nativePort) return;
  try {
    const port = chrome.runtime.connectNative(NATIVE_HOST);
    nativePort = port;

    port.onMessage.addListener((msg) => {
      queueTask(() => handleDaemonMessage(msg));
    });

    port.onDisconnect.addListener(() => {
      nativePort = null;
      const err = chrome.runtime.lastError ? chrome.runtime.lastError.message : "";
      void err;
      queueTask(async () => {
        await saveDaemonState({ connected: false });
        await updateBadge();
      });
    });

    port.postMessage({ type: "hello", client: "extension" });
  } catch (_) {
    nativePort = null;
  }
}

function sendNativeEvent(eventKind, count) {
  try {
    if (!nativePort) connectNative();
    if (nativePort) {
      nativePort.postMessage({ type: "event", event: eventKind, count });
    }
  } catch (_) {
    nativePort = null;
  }
}

async function handleDaemonMessage(msg) {
  if (!msg || typeof msg !== "object") return;
  if (msg.type === "state") {
    await saveDaemonState({
      connected: true,
      session_active: Boolean(msg.session_active),
      mode: msg.flow_phase || msg.mode || "idle",
      profile_id: msg.profile_id || "",
      profile_name: msg.profile_name || "",
      max_tabs: typeof msg.max_tabs === "number" ? msg.max_tabs : null,
      max_windows: typeof msg.max_windows === "number" ? msg.max_windows : null,
      lastSeenAt: Date.now(),
    });
    await runEnforcement(null);
  } else if (msg.type === "error") {
    await saveDaemonState({ connected: false });
    await updateBadge();
  }
}

function getTabUrl(tab) {
  return (tab && (tab.url || tab.pendingUrl)) || "";
}

function isBlankNewTab(url) {
  if (!url) return true;
  const u = url.toLowerCase();
  return u === "about:blank" || u === "chrome://newtab/" || u === "brave://newtab/";
}

async function parkTabs(tabsToPark) {
  const clean = tabsToPark
    .map((t) => ({ tab: t, url: getTabUrl(t) }))
    .filter(({ tab, url }) => tab && url && !isBlankNewTab(url))
    .map(({ tab, url }) => ({
      id: `${Date.now()}_${tab.id}_${Math.random().toString(36).slice(2, 6)}`,
      title: tab.title || url,
      url,
      favIconUrl: tab.favIconUrl || "",
      closedAt: Date.now(),
    }));

  if (clean.length === 0) return;

  const { parkedTabs } = await getStorageState();
  const seenUrls = new Set();
  const merged = [];
  for (const item of [...clean.reverse(), ...parkedTabs]) {
    if (seenUrls.has(item.url)) continue;
    seenUrls.add(item.url);
    merged.push(item);
    if (merged.length >= MAX_PARKED) break;
  }
  await chrome.storage.local.set({ parkedTabs: merged });
}

function isProtectedTab(tab, protectedPrefixes) {
  if (!Array.isArray(protectedPrefixes) || protectedPrefixes.length === 0) return false;
  const raw = getTabUrl(tab).toLowerCase();
  if (!raw) return false;
  let host = "";
  let hostname = "";
  let hostAndPath = raw;
  try {
    const parsed = new URL(raw);
    host = parsed.host.toLowerCase();
    hostname = parsed.hostname.toLowerCase();
    hostAndPath = `${host}${parsed.pathname}`.toLowerCase();
  } catch (_) {}
  return protectedPrefixes.some((prefix) => {
    if (prefix.includes("://") && !prefix.startsWith("http://") && !prefix.startsWith("https://")) {
      return raw.startsWith(prefix);
    }
    const clean = prefix.replace(/^https?:\/\//, "").replace(/\/+$/, "");
    if (!clean) return false;
    if (clean.includes("/")) {
      return hostAndPath === clean || hostAndPath.startsWith(`${clean}/`);
    }
    return (
      host === clean ||
      (hostname !== "" && (hostname === clean || hostname.endsWith(`.${clean}`)))
    );
  });
}

function pickVictimTab(tabs, overflowMode, justCreatedTabId, protectedPrefixes) {
  const unpinned = tabs.filter((t) => !t.pinned);
  if (unpinned.length === 0) return null;

  if (
    overflowMode === "block_new" &&
    justCreatedTabId != null &&
    !exemptNewTabIds.has(justCreatedTabId)
  ) {
    const created = unpinned.find((t) => t.id === justCreatedTabId);
    if (created) return created;
  }

  // Filter out the active tab and freshly opened tab when using close_oldest (EX-2).
  let candidates = unpinned.filter((t) => !t.active && t.id !== justCreatedTabId);
  if (candidates.length === 0) {
    candidates = unpinned.filter((t) => !t.active);
  }
  if (candidates.length === 0) {
    candidates = unpinned;
  }

  // Prefer closing non-protected tabs before falling back to protected URL prefixes.
  const nonProtected = candidates.filter((t) => !isProtectedTab(t, protectedPrefixes));
  if (nonProtected.length > 0) {
    candidates = nonProtected;
  }

  candidates.sort((a, b) => {
    const la = typeof a.lastAccessed === "number" ? a.lastAccessed : 0;
    const lb = typeof b.lastAccessed === "number" ? b.lastAccessed : 0;
    if (la !== lb) return la - lb;
    const ia = typeof a.index === "number" ? a.index : 0;
    const ib = typeof b.index === "number" ? b.index : 0;
    if (ia !== ib) return ia - ib;
    return (a.id || 0) - (b.id || 0);
  });

  return candidates[0] || null;
}

async function enforceSingleWindow(win, settings, effectiveMaxTabs, justCreatedTabId) {
  if (!win || !Array.isArray(win.tabs)) return 0;

  let workingTabs = [...win.tabs];
  const closedTabs = [];

  while (true) {
    const counted = settings.countPinned
      ? workingTabs.length
      : workingTabs.filter((t) => !t.pinned).length;
    if (counted <= effectiveMaxTabs) break;

    const victim = pickVictimTab(
      workingTabs,
      settings.overflowMode,
      justCreatedTabId,
      settings.protectedPrefixes
    );
    if (!victim || victim.id == null) break;

    workingTabs = workingTabs.filter((t) => t.id !== victim.id);
    try {
      await chrome.tabs.remove(victim.id);
      closedTabs.push(victim);
    } catch (_) {}
  }

  if (justCreatedTabId != null) {
    exemptNewTabIds.delete(justCreatedTabId);
  }

  if (closedTabs.length > 0) {
    await parkTabs(closedTabs);
    sendNativeEvent("tab_closed", closedTabs.length);
    if (settings.notifications) {
      const sample = closedTabs[0].title || closedTabs[0].url || "tab";
      chrome.notifications.create({
        type: "basic",
        iconUrl: "icons/icon48.png",
        title: "SlotLock parked a tab",
        message:
          closedTabs.length === 1
            ? `Parked "${sample}" (max ${effectiveMaxTabs} tabs).`
            : `Parked ${closedTabs.length} excess tabs (max ${effectiveMaxTabs} tabs).`,
      });
    }
  }

  return closedTabs.length;
}

async function enforceWindowsAndTabs(focusWindowId, justCreatedTabId) {
  if (Date.now() < startupQuietUntil) {
    await updateBadge();
    return;
  }

  const { settings, daemonState } = await getStorageState();
  const { effectiveEnabled, effectiveMaxTabs, effectiveMaxWindows } = resolveEffectiveLimits(
    settings,
    daemonState
  );

  if (!effectiveEnabled) {
    await updateBadge();
    return;
  }

  const allWindows = await chrome.windows.getAll({ populate: true });
  // Ignore non-normal windows (OAuth/payment popups, devtools, side panels) per EX-4.
  const normalWindows = allWindows
    .filter((w) => w.type === "normal")
    .sort((a, b) => (a.id || 0) - (b.id || 0));

  const managed = [];
  for (const w of normalWindows) {
    if (w.incognito) {
      if (settings.privateMode === "ignore") continue;
      if (settings.privateMode === "block") {
        await parkTabs(w.tabs || []);
        try {
          await chrome.windows.remove(w.id);
          sendNativeEvent("window_closed", 1);
        } catch (_) {}
        continue;
      }
    }
    managed.push(w);
  }

  // Merge excess normal windows into the oldest matching window (EX-3).
  if (managed.length > effectiveMaxWindows) {
    const keepCount = effectiveMaxWindows;
    const survivors = managed.slice(0, keepCount);
    const extras = managed.slice(keepCount);

    for (const extra of extras) {
      const matchingTarget = survivors.find((s) => Boolean(s.incognito) === Boolean(extra.incognito));
      const movableTabs = (extra.tabs || []).filter((t) => t.id != null);

      if (matchingTarget && movableTabs.length > 0) {
        const ids = movableTabs.map((t) => t.id);
        try {
          await chrome.tabs.move(ids, { windowId: matchingTarget.id, index: -1 });
        } catch (_) {}
      } else {
        await parkTabs(movableTabs);
      }

      try {
        await chrome.windows.remove(extra.id);
        sendNativeEvent("window_closed", 1);
      } catch (_) {}
    }

    // Re-fetch updated windows after merge before trimming tab counts.
    const refreshed = await chrome.windows.getAll({ populate: true });
    for (const w of refreshed) {
      if (w.type !== "normal") continue;
      if (w.incognito && settings.privateMode !== "merge") continue;
      await enforceSingleWindow(w, settings, effectiveMaxTabs, justCreatedTabId);
    }
  } else {
    for (const w of managed) {
      const createdInThis = w.id === focusWindowId ? justCreatedTabId : null;
      await enforceSingleWindow(w, settings, effectiveMaxTabs, createdInThis);
    }
  }

  await updateBadge();
}

async function runEnforcement(justCreatedInfo) {
  const focusWinId = justCreatedInfo ? justCreatedInfo.windowId : null;
  const createdTabId = justCreatedInfo ? justCreatedInfo.tabId : null;
  await enforceWindowsAndTabs(focusWinId, createdTabId);
}

function queueTask(fn) {
  queueTail = queueTail.then(fn).catch(() => {});
  return queueTail;
}

async function getTargetNormalWindow(settings) {
  try {
    const win = await chrome.windows.getLastFocused({ populate: true });
    if (
      win &&
      win.type === "normal" &&
      !(win.incognito && settings.privateMode === "ignore")
    ) {
      return win;
    }
    const all = await chrome.windows.getAll({ populate: true, windowTypes: ["normal"] });
    const eligible = all.filter((w) => !(w.incognito && settings.privateMode === "ignore"));
    return eligible.find((w) => w.focused) || eligible[0] || null;
  } catch (_) {
    return null;
  }
}

function countWindowTabs(win, settings) {
  if (!win || !Array.isArray(win.tabs)) return 0;
  return settings.countPinned ? win.tabs.length : win.tabs.filter((t) => !t.pinned).length;
}

async function updateBadge() {
  const { settings, daemonState } = await getStorageState();
  const { effectiveEnabled, effectiveMaxTabs } = resolveEffectiveLimits(settings, daemonState);

  if (!effectiveEnabled) {
    await chrome.action.setBadgeText({ text: "OFF" });
    await chrome.action.setBadgeBackgroundColor({ color: "#52525b" });
    return;
  }

  const win = await getTargetNormalWindow(settings);
  const count = countWindowTabs(win, settings);

  const color =
    count > effectiveMaxTabs ? "#ef4444" : count === effectiveMaxTabs ? "#f59e0b" : "#10b981";
  await chrome.action.setBadgeText({ text: `${count}/${effectiveMaxTabs}` });
  await chrome.action.setBadgeBackgroundColor({ color });
}

function isLoosening(prev, next) {
  if (prev.enabled && !next.enabled) return true;
  if (next.maxTabs > prev.maxTabs) return true;
  if (next.maxWindows > prev.maxWindows) return true;
  if (prev.countPinned && !next.countPinned) return true;
  if (!prev.enforceOnlyInDaemonSession && next.enforceOnlyInDaemonSession) return true;
  if (prev.privateMode !== "ignore" && next.privateMode === "ignore") return true;
  if (next.cooldownMinutes < prev.cooldownMinutes) return true;
  return false;
}

async function applyOrQueueSettings(rawNext) {
  const { settings: current } = await getStorageState();
  const next = sanitizeSettings(rawNext);

  if (isLoosening(current, next) && current.cooldownMinutes > 0) {
    const applyAt = Date.now() + current.cooldownMinutes * 60_000;
    const pendingChange = { nextSettings: next, applyAt };
    await chrome.storage.local.set({ pendingChange });
    await chrome.alarms.create(PENDING_ALARM, { when: applyAt });
    return { applied: false, pendingChange, settings: current };
  }

  await chrome.storage.local.set({ settings: next, pendingChange: null });
  await chrome.alarms.clear(PENDING_ALARM);
  await queueTask(() => runEnforcement(null));
  return { applied: true, pendingChange: null, settings: next };
}

function scheduleStartupTrim() {
  startupQuietUntil = Date.now() + STARTUP_QUIET_MS;
  chrome.alarms.create(STARTUP_ALARM, { when: startupQuietUntil + 100 });
}

// --- Top-level MV3 Service Worker Listeners (PRD §4) ---

chrome.runtime.onInstalled.addListener(async () => {
  const existing = await chrome.storage.local.get(["settings"]);
  if (!existing.settings) {
    await chrome.storage.local.set({
      settings: { ...DEFAULT_SETTINGS },
      pendingChange: null,
      parkedTabs: [],
    });
  }
  chrome.alarms.create(HEARTBEAT_ALARM, { periodInMinutes: 0.5 });
  connectNative();
  queueTask(() => updateBadge());
});

chrome.runtime.onStartup.addListener(() => {
  chrome.alarms.create(HEARTBEAT_ALARM, { periodInMinutes: 0.5 });
  connectNative();
  scheduleStartupTrim();
});

chrome.tabs.onCreated.addListener((tab) => {
  const tabUrl = getTabUrl(tab);
  if (reopeningUrl && tabUrl === reopeningUrl && tab.id != null) {
    exemptNewTabIds.add(tab.id);
    reopeningUrl = null;
  }
  if (Date.now() < startupQuietUntil) {
    scheduleStartupTrim();
    return;
  }
  queueTask(() => runEnforcement({ windowId: tab.windowId, tabId: tab.id }));
});

chrome.tabs.onAttached.addListener((tabId, attachInfo) => {
  queueTask(() => runEnforcement({ windowId: attachInfo.newWindowId, tabId }));
});

chrome.tabs.onRemoved.addListener(() => {
  queueTask(() => updateBadge());
});

chrome.tabs.onActivated.addListener(() => {
  queueTask(() => updateBadge());
});

chrome.windows.onCreated.addListener((win) => {
  if (win.type !== "normal") return;
  if (Date.now() < startupQuietUntil) {
    scheduleStartupTrim();
    return;
  }
  queueTask(() => runEnforcement(null));
});

chrome.windows.onFocusChanged.addListener(() => {
  queueTask(() => updateBadge());
});

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === PENDING_ALARM || alarm.name === STARTUP_ALARM) {
    if (alarm.name === STARTUP_ALARM) {
      startupQuietUntil = 0;
    }
    queueTask(() => runEnforcement(null));
  } else if (alarm.name === HEARTBEAT_ALARM) {
    try {
      if (!nativePort) connectNative();
      else nativePort.postMessage({ type: "hello", client: "extension" });
    } catch (_) {
      nativePort = null;
    }
  }
});

async function reopenParkedEntry(targetId) {
  const { parkedTabs } = await getStorageState();
  if (parkedTabs.length === 0) return false;
  const target = targetId ? parkedTabs.find((p) => p.id === targetId) : parkedTabs[0];
  if (!target) return false;

  await chrome.storage.local.set({
    parkedTabs: parkedTabs.filter((p) => p.id !== target.id),
  });
  reopeningUrl = target.url;
  try {
    const created = await chrome.tabs.create({ url: target.url, active: true });
    if (created && created.id != null) {
      exemptNewTabIds.add(created.id);
    }
  } finally {
    reopeningUrl = null;
  }
  return true;
}

if (chrome.commands && chrome.commands.onCommand) {
  chrome.commands.onCommand.addListener((command) => {
    if (command === "reopen-last-parked") {
      queueTask(() => reopenParkedEntry(null));
    }
  });
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  (async () => {
    if (!msg || typeof msg !== "object") return { ok: false };

    if (msg.type === "get_popup_state") {
      try {
        if (!nativePort) connectNative();
        else nativePort.postMessage({ type: "hello", client: "extension" });
      } catch (_) {
        nativePort = null;
      }
      const state = await getStorageState();
      const effective = resolveEffectiveLimits(state.settings, state.daemonState);
      const win = await getTargetNormalWindow(state.settings);
      const currentTabCount = countWindowTabs(win, state.settings);
      return {
        ok: true,
        ...state,
        effective,
        currentTabCount,
        extensionId: chrome.runtime.id,
      };
    }

    if (msg.type === "update_settings") {
      const res = await applyOrQueueSettings(msg.settings);
      return { ok: true, ...res };
    }

    if (msg.type === "cancel_pending") {
      await chrome.storage.local.set({ pendingChange: null });
      await chrome.alarms.clear(PENDING_ALARM);
      return { ok: true };
    }

    if (msg.type === "reopen_parked") {
      const reopened = await reopenParkedEntry(msg.id);
      return { ok: true, reopened };
    }

    if (msg.type === "reopen_last_parked") {
      const reopened = await reopenParkedEntry(null);
      return { ok: true, reopened };
    }

    if (msg.type === "remove_parked") {
      const { parkedTabs } = await getStorageState();
      await chrome.storage.local.set({
        parkedTabs: parkedTabs.filter((p) => p.id !== msg.id),
      });
      return { ok: true };
    }

    if (msg.type === "clear_parked") {
      await chrome.storage.local.set({ parkedTabs: [] });
      return { ok: true };
    }

    if (msg.type === "reconnect_daemon") {
      nativePort = null;
      connectNative();
      return { ok: true };
    }

    return { ok: false };
  })().then(sendResponse);

  return true;
});

connectNative();
queueTask(() => updateBadge());
