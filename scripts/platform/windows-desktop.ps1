# Ferret in the desktop of Windows, with a real mouse and keyboard: what a screen reader finds
# (UI Automation is what Narrator and NVDA read), and files that go to and come from another
# program, by dragging and with the clipboard.
#
#   powershell -Sta -File scripts\platform\windows-desktop.ps1 <ferret-rs.exe> <folder for the pictures>
#
# It moves the pointer and takes the clipboard: not on a computer in use.
param([string]$Ferret, [string]$Logs, [string]$Give)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes

if ($Give) {
    # The other program: its upper half gives a file, and the lower one says what falls on it.
    $form = New-Object Windows.Forms.Form
    $form.Text = 'Peer'
    $form.StartPosition = 'Manual'
    $form.TopMost = $true
    $area = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $form.Bounds = New-Object Drawing.Rectangle ($area.Right - 300), 0, 300, ($area.Height)
    $source = New-Object Windows.Forms.Label
    $source.Text = 'Drag me'
    $source.Dock = 'Top'
    $source.Height = [int]($area.Height / 2)
    $source.BackColor = 'LightBlue'
    $source.Add_MouseDown({
        $data = New-Object Windows.Forms.DataObject
        $files = New-Object Collections.Specialized.StringCollection
        [void]$files.Add($Give)
        $data.SetFileDropList($files)
        [void]$source.DoDragDrop($data, 'Copy, Move')
    })
    $target = New-Object Windows.Forms.Label
    $target.Text = 'Drop here'
    $target.Dock = 'Fill'
    $target.AllowDrop = $true
    $target.Add_DragEnter({ $_.Effect = 'Copy' })
    $target.Add_DragDrop({
        $_.Data.GetData('FileDrop') | Set-Content "$Logs\dropped.txt"
    })
    $form.Controls.Add($target)
    $form.Controls.Add($source)
    [Windows.Forms.Application]::Run($form)
    exit
}

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Desk {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr window, int x, int y, int w, int h, bool paint);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint what, UIntPtr extra);
    [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint key, uint what);
    [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] public static extern IntPtr GetClipboardOwner();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
}
'@
[void][Desk]::SetProcessDPIAware()
$Logs = (New-Item -ItemType Directory -Force $Logs).FullName
$work = Join-Path ([IO.Path]::GetTempPath()) "ferret-desktop-$PID"
$files = "$work\files"
$outside = "$work\outside"
New-Item -ItemType Directory -Force "$work\ferret-portable-data", "$files\folder", $outside | Out-Null
foreach ($n in 'alpha.txt', 'beta.txt', 'gamma.txt') { Set-Content "$files\$n" $n }
foreach ($n in 'dragged.txt', 'copied.txt', 'cut.txt') { Set-Content "$outside\$n" $n }
# With its settings next to it, and not those of whoever runs this.
Copy-Item $Ferret "$work\ferret-rs.exe"
Set-Content "$work\ferret-portable-data\settings.toml" 'welcomed = true'

