# SlotLock Browser Extension (Manifest V3)

Enforces per-window tab limits (default **3**) and normal-window limits (default **1**) in Brave, Chrome, and Edge without reading page content or making network requests.

## Features

- **Tab & window limits**: Closes least recently used inactive tabs (`close_oldest`) or blocks newly opened ones (`block_new`) when exceeding your cap, and merges extra normal windows back cleanly.
- **Protected URL prefixes**: Prioritize keeping critical work URLs (such as `localhost` or docs) open by closing non-protected tabs first during overflow.
- **Popups & DevTools preserved**: OAuth logins, payment popups (`win.type !== "normal"`), DevTools, and side panels are never blocked or closed.
- **Parked Tabs & quick restore**: Every closed tab's title and URL is saved locally (up to 50 recent tabs) with live search filtering, **Reopen Last** (`Ctrl+Shift+Y`), or **Clear** in the popup.
- **Friction cooldown**: Turning off enforcement or raising limits waits for a configurable cooldown timer (default `10` min; `0` disables).
- **Daemon Native Messaging sync**: Works standalone out of the box, and automatically syncs `max_tabs`, `max_windows`, and active profile when connected to `slotlock.exe` via `com.slotlock.daemon`.

## Install in Brave / Chrome / Edge (Developer Mode)

1. Open `brave://extensions` (or `chrome://extensions` / `edge://extensions`).
2. Enable **Developer mode** (top right).
3. Click **Load unpacked** and select `extension/`.
4. To sync limits with `slotlock.exe`, run `.\extension\install-native-host.ps1` (also registered automatically by `.\installer\install-local.ps1` and the Windows installer).
5. Fixed Extension ID: `cnebfidfcifojoklkcfikhdpdenefchl`
