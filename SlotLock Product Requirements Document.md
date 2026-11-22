# SlotLock: Product Requirements Document

Version 0.1 (draft) · Owner: Vishal · Updated: 29 Nov 2026 · Platform: Windows 10/11 · Working name: SlotLock (rename anytime)

## 1. Summary

SlotLock is an ultra-light Windows tool that enforces a hard cap on how many apps, windows and browser tabs can be open while you work. You start a focus session, pick a profile, and anything that breaks the rules is closed with a short notification.

Default profile (“Focus”): two slots. Slot A holds one editor (VS Code or Antigravity). Slot B holds one of terminal or Brave (1 window, max 3 tabs). Everything else is closed.

Three parts: a Rust background daemon (target under 10 MB RAM), a Brave extension for tab and window limits (separate PRD), and an on-demand settings UI that uses zero RAM when closed.

## 2. Problem

- Distraction on a dev machine is not only websites. It is the ninth window, the fourteenth tab, the “quick” second browser window. Site blockers do not help here.
- Existing focus tools block by name (blocklists). They do not enforce quantity limits (“only 2 things at once”), which is what actually keeps context small.
- Most focus tools are heavy (Electron, 150+ MB) and compete with the editor for RAM.

## 3. Goals and non-goals

Goals

- G1: Enforce a slot limit on apps during a focus session, within 100 ms of a window appearing.
- G2: Enforce tab and window limits in Brave.
- G3: Idle footprint: daemon under 10 MB private memory, under 0.1% CPU.
- G4: Add friction against impulsive cheating without ever trapping the user.
- G5: Work fully offline. No account, no telemetry.

Non-goals (v1)

- Website blocking (already handled by your hosts-file blocks)
- macOS, Linux, mobile
- Cloud sync, accounts, payments
- Per-project time tracking, AI features, team features
- Browsers other than Brave (Chrome and Edge may work later since the extension is Chromium based)

## 4. Users

- Primary: Vishal, a freelance full-stack developer who works in an editor, a terminal and a browser, and loses focus to extra windows and tabs.
- Secondary: developers and students on Windows who want a strict, simple “only these 2 things” mode. Validate with 10 interviews before building paid features.

## 5. Core concepts

- Session: a period during which rules are enforced. Outside a session nothing is touched.
- Profile: a named rule set (for example Focus, Research). One active at a time.
- Slot: one place in a profile. A slot lists the apps allowed to fill it, and only one of them can occupy it at a time (VS Code or Antigravity, not both).
- Always allowed: system essentials that never count and are never closed (Explorer, Task Manager, Settings, SlotLock itself).
- Free apps: apps you choose that do not use a slot (for example Spotify, Calculator).
- App instance: all visible top-level windows of one executable. A slot is occupied while its app has at least one such window.

## 6. Functional requirements

Priority: P0 must ship in v1.0, P1 should, P2 later.

Session and profiles

- FR-1 (P0): Start and stop a session from the tray menu and a global hotkey (default Ctrl+Alt+F).
- FR-2 (P0): Profiles with N slots, each slot with a list of allowed apps and max windows per app.
- FR-3 (P0): Switch the active profile from the tray menu and hotkey (default Ctrl+Alt+P cycles).
- FR-4 (P1): Scheduled sessions (for example weekdays 10:00 to 18:00).
- FR-5 (P1): Session timer with optional Pomodoro-style breaks. A break temporarily suspends enforcement.

Enforcement

- FR-6 (P0): When a window of a non-permitted app appears, close it gracefully (WM\_CLOSE) and show a toast: what was closed and why.
- FR-7 (P0): If a slot is taken by app X, any other app in that slot is rejected (“Slot A is used by VS Code”).
- FR-8 (P0): If an app exceeds its max windows, the newest window is closed.
- FR-9 (P0): Apps not listed anywhere (not in the profile, free apps or always allowed) are rejected during a session.
- FR-10 (P1): Optional hard kill if an app ignores close for N seconds. Off by default because it can lose unsaved work.
- FR-11 (P0): Never touch always-allowed apps or its own windows.
- FR-12 (P1): Dry-run mode: log what would be closed without closing anything. Used for testing rules.

Browser

- FR-13 (P0): The extension enforces max tabs and max windows in Brave (see Extension PRD).
- FR-14 (P0): The daemon also enforces Brave max windows as a backup if the extension is missing.
- FR-15 (P1): Daemon and extension share the active profile through native messaging so a profile switch updates tab limits.

