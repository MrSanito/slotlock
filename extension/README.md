# SlotLock Brave Extension (Manifest V3)

Enforces per-window tab limits (default **3**) and normal-window limits (default **1**) in Brave without reading page content or making network requests.

## Features

- **Tab & window limits**: Closes least recently used inactive tabs (`close_oldest`) or blocks newly opened ones (`block_new`) when exceeding your cap, and merges extra normal windows back cleanly.
- **Popups & DevTools preserved**: OAuth logins, payment popups (`win.type !== "normal"`), DevTools, and side panels are never blocked or closed.
- **Parked Tabs**: Every closed tab's title and URL is saved locally (up to 50 recent tabs) so you can **Reopen** or **Clear** anytime from the toolbar popup.
- **Friction cooldown**: Turning off enforcement or raising limits waits for a configurable cooldown timer (default `10` min; `0` disables).
- **Daemon Native Messaging sync**: Works standalone out of the box, and automatically syncs `max_tabs`, `max_windows`, and active profile when connected to `slotlock.exe` via `com.slotlock.daemon`.

## Install in Brave (Developer Mode)

1. Open `brave://extensions` in Brave.
2. Enable **Developer mode** (top right).
3. Click **Load unpacked** and select `c:\Projects\slotlock\extension`.
4. To sync limits with `slotlock.exe`, run `.\extension\install-native-host.ps1` (also run automatically by `.\installer\install-local.ps1`).
5. Fixed Extension ID: `cnebfidfcifojoklkcfikhdpdenefchl`
