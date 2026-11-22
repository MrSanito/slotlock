# SlotLock Process Name Discovery

Discovered on Vishal's Windows 11 x64 machine (2026-11-29).

## Verified Executables

| Role | Process Name | Discovered Path | Notes |
|---|---|---|---|
| Editor (Antigravity) | `Antigravity IDE.exe` | `C:\Users\vishal\AppData\Local\Programs\Antigravity IDE\Antigravity IDE.exe` | Multi-process Chromium/Electron model (12+ processes observed). Note: real exe is `Antigravity IDE.exe`, not `antigravity.exe`. CLI helper `agy.exe` exists separately at `C:\Users\vishal\.gemini\bin\agy.exe`. |
| Editor (VS Code) | `Code.exe` | `C:\Users\vishal\AppData\Local\Programs\Microsoft VS Code\Code.exe` | Multi-process Chromium/Electron model. Count by top-level HWND, never by PID. |
| Terminal | `WindowsTerminal.exe` | `C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.25.3131.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe` | `wt.exe` is the activation shim; the actual window host process is `WindowsTerminal.exe`. Tabs inside a window share the window HWND. |
| Browser | `brave.exe` | `C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe` | Multi-process (25+ processes observed). Background crash/update helpers (`BraveCrashHandler.exe`, `BraveCrashHandler64.exe`, `BraveUpdate.exe`) have no visible top-level windows. |
| File Explorer | `Explorer.EXE` | `C:\WINDOWS\Explorer.EXE` | Mixed-case extension (`Explorer.EXE`) — exe name matching must be ASCII case-insensitive. |
| Task Manager | `Taskmgr.exe` | `C:\WINDOWS\System32\Taskmgr.exe` | Always allowed (system safety escape hatch). |
| Windows Settings | `SystemSettings.exe` | `C:\WINDOWS\ImmersiveControlPanel\SystemSettings.exe` | UWP app hosted inside `ApplicationFrameHost.exe`. |
| Calculator | `CalculatorApp.exe` | `C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_11.2607.0.0_x64__8wekyb3d8bbwe\CalculatorApp.exe` | UWP app hosted inside `ApplicationFrameHost.exe`. |

## Critical Window Enumeration Notes

1. **Case-insensitive exe comparison**: Windows reports mixed-case names such as `Explorer.EXE` and `Antigravity IDE.exe`. Compare executable names case-insensitively.
2. **UWP (`ApplicationFrameHost.exe`) resolution**: Top-level UWP windows (`SystemSettings.exe`, `CalculatorApp.exe`) are owned by `ApplicationFrameHost.exe`. When `GetWindowThreadProcessId` returns `ApplicationFrameHost.exe`, inspect child windows (`Windows.UI.Core.CoreWindow`) to resolve the true hosted process name.
3. **Overlay & background shell hosts**: Processes like `SearchHost.exe`, `StartMenuExperienceHost.exe`, `TextInputHost.exe`, `ShellHost.exe`, `AppActions.exe`, and `PowerToys*.exe` / `Raycast.exe` may exist in user session. `is_real_window` filters cloaked (`DWMWA_CLOAKED`), tool (`WS_EX_TOOLWINDOW`), owned, invisible, and untitled helper windows; launcher overlays can also be added to `free_apps` if desired.
4. **Window class caution**: Chromium/Electron apps (`Code.exe`, `Antigravity IDE.exe`, `brave.exe`) share `Chrome_WidgetWin_1`, so identification always uses full exe path/name, never window class.