Friction and safety

- FR-16 (P0): During a session, rule changes and early exit take effect after a cooldown (default 10 minutes, range 0 to 60). The countdown is visible and cancellable.
- FR-17 (P0): Task Manager and Windows Settings are always reachable. The user can always end the app. SlotLock adds friction, not a cage.
- FR-18 (P1): Auto start at logon.

Settings and insights

- FR-19 (P1): Tray menu only in v0.x. Settings UI in v1.0 to edit profiles, free apps, cooldown, hotkeys.
- FR-20 (P1): Pick-from-running-apps helper: choose an app from the currently running ones instead of typing exe names.
- FR-21 (P1): Local stats: focus minutes per day, blocks per day, top blocked apps. Stored locally.
- FR-22 (P2): Export stats as CSV.

## 7. Key user flows

Start of day

1. Boot. SlotLock starts from the Run key and sits in the tray, idle.
2. Press Ctrl+Alt+F. The session starts with the default profile. Toast: “Focus session on. Slots: Editor, Terminal or Brave.”
3. Open VS Code: allowed, fills Slot A.
4. Open Antigravity: closed, toast “Slot A is used by VS Code.”
5. Open Brave: fills Slot B. Open a second Brave window: closed (the extension merges its tabs). Open a fourth tab: the oldest tab closes.
6. Open Windows Terminal while Brave holds Slot B: closed, toast “Slot B is used by Brave.”

Switching work

1. Close Brave. Slot B frees after 2 seconds.
2. Open Windows Terminal: allowed.

Ending early

1. Tray, End session. A 10 minute countdown starts. Cancel any time.
2. When it reaches zero the session ends. The early exit is logged in stats.

## 8. Non-functional requirements

- Memory: daemon private working set at most 10 MB after 8 hours. Measure with Task Manager and PowerShell.
- CPU: below 0.1% average when idle. No polling loops. Event driven only.
- Latency: from window shown to close sent, under 100 ms in the normal case.
- Binary: daemon under 5 MB. No runtime or extra installs needed.
- Privacy: no network calls. No keystroke or content logging. Logs contain app names and timestamps only.
- Reliability: a crash must never leave you locked out. On restart the daemon resumes session state from disk, or starts idle.
- Compatibility: Windows 10 22H2 and Windows 11, x64 only for v1.
- Security: user-level process, no admin needed. Config is plain JSON in the user profile.

## 9. Architecture

Components

1. slotlock.exe (Rust daemon): tray icon, global hotkeys, win-event hook loop, decision engine, enforcement, config and stats, named pipe server.
2. slotlock.exe --native-host: the same binary, started by Brave for native messaging. It relays JSON between the extension (stdio) and the daemon (named pipe).
3. Brave extension: tab and window limits.
4. slotlock-ui.exe (Tauri): settings and stats. Started from the tray, exits when closed.

Design decisions

- It is a user-session app, not a Windows service. Services run in session 0 and cannot see or close your windows. Autostart goes through the HKCU Run key.
- Event driven: SetWinEventHook with EVENT\_OBJECT\_SHOW and EVENT\_SYSTEM\_FOREGROUND. The callback only pushes the window handle to a channel. A worker thread decides.
- Pure decision function: decide(rules, live\_state, new\_window) returns Allow or Deny(reason). No Win32 calls inside, so it is fully unit tested.
- Live state comes from enumeration (EnumWindows), not counters, so nothing drifts when apps crash.
- Identify apps by full exe path and name, not by window class. VS Code, Brave and other Chromium-based apps all use the class Chrome\_WidgetWin\_1.
- Count only real windows: top level, unowned, visible, not WS\_EX\_TOOLWINDOW, not DWM-cloaked.
- Few dependencies and no async runtime: std threads and channels. Release profile with opt-level z, lto, panic abort and strip.

Decision logic

1. If the app is always allowed or free, allow.
2. If no session is active, allow.
3. Find the slot that lists this app. None found: deny (not in profile).
4. Slot is occupied by a different app: deny (slot taken).
5. Slot is occupied by this app and its window count is at max: deny (window limit).
6. Otherwise allow.

Config example (stored at %APPDATA%/SlotLock/config.json)

