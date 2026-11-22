# SlotLock Brave Extension: PRD

Version 0.1 (draft) · Owner: Vishal · Updated: 29 Nov 2026 · Browser: Brave (Chromium, Manifest V3) · Part of SlotLock

## 1. Summary

A tiny Manifest V3 extension that keeps Brave inside two limits: a maximum number of tabs per window (default 3) and a maximum number of windows (default 1). It works fully on its own from day one (v0.1) and later takes its limits from the SlotLock daemon (v0.3) so a profile switch also changes the tab limit.

It never reads page content and never makes network requests.

## 2. Goals and non-goals

Goals

- Enforce the tab limit and window limit instantly and predictably.
- Lose nothing: every closed tab is parked in a list you can reopen.
- Near-zero memory: no persistent pages, no content scripts, event driven service worker.
- Standalone first. Works without the daemon.

Non-goals

- Website blocking (you already handle that)
- Reading or analysing pages, tracking history, analytics
- Syncing across devices
- Browsers other than Brave in v1

## 3. Functional requirements

- EX-1 (P0): Max tabs per window. Default 3, configurable 1 to 10. Pinned tabs count by default (option).
- EX-2 (P0): Overflow mode. close\_oldest (default): close the least recently used tab that is not active and not the one just opened. block\_new: close the newly opened tab instead.
- EX-3 (P0): Max windows. Default 1. When an extra normal window appears, move its tabs into the existing window (respecting the tab limit), then close the empty window.
- EX-4 (P0): Popup windows (OAuth logins, payment popups) are allowed and not counted. Devtools windows are ignored.
- EX-5 (P0): Private (incognito) windows: option, default treat like normal windows (counted and merged or closed). Requires Allow in Private in brave://extensions, otherwise the extension cannot see them. The daemon covers this gap as backup.
- EX-6 (P0): Toolbar badge shows used and max tabs (for example 3/3). Optional short notification when a tab is closed.
- EX-7 (P0): Options page: enabled, max tabs, max windows, overflow mode, count pinned, allow popups, private windows, notifications.
- EX-8 (P1): Parked tabs. When a tab is closed by the extension, save its title and URL to a local list. The toolbar popup shows the list with Reopen and Clear. Keep the last 50.
- EX-9 (P1): Startup restore handling. On browser start, wait until tab creation has been quiet for 3 seconds, then trim each window to the limit, keeping the most recently active tabs and parking the rest.
- EX-10 (P1): Friction. Turning the extension off or raising limits takes effect after a cooldown (default 10 minutes, same idea as the app). Setting 0 disables the delay.
- EX-11 (P1): Native messaging link to the daemon: receive enabled, max\_tabs, max\_windows and the active profile; send tab\_closed and window\_closed events. Fall back to saved options when disconnected.
- EX-12 (P2): Per-profile limits (Research 3 tabs, Reading 8 tabs) selected by the daemon.

## 4. Technical design

Permissions: tabs, storage. Later: nativeMessaging. No host permissions and no content scripts.

Manifest sketch

```json
{
  "manifest_version": 3,
  "name": "SlotLock Tab Limit",
  "version": "0.1.0",
  "background": { "service_worker": "background.js" },
  "permissions": ["tabs", "storage"],
  "action": { "default_popup": "popup.html" },
  "options_page": "options.html",
  "key": "PASTE_PUBLIC_KEY_HERE"
}
```

The fixed key makes the extension ID stable, which native messaging needs later.

Logic

- Register all listeners at the top level of background.js (service workers must do this): tabs.onCreated, tabs.onAttached, windows.onCreated, runtime.onStartup, runtime.onInstalled.
- enforceWindow(windowId): query tabs in the window. If count is above max, sort by lastAccessed ascending, skip the active tab and the newest tab, close the first (count minus max) tabs, park them.
- enforceWindows(): query normal windows. If more than max\_windows, move all tabs of the newest window into the oldest, then close it. Run enforceWindow on the target.
- Serialise work with a simple queue flag so a burst of events (Ctrl+click on 10 links) is handled one at a time.
- Settings live in chrome.storage.local. Transient flags live in chrome.storage.session.
- Service worker sleeps when idle, so memory stays near zero. Holding a native messaging connection keeps it alive in v0.3, which is a small, accepted cost.
- If lastAccessed is missing, fall back to tab index order.

Install

- Development: brave://extensions, turn on Developer mode, Load unpacked.
- Release: publish on the Chrome Web Store (works in Brave) for a small one-time developer fee.

## 5. Edge cases

- Burst of new tabs: queue and close oldest first, never the active one.
- Dragging a tab out of a window creates a new window: the extra window is merged back.
- Links opened from other apps land in the last active window and are counted normally.
- chrome:// and brave:// pages count as tabs.
- Tabs with a beforeunload prompt may need a confirm. Accept that.
- Brave Wallet, Rewards and Leo popups: popup type or side panel, ignored.
- Extension disabled or removed: nothing is enforced, the daemon still limits windows as backup.
- A window with only pinned tabs at the limit: the new tab is closed (block\_new behaviour) because pinned tabs are never closed.
- Tab groups and split view are treated as normal tabs and windows.

## 6. Non-functional requirements

- Memory: no persistent page. Attributable memory under 5 MB when active.
- Latency: limit enforced within 200 ms of the event.
- Privacy: no network access, no page access, parked tab list stored locally only.
- Size: about 300 lines of JavaScript, no dependencies, no build step.

## 7. Test checklist

- Open tabs 1 to 3 normally: nothing happens.
- Open the 4th tab: the oldest inactive tab closes and appears in the parked list. Badge shows 3/3.
- Ctrl+click 8 links quickly: ends with 3 tabs, active tab kept.
- Ctrl+N: the new window closes and its tab joins the first window.
- Drag a tab out: it returns.
- GitHub or Google login popup: opens and works.
- Pinned tab plus 2 normal tabs: counts as 3.
- Restart Brave with 10 restored tabs: trimmed to 3 after a short delay, rest parked.
- Private window with Allow in Private on: handled per option.
- Disable the extension: nothing is enforced, no errors.
- Reload the extension: no duplicate listeners or double closes.

## 8. Milestones

- v0.1 (1 to 2 days): tab limit, window limit, popups allowed, badge, basic options.
- v0.2: parked tabs list, startup restore handling, notifications, friction cooldown.
- v0.3: native messaging link to the daemon.
- v1.0: store listing, icon, privacy statement, README.

## 9. Open decisions

1. Overflow default: close\_oldest (recommended) or block\_new.
2. Pinned tabs counted: yes (default) or no.
3. Private windows: counted and merged (default) or blocked outright.
4. Cooldown for loosening limits: 10 minutes (default) or none while testing.
