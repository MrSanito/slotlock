# SlotLock: Actionable Build Plan

Companion to the SlotLock PRD and the Extension PRD · Owner: Vishal · Updated: 29 Nov 2026

## How to use this plan

- Work top to bottom. Each phase ends with a milestone and a “done when” check. Do not start the next phase until it passes.
- Honest estimate at 2 to 3 hours a day: extension v0.1 in a weekend, daemon v0.3 in about 2 weeks, v1.0 in 4 to 5 weeks. A full-time week roughly halves that.
- Order matters: extension first (smallest, instant win), then daemon, then link them, then UI, then polish.
- Build the thing for yourself first. Product decisions come after 14 days of real use.

Phase map

- Phase 0: Prep and discovery (half a day)
- Phase 1: Extension v0.1 (1 to 2 days)
- Phase 2: Daemon core, v0.2 (about 1 week)
- Phase 3: Sessions, profiles, hotkeys, cooldown, v0.3 (about 4 days)
- Phase 4: Link daemon and extension, v0.4 (about 4 days)
- Phase 5: Settings UI (about 1 week)
- Phase 6: Stats
- Phase 7: Hardening, installer, v0.9
- Phase 8: 14-day dogfood, v1.0
- Phase 9: Validate and launch

## Phase 0: Prep and discovery (half a day)

- [ ] Create a GitHub repo called slotlock (private for now). Add a README with one line: what it enforces.
- [ ] Create folders: daemon/, extension/, ui/, installer/, docs/. Save the SlotLock PRD and Extension PRD into docs/.
- [ ] Install Rust with rustup and the Visual Studio Build Tools (Desktop development with C++). Check rustc --version and cargo --version.
- [ ] In VS Code install rust-analyzer and Even Better TOML.
- [ ] Discover real process names. Open VS Code, Antigravity, Windows Terminal, Brave and Spotify, then run this in PowerShell:

```powershell
Get-Process | Where-Object {$_.MainWindowTitle} | Select-Object Name, Id, Path, MainWindowTitle
```

- [ ] Write the exact exe names and paths into docs/process-names.md.
- [ ] Note behaviours: does Antigravity open helper or splash windows? Does Windows Terminal open a new process for a new window? Does Brave create extra windows on startup?
- [ ] Accept or change the 7 open decisions in PRD section 13.
- [ ] Pick your dogfood start date and put it in the README.

Done when: repo exists, toolchain compiles a hello world, process-names.md is filled.

## Phase 1: Extension v0.1 (1 to 2 days)

Full spec is in the Extension PRD. Build order:

- [ ] extension/manifest.json (Manifest V3, permissions: tabs, storage). Add a fixed key field so the extension ID never changes.
- [ ] extension/background.js with top-level listeners: tabs.onCreated, tabs.onAttached, windows.onCreated.
- [ ] Function enforceWindow(windowId): query tabs, if over max, close least recently used tabs (never the active tab, never the new tab).
- [ ] Function enforceWindows(): if more than 1 normal window exists, move tabs of the extra window into the first one, then close it.
- [ ] Ignore popup and devtools window types.
- [ ] Badge text on the icon showing used/max tabs.
- [ ] Options page: max tabs, max windows, overflow mode, notifications, enabled.
- [ ] Load unpacked at brave://extensions (Developer mode on). Test with the checklist in the Extension PRD.
- [ ] Use it for 3 normal days. Write down every annoyance.

Done when: the 4th tab never survives, a second window never survives, popups still work, and nothing breaks for 3 days.

Milestone: v0.1.

## Phase 2: Daemon core (about 1 week)

2.1 Project setup

- [ ] Run cargo new slotlock --bin inside daemon/.
- [ ] Add dependencies with cargo add: windows, serde (derive), serde\_json, directories.
- [ ] windows crate features to enable: Win32\_Foundation, Win32\_UI\_WindowsAndMessaging, Win32\_UI\_Accessibility, Win32\_UI\_Input\_KeyboardAndMouse, Win32\_System\_Threading, Win32\_Graphics\_Dwm, Win32\_System\_Registry. Confirm names in the crate docs.
- [ ] Add this release profile to Cargo.toml:

```toml
[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
```

