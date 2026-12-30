# All the checks of Windows, in a machine just installed (Windows 10 and 11). It is started by
# windows-client.bat with everything it needs next to it, and leaves what it finds in the folder
# shared with the computer outside, with `done.txt` at the end.
$ErrorActionPreference = 'Continue'
$here = $PSScriptRoot
$share = '\\host.lan\Data'
$out = 'C:\ferret-checks'
New-Item -ItemType Directory -Force $out | Out-Null
function Say([string] $Text) {
  $line = "$([DateTime]::Now.ToString('HH:mm:ss')) $Text"
  Write-Host $line
  Add-Content "$out\progress.txt" $line
  Copy-Item "$out\progress.txt" $share -Force -ErrorAction SilentlyContinue
}
$ok = $true
try {
  $os = Get-CimInstance Win32_OperatingSystem
  Say "$($os.Caption) $($os.Version)"
  # The first minutes of a new computer: the desktop, its windows of welcome and its updates.
  Start-Sleep 120
  Get-Process msedge, OneDrive, OneDriveSetup, WWAHost -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Set-MpPreference -DisableRealtimeMonitoring $true -ErrorAction SilentlyContinue
  powercfg /change monitor-timeout-ac 0
  # As it comes, without a driver: Ferret goes to Direct3D by itself.
  Say 'desktop: names, keyboard, clipboard and dragging'
  Expand-Archive "$here\ferret.zip" "$out\zip" -Force
  $log = "$out\desktop.txt"
  & powershell -Sta -ExecutionPolicy Bypass -File "$here\windows-desktop.ps1" "$out\zip\ferret-rs.exe" "$out\desktop" *> $log
  $code = $LASTEXITCODE
  Get-Content $log | Where-Object { $_ -match '^(ok|FAILED)' } | ForEach-Object { Say "  $_" }
  Say "desktop: exit $code"
  if ($code) { $ok = $false }

  # FFmpeg and Python, for the checks of the previews. Not before: Python brings the library of
  # Visual C++, and Ferret has to open without it.
  $env:PATH = "$here\ffmpeg;$here\python;$env:PATH"
  $env:GALLIUM_DRIVER = 'llvmpipe'
  Say 'installers, .zip, icon, folders and uninstalling'
  $log = "$out\installers.txt"
  & "$here\pwsh\pwsh.exe" -NoProfile -ExecutionPolicy Bypass -File "$here\windows-installers.ps1" `
    -Msi "$here\ferret.msi" -Setup "$here\ferret-setup.exe" -Zip "$here\ferret.zip" -Out "$out\installers" -GlDir "$here\mesa" *> $log
  $code = $LASTEXITCODE
  Get-Content $log | Where-Object { $_ -match '^\[(PASS|FAIL|WARN)\]' } | ForEach-Object { Say "  $_" }
  Say "installers: exit $code"
  if ($code) { $ok = $false }
} catch {
  Say "stopped: $_"
  $ok = $false
}
Remove-Item -Recurse -Force "$out\zip" -ErrorAction SilentlyContinue
Copy-Item -Recurse -Force "$out\*" $share
Set-Content "$share\done.txt" $(if ($ok) { 'ok' } else { 'failed' })