$bad = @()
function Until($what, $test, $seconds = 15) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $got = & $test
        if ($got) { return $got }
        Start-Sleep -Milliseconds 100
    }
    throw "never: $what"
}
function Shot($name) {
    $all = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object Drawing.Bitmap $all.Width, $all.Height
    $paint = [Drawing.Graphics]::FromImage($picture)
    $paint.CopyFromScreen($all.Location, [Drawing.Point]::Empty, $all.Size)
    $picture.Save("$Logs\$name.png")
    $paint.Dispose(); $picture.Dispose()
}
function Tried($what, $do) {
    try {
        & $do
        Write-Host "ok      $what"
    } catch {
        Write-Host "FAILED  ${what}: $_"
        $script:bad += $what
    }
    try { Shot ($what -replace ' ', '-') } catch { Write-Host "no picture: $_" }
}
function Named($name) {
    $is = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), $name
    $window.FindFirst('Descendants', $is)
}
function Titled($name) {
    $is = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), $name
    [Windows.Automation.AutomationElement]::RootElement.FindFirst('Children', $is)
}
function Middle($name) {
    # The leftmost one: the previewer says the name of the file too, and shows its text.
    $is = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), $name
    $r = Until "$name on the screen" {
        $window.FindAll('Descendants', $is) | ForEach-Object { $_.Current.BoundingRectangle } |
            Where-Object { $_.Width -gt 0 } | Sort-Object X | Select-Object -First 1
    }
    # Over the name: further to the right it is a box that is drawn.
    [pscustomobject]@{ X = [int]($r.X + 50); Y = [int]($r.Y + $r.Height / 2) }
}
function Button($down) { [Desk]::mouse_event($(if ($down) { 2 } else { 4 }), 0, 0, 0, [UIntPtr]::Zero) }
function Click($at) {
    [void][Desk]::SetCursorPos($at.X, $at.Y); Start-Sleep -Milliseconds 80
    Button $true; Start-Sleep -Milliseconds 40; Button $false; Start-Sleep -Milliseconds 200
}
function Drag($from, $to) {
    [void][Desk]::SetCursorPos($from.X, $from.Y); Start-Sleep -Milliseconds 100
    Button $true; Start-Sleep -Milliseconds 150
    foreach ($i in 1..30) {
        $x = [int]($from.X + ($to.X - $from.X) * $i / 30)
        $y = [int]($from.Y + ($to.Y - $from.Y) * $i / 30)
        [void][Desk]::SetCursorPos($x, $y)
        # One that is not where it was: SetCursorPos alone does not always count as moving.
        [Desk]::mouse_event(1, 0, 0, 0, [UIntPtr]::Zero)
        # Still over where it begins, as a hand does: these machines draw slowly, and all of it
        # could be over before the window sees that something is dragged.
        Start-Sleep -Milliseconds $(if ($i -eq 3) { 600 } else { 25 })
    }
    Start-Sleep -Milliseconds 400; Button $false; Start-Sleep -Milliseconds 300
}
# Keys as a keyboard sends them, each with the place it has on it. SendKeys on Windows 10 gives
# all of them the place of Escape, and then Ctrl also arrives as an Escape.
function Press($key, [switch]$Ctrl) {
    $far = if ($key -in 0x25..0x28) { 1 } else { 0 }
    $place = [byte][Desk]::MapVirtualKey($key, 0)
    if ($Ctrl) { [Desk]::keybd_event(0x11, 0x1D, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40 }
    [Desk]::keybd_event($key, $place, $far, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40
    [Desk]::keybd_event($key, $place, ($far -bor 2), [UIntPtr]::Zero); Start-Sleep -Milliseconds 40
    if ($Ctrl) { [Desk]::keybd_event(0x11, 0x1D, 2, [UIntPtr]::Zero) }
}
function Key($key) { Press $key; Start-Sleep -Milliseconds 250 }
function Ctrl($key) { Press $key -Ctrl; Start-Sleep -Milliseconds 250 }
# Only letters and spaces, that have the number of their capital.
function Write-Keys($text) { foreach ($c in $text.ToUpperInvariant().ToCharArray()) { Press ([byte]$c) }; Start-Sleep -Milliseconds 250 }
function OnClipboard($when) {
    $process = [uint32]0
    [void][Desk]::GetWindowThreadProcessId([Desk]::GetClipboardOwner(), [ref]$process)
    $who = if ($process) { (Get-Process -Id $process -ErrorAction SilentlyContinue).ProcessName } else { 'no window' }
    $data = [Windows.Forms.Clipboard]::GetDataObject()
    $what = if ($data) { $data.GetFormats() -join ', ' }
    Write-Host "clipboard $when, number $([Desk]::GetClipboardSequenceNumber()), of ${who}: $what; text '$([Windows.Forms.Clipboard]::GetText())'"
}
function Heard($name) {
    $script:on = ''
    try {
        [void](Until "the keyboard on $name" {
            # What has the keyboard can go while it is being read, and then it is looked at again.
            try {
                $now = [Windows.Automation.AutomationElement]::FocusedElement.Current
                $its, $help, $process = $now.Name, $now.HelpText, $now.ProcessId
            } catch { return $false }
            if (-not $process) { return $false }
            $script:on = "'$its' of $((Get-Process -Id $process -ErrorAction SilentlyContinue).ProcessName)"
            # The hint of a field is told as help.
            "$its $help" -like "*$name*"
        })
    } catch { throw "$_; it was on $script:on" }
}

$program = $null; $peer = $null
try {
    $env:RUST_LOG = 'warn,ferret_app::dnd=debug,ferret_app::app::lifecycle=debug'
    $program = Start-Process "$work\ferret-rs.exe" $files -PassThru -RedirectStandardError "$Logs\ferret.log"
    # Not the first one it has: while it starts there is another, to try the graphics card.
    $its = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ProcessIdProperty), $program.Id
    $window = Until 'the window, and something in it' {
        foreach ($window in [Windows.Automation.AutomationElement]::RootElement.FindAll('Children', $its)) {
            try { if (Named 'File') { return $window } } catch { Write-Host "a window that goes: $_" }
        }
    } 60
    $handle = [IntPtr]$window.Current.NativeWindowHandle
    $area = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    [void][Desk]::MoveWindow($handle, 0, 0, $area.Width - 304, $area.Height, $true)
    [void][Desk]::SetForegroundWindow($handle)
    Start-Sleep -Seconds 1
    Shot 'start'

    [void](Until 'the files' { Named 'alpha.txt' })
    Tried 'names' {
        $can = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::IsKeyboardFocusableProperty), $true
        $all = $window.FindAll('Descendants', $can)
        $without = @($all | Where-Object { -not ($_.Current.Name + $_.Current.HelpText) -and $_.Current.ControlType.ProgrammaticName -ne 'ControlType.ScrollBar' -and
            # The bar of the window has its own way.
            $_.Current.BoundingRectangle.Top -gt 4 })
        foreach ($w in $without) { Write-Host "no name: $($w.Current.ControlType.ProgrammaticName) at $($w.Current.BoundingRectangle)" }
        if ($all.Count -lt 20) { throw "only $($all.Count) things are told" }
        if ($without.Count) { throw "$($without.Count) without a name" }
    }
    Tried 'keyboard' {
        Click (Middle 'folder'); Heard 'folder'
        Key 0x28; Heard 'alpha.txt'
        Key 0x28; Heard 'beta.txt'
        Ctrl 0x4B; Shot 'palette'; Write-Keys 'new fol'; Heard 'New Folder'
        Key 0x1B; Heard 'beta.txt'
        Ctrl 0xBC; Heard 'Search settings'
        Key 0x1B; Heard 'beta.txt'
    }
    Tried 'copied out' {
        Click (Middle 'beta.txt')
        OnClipboard 'before'
        Ctrl 0x43
        $script:seen = 0
        $got = Until 'files on the clipboard' {
            # Each change is told: something else may be put over the files.
            $number = [Desk]::GetClipboardSequenceNumber()
            if ($number -ne $script:seen) { $script:seen = $number; OnClipboard 'now' }
            [Windows.Forms.Clipboard]::GetFileDropList()
        }
        # The folder may be told with its short name.
        if ("$got" -notlike '?:\*\files\beta.txt' -or -not (Test-Path "$got")) { throw "it has $got" }
    }
    foreach ($way in 'copied', 'cut') {
        Tried "$way in" {
            $data = New-Object Windows.Forms.DataObject
            $list = New-Object Collections.Specialized.StringCollection
            [void]$list.Add("$outside\$way.txt")
            $data.SetFileDropList($list)
            $effect = if ($way -eq 'cut') { 2 } else { 5 }
            $data.SetData('Preferred DropEffect', (New-Object IO.MemoryStream (, [BitConverter]::GetBytes([int]$effect))))
            [Windows.Forms.Clipboard]::SetDataObject($data, $true)
            Click (Middle 'gamma.txt'); Ctrl 0x56
            [void](Until "$way.txt here" { Test-Path "$files\$way.txt" })
            Start-Sleep -Milliseconds 400
            if ((Test-Path "$outside\$way.txt") -ne ($way -eq 'copied')) { throw 'what is left outside is not right' }
        }
    }
    $self = $MyInvocation.MyCommand.Path
    function Peer {
        if ($script:peer -and -not $script:peer.HasExited) { $script:peer.Kill(); $script:peer.WaitForExit() }
        [void](Until 'no other window' { -not (Titled 'Peer') })
        $script:peer = Start-Process powershell "-Sta -ExecutionPolicy Bypass -File `"$self`" -Logs `"$Logs`" -Give `"$outside\dragged.txt`"" -NoNewWindow -PassThru
        [void](Until 'the other window' { Titled 'Peer' } 30)
        Start-Sleep -Seconds 1
    }
    $x = $area.Right - 150
    # The window of the last copy is in front of the files until it goes by itself, and what is
    # pressed on it moves it.
    [void](Until 'the copies to go' { -not ((Named 'Transfer complete') -or (Named 'Moving 1 item') -or (Named 'Copying 1 item')) })
    # Again and again: the button is let go over the other program, and the window has to know it.
    foreach ($n in 1..6) {
        Tried "dragged out $n" {
            # Every other time the other program has just been opened, over the one in use.
            if ($n % 2) { Peer; if ($n -gt 1) { Click (Middle 'gamma.txt') } }
            Remove-Item "$Logs\dropped.txt" -ErrorAction SilentlyContinue
            Drag (Middle 'alpha.txt') ([pscustomobject]@{ X = $x; Y = [int]($area.Height * 0.75) })
            $got = Until 'a file on the other window' { if (Test-Path "$Logs\dropped.txt") { Get-Content "$Logs\dropped.txt" } } 5
            if ((Split-Path $got -Leaf) -ne 'alpha.txt') { throw "it got $got" }
        }
    }
    Tried 'dragged in' {
        Drag ([pscustomobject]@{ X = $x; Y = [int]($area.Height * 0.25) }) (Middle 'folder')
        [void](Until 'the file in the folder' { Test-Path "$files\folder\dragged.txt" })
    }

    # The menu of other programs, with the mouse: one entry is added to the menu of Windows.
    $key = 'Software\Classes\*\shell\FerretTry'
    Tried 'menu of other programs' {
        $entry = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($key)
        $entry.SetValue('', 'Tried by &Ferret')
        $entry.CreateSubKey('command').SetValue('', "cmd.exe /c copy `"%1`" `"$work\tried.txt`"")
        # The window of the copy that the last drag made is in front of the files for a while.
        [void](Until 'the copies to go' { -not ((Named 'Transfer complete') -or (Named 'Moving 1 item') -or (Named 'Copying 1 item')) })
        Start-Sleep -Seconds 1
        $at = Middle 'gamma.txt'
        [void][Desk]::SetCursorPos($at.X, $at.Y); Start-Sleep -Milliseconds 200
        [Desk]::mouse_event(8, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60
        [Desk]::mouse_event(16, 0, 0, 0, [UIntPtr]::Zero)
        function Over($name) {
            $r = Until "$name in the menu" {
                $found = Named $name
                if ($found -and $found.Current.BoundingRectangle.Width -gt 0) { $found.Current.BoundingRectangle }
            } 30
            [pscustomobject]@{ X = [int]($r.X + $r.Width / 2); Y = [int]($r.Y + $r.Height / 2) }
        }
        $other = Over 'Other Programs'
        Shot 'menu-open'
        [void][Desk]::SetCursorPos($other.X, $other.Y); [Desk]::mouse_event(1, 1, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 800
        $mine = Over 'Tried by Ferret'
        Shot 'menu-of-other-programs'
        Click $mine
        [void](Until 'what the entry does' { Test-Path "$work\tried.txt" })
    }
    [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($key, $false)

    # The icons of the system: not those of Ferret.
    Tried 'icons of the system' {
        function Icons {
            $picture = @{}
            foreach ($name in 'folder', 'alpha.txt') {
                $at = Middle $name
                $bits = New-Object Drawing.Bitmap 30, 16
                $paint = [Drawing.Graphics]::FromImage($bits)
                # Left of the name, where the icon is.
                $paint.CopyFromScreen($at.X - 50, $at.Y - 8, 0, 0, $bits.Size)
                $picture[$name] = (0..29 | ForEach-Object { $x = $_; 0..15 | ForEach-Object { $bits.GetPixel($x, $_).ToArgb() } }) -join ','
                $paint.Dispose(); $bits.Dispose()
            }
            $picture
        }
        Key 0x1B
        Click (Middle 'beta.txt')
        $ours = Icons
        $script:program.Kill(); $script:program.WaitForExit()
        Set-Content "$work\ferret-portable-data\settings.toml" "welcomed = true`nicon_set = `"system`""
        $script:program = Start-Process "$work\ferret-rs.exe" $files -PassThru
        $its = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ProcessIdProperty), $script:program.Id
        $script:window = Until 'the window again' {
            foreach ($w in [Windows.Automation.AutomationElement]::RootElement.FindAll('Children', $its)) {
                $window = $w
                try { if (Named 'File') { return $w } } catch {}
            }
        } 60
        [void][Desk]::MoveWindow([IntPtr]$script:window.Current.NativeWindowHandle, 0, 0, $area.Width - 304, $area.Height, $true)
        [void][Desk]::SetForegroundWindow([IntPtr]$script:window.Current.NativeWindowHandle)
        $window = $script:window
        Start-Sleep -Seconds 4
        Click (Middle 'beta.txt')
        $theirs = Icons
        foreach ($name in 'folder', 'alpha.txt') {
            if ($ours[$name] -eq $theirs[$name]) { throw "the icon of $name did not change" }
        }
    }
} catch {
    Write-Host "FAILED  $_"
    $bad += "$_"
    try { Shot 'failed' } catch { Write-Host "no picture: $_" }
} finally {
    if (Test-Path "$Logs\ferret.log") { Get-Content "$Logs\ferret.log" | ForEach-Object { Write-Host "ferret: $_" } }
    foreach ($p in $peer, $program) { if ($p -and -not $p.HasExited) { $p.Kill(); $p.WaitForExit() } }
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
if ($bad) { exit 1 }
