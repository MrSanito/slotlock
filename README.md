# SlotLock

Ultra-light Windows focus enforcer that puts a hard cap on how many apps and windows can be open during a focus session.

## Overview

Instead of blocking websites by name, SlotLock enforces **slot limits** per profile:
- **Default `Focus` profile**:
  - **Slot A (Editor)**: `Code.exe` or `Antigravity IDE.exe` (max 1 window)
  - **Slot B (Terminal or Browser)**: `WindowsTerminal.exe` or `brave.exe` (max 1 window)
  - **Always allowed**: `explorer.exe`, `taskmgr.exe`, `SystemSettings.exe`, `slotlock.exe`, `slotlock-ui.exe`
  - **Free apps**: `Spotify.exe`, `CalculatorApp.exe`
- **Event-driven daemon (`daemon/`)**: Pure Win32 (`SetWinEventHook` + `EnumWindows`), no polling loops, `< 10 MB` RAM target, `< 5 MB` release binary.
- **On-demand UI (`ui/`)**: Tauri + React + Tailwind settings and local stats dashboard (`0 MB` RAM when closed).

## Project Layout

- `daemon/` — Rust background daemon (`slotlock.exe`)
- `ui/` — On-demand Tauri settings & stats app (`slotlock-ui.exe`)
- `extension/` — Manifest V3 Brave tab/window limiter extension (`SlotLock Tab Limit`)
- `installer/` — Inno Setup per-user installer script (`slotlock.iss`)
- `docs/` — Process discovery notes and app documentation

## Known Limitations (v1)

- **Elevated (admin) apps**: Because `slotlock.exe` runs as a normal user-level process (no admin required), Windows UIPI prevents closing elevated windows.
- **Process names**: Exact executable names must match Task Manager (`Antigravity IDE.exe`, `Code.exe`, `WindowsTerminal.exe`, `brave.exe`). Run `slotlock.exe --list` to verify visible windows.

## Dogfood Target

- Start date: 2026-11-29
