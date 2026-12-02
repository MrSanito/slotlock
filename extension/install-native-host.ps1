param(
    [string]$DaemonExePath = (Join-Path $env:LOCALAPPDATA "Programs\SlotLock\slotlock.exe")
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $DaemonExePath)) {
    throw "SlotLock daemon not found at $DaemonExePath. Run installer/install-local.ps1 first."
}

$installDir = Split-Path -Parent $DaemonExePath
New-Item -ItemType Directory -Force -Path $installDir | Out-Null
$manifestPath = Join-Path $installDir "com.slotlock.daemon.json"

$manifestObj = [ordered]@{
    name            = "com.slotlock.daemon"
    description     = "SlotLock desktop focus daemon native messaging bridge"
    path            = $DaemonExePath
    type            = "stdio"
    allowed_origins = @(
        "chrome-extension://cnebfidfcifojoklkcfikhdpdenefchl/"
    )
}

$json = $manifestObj | ConvertTo-Json -Depth 4
[System.IO.File]::WriteAllText($manifestPath, "$json`n", (New-Object System.Text.UTF8Encoding($false)))

foreach ($regBase in @(
    "HKCU:\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.slotlock.daemon",
    "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.slotlock.daemon",
    "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.slotlock.daemon"
)) {
    New-Item -Path $regBase -Force | Out-Null
    Set-Item -Path $regBase -Value $manifestPath
}

Write-Output "Registered Native Messaging host: $manifestPath"