```json
{
  "version": 1,
  "session": { "cooldown_minutes": 10, "active_profile": "focus" },
  "always_allowed": ["explorer.exe", "taskmgr.exe", "SystemSettings.exe", "slotlock.exe", "slotlock-ui.exe"],
  "free_apps": ["Spotify.exe", "CalculatorApp.exe"],
  "profiles": [
    {
      "id": "focus",
      "name": "Focus",
      "slots": [
        { "name": "Editor", "apps": ["Code.exe", "antigravity.exe"], "max_windows": 1 },
        { "name": "Terminal or Browser", "apps": ["WindowsTerminal.exe", "brave.exe"], "max_windows": 1, "max_tabs": 3 }
      ]
    }
  ],
  "enforcement": { "grace_ms": 3000, "hard_kill": false, "toast": true, "dry_run": false },
  "hotkeys": { "toggle_session": "Ctrl+Alt+F", "next_profile": "Ctrl+Alt+P" }
}
```

Note: confirm the real process names (especially Antigravity) in Task Manager before relying on this sample.

## 10. Edge cases

- Elevated (admin) apps cannot be closed by a normal user process because UIPI blocks the message. Documented limitation in v1. An optional elevated mode can come later.
- Splash or helper windows that appear before the main window: ignore owned windows and windows with empty titles for 1 second.
- One app, many processes (VS Code, Brave): count windows by handle, never by process.
- App restart: a slot is released only after 2 seconds with no visible windows, so a quick restart does not hand the slot to another app.
- Windows Terminal can host several windows under one process model. Counting by handle still works. A new tab is not a new window and is allowed.
- Brave restores many tabs on startup. The extension waits for the restore to settle, then trims (see Extension PRD).
- OAuth and login popups in Brave: popup-type windows are allowed by the extension and not counted as windows.
- Unsaved work: only WM\_CLOSE is sent by default, so apps show their own save prompts. If the prompt stays unanswered the window stays open; the daemon retries once, then only notifies.
- UAC and the secure desktop cannot be controlled and are never touched.
- Virtual desktops: windows on other desktops still count.
- Fullscreen games and launchers are rejected like any other app during a session. End the session to play.

## 11. Success metrics

Personal dogfood (first 14 days)

- Daemon memory at most 10 MB after 8 hours.
- Zero data-loss incidents.
- Average focused hours per day goes up compared with the week before.
- Early exits drop below 1 per day by week 2.

Product validation

- 10 developer interviews, at least 5 say they would install it.
- 20 beta users, at least 8 still active after 2 weeks.
- If a paid Pro tier is added: 3% or more of active users convert.

## 12. Risks and mitigations

- Antivirus flags a process-closing tool: publish source, keep behaviour transparent, use only WM\_CLOSE by default, sign the binary later.
- Antigravity’s process and window model is unknown: discovery task in Phase 0, dry-run mode to test.
- Closing apps loses work: graceful close only, hard kill off by default.
- User locks themselves out: always-allowed list, cooldown instead of permanent lock, ending the session is always possible.
- Crowded market: differentiate on the slot model and developer focus, stay free or low priced, validate before investing.
- Brave API changes: keep the extension tiny and use standard Chromium APIs only.

## 13. Open decisions (defaults chosen so you can start)

1. Slot B holds terminal or Brave, one at a time (default, strict 2 apps). Add a Research profile (Editor + Brave) and a Coding profile (Editor + Terminal) by editing config if you want other combos.
2. The integrated VS Code terminal does not count as an app. Only standalone terminal windows do.
3. Max windows per app: 1 (default). Raise it for VS Code if you need two windows.
4. Unlisted apps are blocked during a session (default). Alternative: allow them and enforce only listed apps.
5. Cooldown: 10 minutes. Set it to 0 while testing.
6. SlotLock is a working name. Check trademark and domain before launch.
7. Pricing: free open-source core, optional paid Pro (stats export, schedules) later. Decide after validation.

## 14. Release criteria

- v0.1: extension only. Tab and window limits work for 3 days of normal use.
- v0.2: daemon enforces the Focus profile in dry-run, then live.
- v0.3: sessions, profiles, hotkeys, cooldown.
- v0.4: extension and daemon linked, profile switch updates the tab limit.
- v0.9: settings UI, stats, installer, auto start.
- v1.0: 14-day dogfood meets the metrics above, installer ready, README and landing page live.

## 15. After v1

- Lightweight RAM and process view (Task Manager style) inside the settings UI
- Elevated mode, Chrome and Edge support, per-profile website allowlist
- Weekly local report, class or team mode, macOS port
