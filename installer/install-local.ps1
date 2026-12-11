param(
    [switch]$Autostart,
    [switch]$Launch
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$daemonExe = Join-Path $repoRoot "daemon\target\release\slotlock.exe"
$uiExe = Join-Path $repoRoot "ui\src-tauri\target\release\slotlock-ui.exe"
$readme = Join-Path $repoRoot "README.md"

if (-not (Test-Path $daemonExe)) { throw "Missing $daemonExe. Run 'cargo build --release' in daemon/." }
if (-not (Test-Path $uiExe)) { throw "Missing $uiExe. Run 'cargo build --release' in ui/src-tauri/." }

$installDir = Join-Path $env:LOCALAPPDATA "Programs\SlotLock"
New-Item -ItemType Directory -Force -Path $installDir | Out-Null

# Stop running instances if updating in-place and wait until file locks release
$running = Get-Process slotlock, slotlock-ui -ErrorAction SilentlyContinue
if ($running) {
    $running | Stop-Process -Force -ErrorAction SilentlyContinue
    $running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 200
}

Copy-Item $daemonExe (Join-Path $installDir "slotlock.exe") -Force
Copy-Item $uiExe (Join-Path $installDir "slotlock-ui.exe") -Force
if (Test-Path $readme) {
    Copy-Item $readme (Join-Path $installDir "README.md") -Force
}

$startMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\SlotLock"
New-Item -ItemType Directory -Force -Path $startMenu | Out-Null

Remove-Item (Join-Path $startMenu "SlotLock Settings.lnk") -ErrorAction SilentlyContinue
Remove-Item (Join-Path $startMenu "SlotLock Daemon (Tray).lnk") -ErrorAction SilentlyContinue

$wsh = New-Object -ComObject WScript.Shell
$s1 = $wsh.CreateShortcut((Join-Path $startMenu "SlotLock.lnk"))
$s1.TargetPath = Join-Path $installDir "slotlock-ui.exe"
$s1.WorkingDirectory = $installDir
$s1.Save()

$s2 = $wsh.CreateShortcut((Join-Path $startMenu "SlotLock Tray.lnk"))
$s2.TargetPath = Join-Path $installDir "slotlock.exe"
$s2.Arguments = "--tray"
$s2.WorkingDirectory = $installDir
$s2.Save()

if ($Autostart) {
    $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    Set-ItemProperty -Path $runKey -Name "SlotLock" -Value "`"$(Join-Path $installDir 'slotlock.exe')`" --tray"
}

$nativeHostScript = Join-Path $repoRoot "extension\install-native-host.ps1"
if (Test-Path $nativeHostScript) {
    & $nativeHostScript -DaemonExePath (Join-Path $installDir "slotlock.exe")
}

Write-Output "Installed SlotLock to: $installDir"
Write-Output "Start Menu shortcuts created in: $startMenu"

if ($Launch) {
    Start-Process -FilePath (Join-Path $installDir "slotlock.exe") -ArgumentList "--tray"
    Write-Output "Launched slotlock.exe --tray"
}
