# What NVDA says aloud while Ferret is used with the keyboard, read from its own log.
# windows-desktop.ps1 looks at what is told to a screen reader; this one, at what one says.
#
#   powershell -ExecutionPolicy Bypass -File scripts\platform\windows-nvda.ps1 <ferret-rs.exe> <folder for the log>
#
# It needs NVDA installed, and takes the keyboard: not on a computer in use.
param([string]$Ferret, [string]$Logs)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Desk {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint what, UIntPtr extra);
    [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint key, uint what);
}
'@

$nvda = @("$env:ProgramFiles\NVDA\nvda.exe", "${env:ProgramFiles(x86)}\NVDA\nvda.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $nvda) { Write-Host 'NVDA is not installed'; exit 1 }

$Logs = (New-Item -ItemType Directory -Force $Logs).FullName
$log = "$Logs\nvda.log"
$work = Join-Path ([IO.Path]::GetTempPath()) "ferret-nvda-$PID"
New-Item -ItemType Directory -Force "$work\ferret-portable-data", "$work\files\folder", "$work\nvda" | Out-Null
foreach ($n in 'alpha.txt', 'beta.txt') { Set-Content "$work\files\$n" $n }
Copy-Item $Ferret "$work\ferret-rs.exe"
Set-Content "$work\ferret-portable-data\settings.toml" 'welcomed = true'
# Without a voice, that these computers have no sound, and without its first questions.
@'
[general]
    showWelcomeDialogAtStartup = False
[speech]
    synth = silence
[update]
    autoCheck = False
    askedAllowUsageStats = True
'@ | Set-Content -Encoding ascii "$work\nvda\nvda.ini"

function Press($key, [switch]$Ctrl) {
    $far = if ($key -in 0x25..0x28) { 1 } else { 0 }
    $place = [byte][Desk]::MapVirtualKey($key, 0)
    if ($Ctrl) { [Desk]::keybd_event(0x11, 0x1D, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40 }
    [Desk]::keybd_event($key, $place, $far, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40
    [Desk]::keybd_event($key, $place, ($far -bor 2), [UIntPtr]::Zero); Start-Sleep -Milliseconds 40
    if ($Ctrl) { [Desk]::keybd_event(0x11, 0x1D, 2, [UIntPtr]::Zero) }
}
# What was said, and not the rest of the log.
function Said {
    $lines = Get-Content $log -Encoding UTF8 -ErrorAction SilentlyContinue
    ($lines | Where-Object { $_ -like 'Speaking *' }) -join "`n"
}
$bad = @()
# Looked for once NVDA has gone: it writes its log when it likes.
$expected = 'alpha.txt', 'beta.txt', 'New Folder', 'Search settings'
$program = $null
try {
    # The installation may have left one running, with other settings.
    Start-Process $nvda '-q' -Wait
    Start-Process $nvda "-m -c `"$work\nvda`" -f `"$log`" --log-level=12"
    Start-Sleep -Seconds 15
    $program = Start-Process "$work\ferret-rs.exe" "$work\files" -PassThru
    $its = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ProcessIdProperty), $program.Id
    $file = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), 'File'
    $window = $null
    $end = (Get-Date).AddSeconds(60)
    while (-not $window -and (Get-Date) -lt $end) {
        foreach ($w in [Windows.Automation.AutomationElement]::RootElement.FindAll('Children', $its)) {
            try { if ($w.FindFirst('Descendants', $file)) { $window = $w } } catch {}
        }
        Start-Sleep -Milliseconds 200
    }
    if (-not $window) { throw 'the window of Ferret did not come' }
    [void][Desk]::SetForegroundWindow([IntPtr]$window.Current.NativeWindowHandle)
    Start-Sleep -Seconds 3

    Press 0x28; Start-Sleep -Seconds 1
    Press 0x28; Start-Sleep -Seconds 1
    Press 0x28; Start-Sleep -Seconds 1
    Press 0x4B -Ctrl; Start-Sleep -Seconds 1
    foreach ($c in 'NEW FOL'.ToCharArray()) { Press ([byte]$c) }
    Start-Sleep -Seconds 3
    Press 0x1B; Start-Sleep -Seconds 1
    Press 0xBC -Ctrl
    Start-Sleep -Seconds 5
} catch {
    Write-Host "FAILED  $_"
    $bad += "$_"
} finally {
    Start-Process $nvda '-q' -Wait
    if ($program -and -not $program.HasExited) { $program.Kill(); $program.WaitForExit() }
    Start-Sleep -Seconds 2
    $said = Said
    foreach ($what in $expected) {
        if ($said -like "*$what*") { Write-Host "ok      said $what" }
        else { Write-Host "FAILED  never said $what"; $bad += $what }
    }
    Write-Host $said
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
if ($bad) { exit 1 }