- [ ] Build with cargo build --release and note the binary size. Target under 5 MB.

2.2 Config

- [ ] Define structs: Config, Session, Profile, Slot, Enforcement, Hotkeys (serde derive).
- [ ] Load %APPDATA%/SlotLock/config.json. If missing, write the default Focus profile from PRD section 9.
- [ ] Validate: no app appears in two slots, cooldown between 0 and 60, max\_windows at least 1.
- [ ] Unit test: parse the sample config, reject two invalid configs.

2.3 Window helpers (win.rs)

- [ ] is\_real\_window(hwnd): visible, top level (GetAncestor root equals itself), no owner, not WS\_EX\_TOOLWINDOW, not DWM-cloaked (DwmGetWindowAttribute with DWMWA\_CLOAKED), has a title.
- [ ] exe\_path(hwnd): GetWindowThreadProcessId, OpenProcess with limited query rights, QueryFullProcessImageNameW. Handle access denied (return None, treat as unknown).
- [ ] enumerate\_windows() returning a list of hwnd, exe\_name, exe\_path, title.
- [ ] CLI flag --list that prints all real windows. Compare against Task Manager. Fix filters until the list matches what you see on screen.

2.4 Event loop

- [ ] Install a WinEvent hook on the main thread and run a message loop. Sketch (check signatures against your windows crate version):

```rust
unsafe extern "system" fn on_event(
    _h: HWINEVENTHOOK, event: u32, hwnd: HWND,
    id_object: i32, _id_child: i32, _thread: u32, _time: u32,
) {
    if id_object == OBJID_WINDOW.0 {
        // only send the handle to a channel, do no real work here
        let _ = TX.get().unwrap().send((event, hwnd.0 as isize));
    }
}

fn main() {
    unsafe {
        SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
```

- [ ] Use std::sync::mpsc and a OnceLock for the sender. Spawn a worker thread that receives window handles, filters with is\_real\_window, then asks the decision engine.
- [ ] Print every new real window with its exe name. Open and close apps for 10 minutes and confirm nothing is missed or duplicated.

2.5 Decision engine (engine.rs, no Win32 calls)

- [ ] Types: App { name, path }, Live { windows\_by\_app }, Decision { Allow, Deny(Reason) }, Reason { NotInProfile, SlotTaken(slot, by), WindowLimit(max) }.
- [ ] Implement decide() with the 6 steps in PRD section 9.
- [ ] Write at least 12 unit tests: always-allowed app, free app, no session, editor into empty slot, second editor rejected, same editor second window rejected, terminal when Brave holds the slot, Brave when terminal holds the slot, unlisted app, case-insensitive exe names, slot freed after close, profile switch.

2.6 Enforcement

- [ ] On Deny: PostMessageW(hwnd, WM\_CLOSE). Wait grace\_ms. If the window still exists, notify only (hard kill stays off).
- [ ] Dry-run flag: log the decision, send nothing.
- [ ] Slot release logic: a slot frees only after 2 seconds with zero real windows for its app.
- [ ] Never act on windows owned by slotlock.exe or always\_allowed apps.

2.7 Notifications

- [ ] Show a toast or tray balloon: what was closed and why. Start with a tray balloon (simplest), upgrade to native toast later.
- [ ] Rate limit: at most one notification per second to avoid spam on bursts.

2.8 Tray and session toggle

- [ ] Add a tray icon (tray-icon crate) with menu: Start session, End session, Profile (submenu), Open config, Quit.
- [ ] Integrate the tray menu events into the same message loop thread.
- [ ] Session state in memory for now: Idle or Active.

2.9 Logging

- [ ] Log to %APPDATA%/SlotLock/slotlock.log with timestamp, event, app name, decision. Rotate at 1 MB.
- [ ] No window titles and no URLs in the log.

2.10 Benchmark

- [ ] Run for 1 hour with normal work. Measure with PowerShell:

```powershell
Get-Process slotlock | Select-Object Name, WorkingSet64, PrivateMemorySize64, CPU
```

- [ ] Target: private memory at most 10 MB, CPU close to 0. If higher, find the cause (allocations in the callback, unbounded channel, log buffering).

