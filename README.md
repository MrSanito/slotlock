# SlotLock

Ultra-light Windows focus enforcer that puts a hard cap on how many apps, windows, and browser tabs can be open during a focus session.

## Overview

Instead of relying solely on site blocklists, SlotLock enforces **slot limits** per profile:

- **Default `Focus` profile**:
  - **Slot A (`Editor`)**: `Code.exe` or `Antigravity IDE.exe` (max 1 window)
  - **Slot B (`Terminal or Browser`)**: `WindowsTerminal.exe` or `brave.exe` (max 1 window, max 3 tabs via the browser extension)
  - **Always allowed**: `explorer.exe`, `taskmgr.exe`, `SystemSettings.exe`, `slotlock.exe`, `slotlock-ui.exe`, `Docker Desktop.exe`
  - **Free apps**: `Spotify.exe`, `CalculatorApp.exe`
- **Event-driven Win32 daemon (`daemon/`)**: Pure Win32 (`SetWinEventHook` + `EnumWindows`), no polling loops, `< 10 MB` RAM target, `< 5 MB` release binary.
- **On-demand UI (`ui/`)**: Tauri + React + Tailwind settings, Flow timer widget, and local stats dashboard (`0 MB` RAM when closed).
- **Browser extension (`extension/`)**: Manifest V3 extension (`SlotLock Tab Limit`) for Brave, Chrome, and Edge synced over Native Messaging.

## Features

- **Slot-based enforcement**: Keeps only one app per slot and caps window counts per app during active Flow sessions, with optional `dry_run` and `hard_kill` modes.
- **Flow timer & breaks**: Configurable focus/break durations, pause/resume/reset, always-on-top resizable Flow timer widget, and friction cooldown when loosening rules mid-session.
- **Scheduled Focus Windows**: Weekday and local time-window rules (`HH:MM`–`HH:MM`) that auto-start a chosen profile on schedule without background polling.
- **Local stats & streaks**: Durable JSONL ledger (`%APPDATA%\SlotLock\history\focus_ledger.jsonl`) with D/W/M/Y Recharts graphs, daily focus goal progress, current/best day streaks, and CSV/JSON export.
- **Running App RAM view**: On-demand working-set memory breakdown for running apps inside the Apps view.
- **Browser tab & window control**: Automatic tab parking (up to 50 recent tabs) with popup search, protected URL prefixes, and `Ctrl+Shift+Y` quick restore.

## Project Layout

- `daemon/` — Rust background daemon (`slotlock.exe`)
- `ui/` — On-demand Tauri settings & stats app (`slotlock-ui.exe`)
- `extension/` — Manifest V3 Brave/Chrome/Edge tab & window limiter (`SlotLock Tab Limit`)
- `installer/` — Per-user PowerShell install script (`install-local.ps1`) and Inno Setup script (`slotlock.iss`)
- `docs/` — Process discovery notes ([process-names.md](docs/process-names.md))

## Building & Testing

### Daemon (`daemon/`)
```powershell
cd daemon
cargo test
cargo build --release
```

### UI (`ui/`)
```powershell
cd ui
npm install
npm run build
cd src-tauri
cargo build --release
```

### Local Install & Native Messaging
After building release binaries for `daemon` and `ui`:
```powershell
.\installer\install-local.ps1 -Autostart -Launch
```
Or compile `installer\slotlock.iss` with Inno Setup (`ISCC.exe`) to build `SlotLock-Setup-0.9.0.exe` (bundles `slotlock.exe`, `slotlock-ui.exe`, `extension/`, and registers Native Messaging for Brave, Chrome, and Edge).

Load the browser extension unpacked from `extension/` at `brave://extensions` (or `chrome://extensions` / `edge://extensions`) with **Developer mode** enabled.

## Known Limitations (v0.9)

- **Elevated (admin) apps**: Because `slotlock.exe` runs as a normal user-level process (no admin required), Windows UIPI prevents closing elevated windows.
- **Process names**: Exact executable names must match Task Manager (`Antigravity IDE.exe`, `Code.exe`, `WindowsTerminal.exe`, `brave.exe`). Run `slotlock.exe --list` to verify visible windows (see [docs/process-names.md](docs/process-names.md)).

## Dogfood Target

- Start date: 2026-11-29