Done when: with the Focus profile, VS Code opens, Antigravity is rejected, a second VS Code window is rejected, Brave then terminal behaves as PRD flow 7, dry run works, memory under 10 MB for an hour.

Milestone: v0.2.

## Phase 3: Sessions, profiles, hotkeys, cooldown (about 4 days)

- [ ] Single instance: create a named mutex at start. If it exists, exit quietly.
- [ ] Session state machine: Idle, Active, EndingCountdown(until). Persist to %APPDATA%/SlotLock/session.json on every change. On start, resume Active only if the file says so and it is recent; otherwise start Idle.
- [ ] Global hotkeys with RegisterHotKey in the main loop. Handle WM\_HOTKEY: toggle session (Ctrl+Alt+F), next profile (Ctrl+Alt+P). Show a clear tray message if registration fails because another app owns the key.
- [ ] Profile switching: change the active profile, enumerate all real windows immediately, and apply decisions to anything that now breaks the rules (with the grace delay).
- [ ] Add a second profile in config: Research (Editor plus Brave, max\_tabs 3) and a third: Coding (Editor plus Terminal). Test switching.
- [ ] Cooldown: while a session is Active, config changes and End session start a countdown instead of applying. Show remaining time in the tray tooltip. Add Cancel countdown to the tray menu.
- [ ] Config hot reload: watch config.json modified time every few seconds only while the tray menu is open or via an explicit Reload menu item (avoid a constant watcher).
- [ ] Auto start: tray toggle that writes or removes the HKCU Run value for slotlock.exe --tray. Reboot test.
- [ ] Edge pass: restart an app quickly (slot should not be stolen), start session with 5 apps already open (each extra app gets closed one by one with grace, in a sensible order: oldest first).

Done when: you can run a full day (start session, switch profile, wait out an end-session countdown, reboot, resume) without opening the config file.

Milestone: v0.3.

## Phase 4: Link daemon and extension (about 4 days)

- [ ] Protocol (JSON, one message per line over the pipe, length-prefixed over native messaging): hello, get\_state, state { session\_active, profile\_id, max\_tabs, max\_windows }, event { type: tab\_closed or window\_closed }.
- [ ] Daemon: named pipe server (\\\\.\\pipe\\slotlock) that serves state and receives events. Keep one thread, blocking reads.
- [ ] Native host mode: slotlock.exe --native-host reads 4-byte length-prefixed JSON from stdin, forwards to the pipe, writes replies to stdout.
- [ ] Native host manifest file (name com.slotlock.host, path to slotlock.exe, type stdio, allowed\_origins with your extension ID).
- [ ] Register it in the registry for Brave: HKCU\\Software\\BraveSoftware\\Brave-Browser\\NativeMessagingHosts\\com.slotlock.host with the default value set to the manifest path.
- [ ] Extension: add nativeMessaging permission, connectNative on startup, apply limits from state, fall back to saved options when disconnected.
- [ ] Daemon: when the extension is connected, wait 1.5 seconds before closing an extra Brave window so the extension can merge its tabs first. If it did not, close it.
- [ ] Test: change profile from the tray, check the extension badge changes max tabs. Disconnect (kill the daemon): the extension keeps working with saved limits.

Done when: profile switch changes the tab limit within 1 second and nothing breaks if either side is killed.

Milestone: v0.4.

## Phase 5: Settings UI (about 1 week)

- [ ] Create the Tauri app in ui/ (React plus Tailwind, your usual stack).
- [ ] Daemon pipe commands: get\_config, set\_config (daemon validates, applies, respects cooldown), list\_running\_apps, get\_stats.
- [ ] Screens: Dashboard (session on/off, active profile, countdown), Profiles (slots, allowed apps, max windows, max tabs), Apps picker (choose from running apps, shows exe name and icon), Free apps and always allowed, Settings (cooldown, hotkeys, autostart, hard kill, dry run), Stats.
- [ ] Tray item Open settings launches slotlock-ui.exe. The UI exits fully when the window closes.
- [ ] Measure: UI open memory is allowed to be higher (about 40 to 80 MB). UI closed must add nothing.
- [ ] Optional: a small Task Manager style RAM view of running apps in the UI.

Done when: you never need to edit JSON by hand again.

Milestone: v0.9a.

## Phase 6: Stats

- [ ] Append events to %APPDATA%/SlotLock/events.jsonl: session\_start, session\_end, block (app, reason), early\_exit\_started, early\_exit\_cancelled.
- [ ] Aggregate on read only (no background work). Keep 90 days, delete older lines at startup.
- [ ] UI: focus minutes per day, blocks per day, top blocked apps, early exits count. Use recharts.
- [ ] Optional: CSV export.

Done when: after a week you can see a real chart of your focus time.

## Phase 7: Hardening, installer, v0.9

- [ ] Run the full test matrix below. Fix every failure.
- [ ] Panic hook: write the panic to the log, and make sure the next start does not trap you in a session.
- [ ] Installer with Inno Setup: per-user install to %LOCALAPPDATA%/Programs/SlotLock (no admin), copy slotlock.exe, slotlock-ui.exe and the extension folder, write the Run key, write the native messaging manifest and registry key, add a Start menu shortcut, and remove everything on uninstall.
- [ ] Windows SmartScreen and antivirus check: scan the installer with Defender, note any warnings. Research code signing (SignPath for open source, or Azure Trusted Signing) and decide after v1.
- [ ] README with an install guide, a GIF of the flow, the process-name caveats and the limitations (admin apps).
- [ ] Tag the build v0.9 on GitHub.

Done when: a clean Windows machine or fresh user account installs it and the Focus profile works in 5 minutes.

## Test matrix

Run each in the real Focus profile with a session active.

- Open VS Code: allowed.
- Open Antigravity while VS Code is open: closed, toast says Slot A is used by VS Code.
- Open a second VS Code window: closed.
- Close VS Code, open Antigravity: allowed.
- Open Windows Terminal: allowed in Slot B.
- Open Brave while terminal holds Slot B: closed.
- Close terminal, open Brave: allowed.
- Open 4 tabs in Brave: oldest closes, badge shows 3/3.
- Open a second Brave window (Ctrl+N): merged and closed.
- Drag a tab out of Brave: merged back.
- Open a login popup (GitHub OAuth) in Brave: works.
- Open Notepad: closed.
- Open Task Manager and Windows Settings: stay open.
- Open Spotify (free app): stays open.
- Run a terminal as administrator: documented limitation, not closed.
- Kill VS Code from Task Manager and relaunch within 2 seconds: slot is not stolen.
- Switch profile to Research mid-session: apps that break the new rules are closed after grace.
- Press End session: countdown starts, cancel works, completing it ends the session.
- Kill slotlock.exe, relaunch: state resumes or starts idle, never trapped.
- Reboot: tray appears, session state is correct.
- Dry-run on: nothing closes, log shows decisions.
- Leave it for 8 hours: memory under 10 MB.

## Phase 8: 14-day dogfood, v1.0

- [ ] Use SlotLock for all work for 14 days with cooldown at 10 minutes.
- [ ] Daily 2-minute log: focused hours, number of blocks, early exits, annoyances.
- [ ] Fix any false positive within a day (an app closed that should not have been). Add it to free or always-allowed defaults.
- [ ] Check metrics from PRD section 11. If they fail, fix before launching.
- [ ] Tag v1.0.

## Phase 9: Validate and launch

- [ ] Talk to 10 developers (your own dev communities, Discord groups, Reddit such as r/developersIndia). Show a 60-second demo. Ask: would you install this, what would you change, would you pay.
- [ ] Landing page: one headline, demo GIF, download button, GitHub link. Use your usual Next.js stack.
- [ ] Publish the extension on the Chrome Web Store (works for Brave).
- [ ] Post the GitHub release and launch posts (LinkedIn, X, Reddit, Show HN).
- [ ] Collect 20 beta users and check retention after 2 weeks.
- [ ] Decide: stay free open source (good for your portfolio and job search), or add a paid Pro tier. Use the interview and retention numbers, not hope.

## Ground rules while building

- One small commit per task. Tag each milestone.
- Never merge a change that makes the daemon poll in a loop.
- If a decision blocks you for more than 15 minutes, pick the PRD default and move on.
- Keep the daemon dependency list short. Every crate costs binary size and sometimes RAM.
