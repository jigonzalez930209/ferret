# What a Windows user sees after installing Ferret: a Start menu entry, an entry in
# Settings > Apps (Add/Remove Programs), a window that moves when its title bar is dragged,
# and post-install E2E checks (no console flashes on video/FFmpeg or Markdown plugins,
# Copy Path clipboard, Recycle Bin opening inside Ferret, and Software Update dialog).
# Checks the MSI and the NSIS setup.exe one after the other.
#
# There is no .msi for ARM64: WiX 3 cannot make it.
# Usage: windows-installers.ps1 [-Msi <path>] -Setup <path> -Out <dir> [-GlDir <dir>]
param(
  [string] $Msi = '',
  [Parameter(Mandatory)] [string] $Setup,
  [Parameter(Mandatory)] [string] $Out,
  # The portable one, to check it too.
  [string] $Zip = '',
  # Software OpenGL DLLs (Mesa) copied next to the exe on a runner without a GPU.
  [string] $GlDir = ''
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
try { Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes -ErrorAction SilentlyContinue } catch {}
Add-Type @"
using System; using System.Collections.Generic; using System.Text; using System.Runtime.InteropServices;
public static class W {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool r);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(int f, int dx, int dy, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, int f, IntPtr e);
  [DllImport("user32.dll", EntryPoint="GetClassLongPtrW")] public static extern IntPtr GetClassLongPtr(IntPtr h, int i);
  [DllImport("shell32.dll", CharSet=CharSet.Unicode)] public static extern uint ExtractIconEx(string f, int i, IntPtr a, IntPtr b, uint n);
  public static IntPtr Find(int pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      int p; GetWindowThreadProcessId(h, out p);
      var sb = new StringBuilder(256); GetWindowText(h, sb, 256);
      if (p == pid && IsWindowVisible(h) && sb.ToString().Contains("Ferret")) { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
  public static List<string> FindConsoleWindows(HashSet<long> ignore) {
    var list = new List<string>();
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h) || (ignore != null && ignore.Contains(h.ToInt64()))) return true;
      var cls = new StringBuilder(128); GetClassName(h, cls, 128);
      var c = cls.ToString();
      if (c == "ConsoleWindowClass" || c == "CASCADIA_HOSTING_WINDOW_CLASS") {
        var title = new StringBuilder(256); GetWindowText(h, title, 256);
        list.Add(h.ToInt64() + ":" + c + ":" + title.ToString());
      }
      return true;
    }, IntPtr.Zero);
    return list;
  }
  public static HashSet<long> ConsoleHandles() {
    var set = new HashSet<long>();
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h)) return true;
      var cls = new StringBuilder(128); GetClassName(h, cls, 128);
      var c = cls.ToString();
      if (c == "ConsoleWindowClass" || c == "CASCADIA_HOSTING_WINDOW_CLASS") {
        set.Add(h.ToInt64());
      }
      return true;
    }, IntPtr.Zero);
    return set;
  }
  public static List<long> FindExplorerRecycleBinWindows(HashSet<long> ignore) {
    var list = new List<long>();
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h) || (ignore != null && ignore.Contains(h.ToInt64()))) return true;
      var cls = new StringBuilder(128); GetClassName(h, cls, 128);
      if (cls.ToString() == "CabinetWClass") {
        var title = new StringBuilder(256); GetWindowText(h, title, 256);
        var t = title.ToString();
        if (t.IndexOf("Recycle Bin", StringComparison.OrdinalIgnoreCase) >= 0 ||
            t.IndexOf("Papelera", StringComparison.OrdinalIgnoreCase) >= 0) {
          list.Add(h.ToInt64());
        }
      }
      return true;
    }, IntPtr.Zero);
    return list;
  }
  public static HashSet<long> ExplorerHandles() {
    var set = new HashSet<long>();
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h)) return true;
      var cls = new StringBuilder(128); GetClassName(h, cls, 128);
      if (cls.ToString() == "CabinetWClass") set.Add(h.ToInt64());
      return true;
    }, IntPtr.Zero);
    return set;
  }
}
"@
[W]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force $Out | Out-Null
$results = [System.Collections.Generic.List[object]]::new()
# Where the check is, for heartbeat.ps1.
function Mark([string] $Text) {
  if ($env:FERRET_TRACE) { try { [System.IO.File]::AppendAllText($env:FERRET_TRACE, "$([DateTime]::UtcNow.ToString('HH:mm:ss')) $Text`n") } catch {} }
}
function Record([string] $Name, [bool] $Ok, [string] $Detail = '', [switch] $Soft) {
  $status = if ($Ok) { 'PASS' } elseif ($Soft) { 'WARN' } else { 'FAIL' }
  $results.Add([pscustomobject]@{ Check = $Name; Status = $status; Detail = $Detail })
  Write-Host "[$status] $Name $Detail"
  Mark "[$status] $Name"
}
function Shot([string] $Name) {
  Mark "shot $Name"
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save("$Out\$Name.png"); $g.Dispose(); $bmp.Dispose()
}

# Runs an installer with a time limit: one that waits for an answer nobody can give would
# take the whole job. Returns its exit code, or nothing when the time is over.
function RunInstaller([string] $File, [string[]] $Arguments, [int] $Seconds = 300) {
  Mark "run $(Split-Path $File -Leaf) $($Arguments[0])"
  $p = Start-Process $File -ArgumentList $Arguments -PassThru
  # Without this, PowerShell loses the exit code.
  $null = $p.Handle
  if ($p.WaitForExit($Seconds * 1000)) { return $p.ExitCode }
  Shot "stuck-$([System.IO.Path]::GetFileNameWithoutExtension($File))"
  # WMI can be stuck too, and then it never answers.
  Get-CimInstance Win32_Process -OperationTimeoutSec 20 -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match 'msiexec|setup|ferret|uninstall' } |
    ForEach-Object { Write-Host "  still running: $($_.ProcessId) $($_.CommandLine)" }
  & taskkill /T /F /PID $p.Id 2>$null | Out-Null
  return $null
}

# Stopping a program returns before it is gone, and Windows keeps its files until then.
function WaitFerretGone([string] $Kind) {
  Mark "$Kind wait gone"
  Get-Process ferret-rs -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  for ($i = 0; $i -lt 60 -and (Get-Process ferret-rs -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 500 }
  $left = @(Get-Process ferret-rs -ErrorAction SilentlyContinue)
  Record "$Kind`: Ferret closes" ($left.Count -eq 0) "waited $($i * 0.5) s, left=$($left.Count)"
}

# Why the Windows Installer failed: what its log says around the action that did.
function ShowMsiFailure([string] $Log) {
  if (-not (Test-Path $Log)) { Write-Host "  no log at $Log"; return }
  $lines = @(Get-Content $Log)
  $at = @(for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i] -match 'Return value 3|Error \d{4}|-- Error') { $i } })
  foreach ($i in ($at | Select-Object -First 4)) {
    Write-Host "  --- line $($i + 1)"
    $lines[([Math]::Max(0, $i - 12))..([Math]::Min($lines.Count - 1, $i + 3))] | ForEach-Object { Write-Host "  $_" }
  }
  if (-not $at) { $lines | Select-Object -Last 40 | ForEach-Object { Write-Host "  $_" } }
}

function FindInstalledExe() {
  $candidates = @(
    (Join-Path $env:LOCALAPPDATA 'Ferret\ferret-rs.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs\Ferret\ferret-rs.exe'),
    (Join-Path $env:ProgramFiles 'Ferret\ferret-rs.exe'),
    (Join-Path ${env:ProgramFiles(x86)} 'Ferret\ferret-rs.exe')
  )
  foreach ($c in $candidates) {
    if ($c -and (Test-Path $c)) { return $c }
  }
  $found = "$env:LOCALAPPDATA", $env:ProgramFiles, ${env:ProgramFiles(x86)} |
    Where-Object { $_ -and (Test-Path $_) } |
    ForEach-Object { Get-ChildItem $_ -Recurse -Filter ferret-rs.exe -Depth 4 -ErrorAction SilentlyContinue } |
    Select-Object -First 1
  if ($found) { return $found.FullName }
  return $null
}

# Every place Settings > Apps and the Start menu read from.
function Inspect([string] $Kind) {
  $menu = @("$env:APPDATA\Microsoft\Windows\Start Menu\Programs", "$env:ProgramData\Microsoft\Windows\Start Menu\Programs")
  $links = Get-ChildItem $menu -Recurse -Filter *.lnk -ErrorAction SilentlyContinue | Where-Object Name -like '*Ferret*'
  Record "$Kind`: Start menu shortcut" ([bool] $links) (($links.FullName) -join '; ')
  # Control: a plain shortcut to Notepad in the same Programs folder. If Windows lists it but not
  # Ferret, the difference is in Ferret's shortcut, not in Start menu indexing.
  $control = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Probe Notepad.lnk"
  $ws = New-Object -ComObject WScript.Shell
  $lnk = $ws.CreateShortcut($control); $lnk.TargetPath = "$env:WINDIR\System32\notepad.exe"; $lnk.Save()
  Mark "$Kind inspect: Get-StartApps"
  $start = $null; $probe = $null
  for ($t = 0; $t -lt 12 -and -not $start; $t++) {
    Start-Sleep 5
    $apps = Get-StartApps
    $start = $apps | Where-Object Name -like '*Ferret*'
    $probe = $apps | Where-Object Name -eq 'Probe Notepad'
  }
  Record "$Kind`: listed by Get-StartApps (60 s)" ([bool] $start) (($start | ForEach-Object { "$($_.Name)=$($_.AppID)" }) -join '; ')
  Record "$Kind`: control shortcut listed by Get-StartApps" ([bool] $probe) ''
  Remove-Item $control -ErrorAction SilentlyContinue
  foreach ($l in $links) {
    $sc = $ws.CreateShortcut($l.FullName)
    "$Kind shortcut $($l.FullName): target='$($sc.TargetPath)' args='$($sc.Arguments)' workdir='$($sc.WorkingDirectory)' icon='$($sc.IconLocation)'" | Tee-Object -Append "$Out\shortcuts.txt" | Write-Host
  }
  $keys = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
          'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
          'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
  $arp = Get-ItemProperty $keys -ErrorAction SilentlyContinue | Where-Object DisplayName -like '*Ferret*'
  Mark "$Kind inspect: products"
  $installer = New-Object -ComObject WindowsInstaller.Installer
  $prop = { param($product, $name) try { $product.InstallProperty($name) } catch { '' } }
  $msi = @($installer.ProductsEx('', '', 7)) | Where-Object { (& $prop $_ 'ProductName') -like '*Ferret*' } |
    ForEach-Object { "msi $($_.ProductCode) context=$($_.Context) version=$(& $prop $_ 'VersionString')" }
  Record "$Kind`: in Settings > Apps" ([bool] $arp -or [bool] $msi) ((@($arp | ForEach-Object { "$($_.PSPath -replace '.*::','') name=$($_.DisplayName) version=$($_.DisplayVersion)" }) + @($msi)) -join '; ')
}

function TitleBarDrag([string] $Kind, [string] $Exe) {
  if ($GlDir) { Get-ChildItem $GlDir -Filter *.dll | Copy-Item -Destination (Split-Path $Exe) -ErrorAction SilentlyContinue }
  Mark "$Kind drag: start"
  $p = Start-Process $Exe -PassThru
  $hwnd = [IntPtr]::Zero
  for ($i = 0; $i -lt 60 -and $hwnd -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 500; $hwnd = [W]::Find($p.Id) }
  if ($hwnd -eq [IntPtr]::Zero) { Record "$Kind`: window appears" $false ''; return }
  [W]::ShowWindow($hwnd, 9) | Out-Null
  [W]::MoveWindow($hwnd, 100, 100, 1000, 700, $true) | Out-Null
  [W]::SetForegroundWindow($hwnd) | Out-Null
  Start-Sleep 3
  Mark "$Kind drag: window ready"
  $icon = [W]::GetClassLongPtr($hwnd, -14)
  Record "$Kind`: the window has the icon of the program" ($icon -ne [IntPtr]::Zero) "$icon"
  # Press on the empty title bar at 50 % and 35 % of its width.
  foreach ($fx in @(0.5, 0.35)) {
    Mark "$Kind drag: press at $fx"
    $before = New-Object W+RECT; [W]::GetWindowRect($hwnd, [ref]$before) | Out-Null
    $x = $before.L + [int](($before.R - $before.L) * $fx); $y = $before.T + 14
    [W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 400
    [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 150
    for ($k = 1; $k -le 20; $k++) { [W]::SetCursorPos($x + 6 * $k, $y + 4 * $k) | Out-Null; Start-Sleep -Milliseconds 30 }
    Start-Sleep -Milliseconds 400
    [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 800
    $after = New-Object W+RECT; [W]::GetWindowRect($hwnd, [ref]$after) | Out-Null
    $dx = $after.L - $before.L; $dy = $after.T - $before.T
    Shot "$Kind-drag-$([int]($fx * 100))"
    Record "$Kind`: title bar drag at $([int]($fx * 100)) % moves the window" (($dx -ge 60) -and ($dy -ge 40)) "moved dx=$dx dy=$dy (expected ~120,80)" -Soft
  }
  Mark "$Kind drag: stop"
  Stop-Process $p -Force -ErrorAction SilentlyContinue
  Start-Sleep 1
}

# Without an icon inside of the program, the taskbar, the shortcuts and Settings > Apps show
# that of any program.
function CheckIcon([string] $Kind, [string] $File) {
  $count = [W]::ExtractIconEx($File, -1, [IntPtr]::Zero, [IntPtr]::Zero, 0)
  Record "$Kind`: has the icon inside" ($count -ge 1) "$(Split-Path $File -Leaf): $count"
}

# A clean Windows does not have the library of Visual C++, and the machines of GitHub do.
function CheckAlone([string] $Kind, [string] $File) {
  # With a zero after it, as in the list of what it loads: the news of Ferret, that are inside too,
  # also name it.
  $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($File))
  $needs = @([regex]::Matches($text, '(?i)(vcruntime|msvcp)\d+(_\d)?\.dll\0') | ForEach-Object { $_.Value.TrimEnd([char]0) } | Sort-Object -Unique)
  Record "$Kind`: opens without other libraries" ($needs.Count -eq 0) ($needs -join ' ')
}

function FolderVerbs() {
  $found = foreach ($k in 'Directory', 'Drive') {
    $key = "HKCU:\Software\Classes\$k\shell"
    $shell = Get-Item $key -ErrorAction SilentlyContinue
    $verb = if ($shell) { $shell.GetValue('') } else { '' }
    if ($verb -eq 'ferret' -or (Test-Path "$key\ferret")) { "$k=$verb" }
  }
  if (Test-Path 'HKCU:\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow') { $found = @($found) + 'WinE' }
  return @($found | Where-Object { $_ })
}

# Asks something that must start Ferret, and says what it was started with.
function OpensFerret([string] $Name, [scriptblock] $Ask, [string] $Expected, [switch] $Soft) {
  Mark "folders: $Name"
  & $Ask
  $p = $null
  for ($i = 0; $i -lt 40 -and -not $p; $i++) {
    Start-Sleep -Milliseconds 500
    $p = Get-Process ferret-rs -ErrorAction SilentlyContinue | Select-Object -First 1
  }
  $line = ''; $hwnd = [IntPtr]::Zero
  if ($p) {
    $line = (Get-CimInstance Win32_Process -Filter "ProcessId=$($p.Id)" -OperationTimeoutSec 20 -ErrorAction SilentlyContinue).CommandLine
    for ($i = 0; $i -lt 40 -and $hwnd -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 500; $hwnd = [W]::Find($p.Id) }
    Start-Sleep 2
    Shot ("folders-" + ($Name -replace '[^A-Za-z0-9]+', '-'))
  }
  $ok = $p -and $hwnd -ne [IntPtr]::Zero -and $line -like "*$Expected*"
  Record $Name $ok "command='$line'" -Soft:$Soft
  Get-Process ferret-rs -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep 1
  return
}

# Ferret as the program that opens the folders, given back, and taken again for the
# uninstaller to give it back.
function CheckFolders([string] $Kind, [string] $Exe) {
  $code = RunInstaller $Exe @('--take-folders') 30
  $verbs = FolderVerbs
  Record "$Kind`: takes the folders" ($code -eq 0 -and $verbs.Count -eq 3) "exit=$code $($verbs -join ' ')"
  $dir = Join-Path $Out "folder of $($Kind -replace '\W', '')"
  New-Item -ItemType Directory -Force $dir | Out-Null
  # The pictures of these windows also show the desktop through them.
  $cfg = Join-Path $env:APPDATA 'ferret-rs\settings.toml'
  $before = if (Test-Path $cfg) { Get-Content $cfg -Raw } else { $null }
  New-Item -ItemType Directory -Force (Split-Path $cfg) | Out-Null
  Set-Content $cfg "welcomed = true`nwindow_opacity = 60`nicon_set = `"neon`"" -Encoding utf8
  OpensFerret "$Kind`: a folder opens with Ferret" { Start-Process $dir } $dir
  OpensFerret "$Kind`: a drive opens with Ferret" { Start-Process "$env:SystemDrive\" } "$env:SystemDrive\"
  OpensFerret "$Kind`: Win+E opens Ferret" {
    [W]::keybd_event(0x5B, 0, 0, [IntPtr]::Zero); [W]::keybd_event(0x45, 0, 0, [IntPtr]::Zero)
    [W]::keybd_event(0x45, 0, 2, [IntPtr]::Zero); [W]::keybd_event(0x5B, 0, 2, [IntPtr]::Zero)
  } 'ferret-rs' -Soft
  if ($null -ne $before) { Set-Content $cfg $before -Encoding utf8 } else { Remove-Item -Force $cfg -ErrorAction SilentlyContinue }
  $code = RunInstaller $Exe @('--give-back-folders') 30
  $verbs = FolderVerbs
  Record "$Kind`: gives the folders back" ($code -eq 0 -and $verbs.Count -eq 0) "exit=$code $($verbs -join ' ')"
  RunInstaller $Exe @('--take-folders') 30 | Out-Null
}

function StartConsoleMonitor([System.Collections.Generic.HashSet[long]] $Baseline) {
  $state = [hashtable]::Synchronized(@{
    Stop = $false
    Seen = [System.Collections.Generic.List[string]]::new()
  })
  $rs = [runspacefactory]::CreateRunspace()
  $rs.Open()
  $ps = [powershell]::Create()
  $ps.Runspace = $rs
  [void]$ps.AddScript({
    param($State, $Ignore)
    $known = @{}
    while (-not $State.Stop) {
      $wins = [W]::FindConsoleWindows($Ignore)
      foreach ($w in $wins) {
        if (-not $known.ContainsKey($w)) {
          $known[$w] = $true
          # Who opened it, and who started that one: asked now, while they are still there.
          $id = 0
          [void][W]::GetWindowThreadProcessId([IntPtr][long]$w.Split(':')[0], [ref]$id)
          $chain = @()
          for ($n = 0; $n -lt 6 -and $id; $n++) {
            $p = Get-CimInstance Win32_Process -Filter "ProcessId=$id" -ErrorAction SilentlyContinue
            if (-not $p) { $chain += "$id (gone)"; break }
            $line = [string]$p.CommandLine
            if ($line.Length -gt 160) { $line = $line.Substring(0, 160) }
            $chain += "$($p.Name)[$id] $line"
            $id = $p.ParentProcessId
          }
          [void]$State.Seen.Add("$w <- $($chain -join ' <- ')")
        }
      }
      Start-Sleep -Milliseconds 50
    }
  }).AddArgument($state).AddArgument($Baseline)
  $handle = $ps.BeginInvoke()
  return @{ State = $state; Ps = $ps; Rs = $rs; Handle = $handle }
}

function StopConsoleMonitor($Monitor) {
  if (-not $Monitor) { return @() }
  $Monitor.State.Stop = $true
  try { $Monitor.Ps.EndInvoke($Monitor.Handle) | Out-Null } catch {}
  $seen = @($Monitor.State.Seen)
  try { $Monitor.Ps.Dispose(); $Monitor.Rs.Dispose() } catch {}
  return $seen
}

function ClickSidebarRecycleBin([IntPtr] $Hwnd) {
  try {
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($Hwnd)
    $cond = New-Object System.Windows.Automation.PropertyCondition(
      [System.Windows.Automation.AutomationElement]::NameProperty,
      'Recycle Bin'
    )
    $el = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
    if ($el) {
      $r = $el.Current.BoundingRectangle
      if ($r.Width -gt 0 -and $r.Height -gt 0) {
        $cx = [int]($r.Left + $r.Width / 2)
        $cy = [int]($r.Top + $r.Height / 2)
        [W]::SetCursorPos($cx, $cy) | Out-Null
        Start-Sleep -Milliseconds 200
        [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 80
        [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
        return "uia ($cx,$cy)"
      }
    }
  } catch {}
  $rect = New-Object W+RECT; [W]::GetWindowRect($Hwnd, [ref]$rect) | Out-Null
  $cx = $rect.L + 90
  $cy = $rect.T + 205
  [W]::SetCursorPos($cx, $cy) | Out-Null
  Start-Sleep -Milliseconds 200
  [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 80
  [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
  return "coord ($cx,$cy)"
}

function RunPostInstallE2E([string] $Kind, [string] $Exe) {
  $fixtureDir = Join-Path $Out "e2e-$Kind"
  New-Item -ItemType Directory -Force $fixtureDir | Out-Null
  New-Item -ItemType Directory -Force (Join-Path $fixtureDir 'copy-dest') | Out-Null
  @"
# QA Markdown

See [Ferret](https://example.com) and https://docs.rs/.

This is ==highlighted text==.
"@ | Set-Content (Join-Path $fixtureDir 'qa-sample.md') -Encoding utf8
  Set-Content (Join-Path $fixtureDir 'qa-note.txt') 'hello windows post-install' -Encoding utf8

  $hasFfmpeg = [bool](Get-Command ffmpeg -ErrorAction SilentlyContinue)
  if ($hasFfmpeg) {
    $videoPath = Join-Path $fixtureDir 'qa-video.mp4'
    Mark "$Kind e2e: ffmpeg"
    & ffmpeg -y -loglevel error -f lavfi -i 'color=c=blue:s=64x64:d=1' -c:v libx264 -pix_fmt yuv420p $videoPath 2>$null
    Record "$Kind E2E: ffmpeg video fixture generated" (Test-Path $videoPath) $videoPath -Soft
  } else {
    Record "$Kind E2E: ffmpeg available" $false 'ffmpeg not in PATH; skipping video thumbnail spawn test' -Soft
  }

  $cfgDir = Join-Path $env:APPDATA 'ferret-rs'
  $cfgPath = Join-Path $cfgDir 'settings.toml'
  $cfgBackup = $null
  $pluginRoot = Join-Path $env:LOCALAPPDATA 'ferret-rs\plugins\qa-md-probe'
  $hasPython = [bool](Get-Command python -ErrorAction SilentlyContinue)
  $monitor = $null
  $proc = $null
  $updProc = $null
  $listener = $null
  $prevManifest = $env:FERRET_UPDATE_MANIFEST

  try {
    if (Test-Path $cfgPath) {
      $cfgBackup = Get-Content $cfgPath -Raw
    }
    New-Item -ItemType Directory -Force $cfgDir | Out-Null
    if ($hasPython) {
      New-Item -ItemType Directory -Force $pluginRoot | Out-Null
      @"
id = "qa-md-probe"
name = "QA Markdown Probe"
version = "0.1.0"
description = "Verifies Markdown preview plugin runs without console windows."
api = 1
command = ["python", "main.py"]

[[previewers]]
extensions = ["md"]
"@ | Set-Content (Join-Path $pluginRoot 'plugin.toml') -Encoding utf8
      @"
import json, sys
req = json.loads(sys.stdin.readline())
path = req.get("params", {}).get("path", "")
text = open(path, encoding="utf-8", errors="replace").read() if path else ""
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": {"blocks": [{"type": "paragraph", "spans": [{"text": text[:200]}]}]}}), flush=True)
"@ | Set-Content (Join-Path $pluginRoot 'main.py') -Encoding utf8
      @"
show_preview = true
enabled_plugins = ["qa-md-probe"]
"@ | Set-Content $cfgPath -Encoding utf8
    } else {
      @"
show_preview = true
"@ | Set-Content $cfgPath -Encoding utf8
    }

    $baseConsoles = [W]::ConsoleHandles()
    $baseExplorer = [W]::ExplorerHandles()
    $monitor = StartConsoleMonitor $baseConsoles

    Mark "$Kind e2e: start"
    $proc = Start-Process $Exe -ArgumentList "`"$fixtureDir`"" -PassThru
    $hwnd = [IntPtr]::Zero
    for ($i = 0; $i -lt 60 -and $hwnd -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 500; $hwnd = [W]::Find($proc.Id) }
    if ($hwnd -eq [IntPtr]::Zero) {
      Record "$Kind E2E: window appears with fixture" $false ''
      return
    }
    [W]::ShowWindow($hwnd, 9) | Out-Null
    [W]::MoveWindow($hwnd, 100, 100, 1100, 720, $true) | Out-Null
    [W]::SetForegroundWindow($hwnd) | Out-Null
    Start-Sleep -Milliseconds 2500
    Shot "$Kind-e2e-folder"

    # Navigate to qa-sample.md and ensure previewer runs without console flashes.
    [W]::SetForegroundWindow($hwnd) | Out-Null
    [System.Windows.Forms.SendKeys]::SendWait('{DOWN}')
    Start-Sleep -Milliseconds 400
    [System.Windows.Forms.SendKeys]::SendWait('{DOWN}')
    Start-Sleep -Milliseconds 1500
    Shot "$Kind-e2e-markdown"

    Mark "$Kind e2e: clipboard"
    try { Set-Clipboard -Value '' -ErrorAction SilentlyContinue } catch {}
    [System.Windows.Forms.SendKeys]::SendWait('^+c')
    Start-Sleep -Milliseconds 600
    $clip = ''
    try { $clip = [string](Get-Clipboard -ErrorAction SilentlyContinue) } catch {}
    Shot "$Kind-e2e-copy-path"
    $copyOk = $clip -like "*$fixtureDir*" -or $clip -like "*e2e-$Kind*"
    Record "$Kind E2E: Copy Path copies fixture path" $copyOk "clipboard='$clip'" -Soft

    # Click Recycle Bin in sidebar and verify Explorer Recycle Bin does NOT open.
    Mark "$Kind e2e: click recycle bin"
    $clickHow = ClickSidebarRecycleBin $hwnd
    Start-Sleep -Milliseconds 1500
    $explorerTrash = [W]::FindExplorerRecycleBinWindows($baseExplorer)
    Shot "$Kind-e2e-recycle-bin"
    Record "$Kind E2E: Recycle Bin does not open Explorer" ($explorerTrash.Count -eq 0) "click=$clickHow explorer_windows=$($explorerTrash.Count)"
    [System.Windows.Forms.SendKeys]::SendWait('{ESC}')
    Start-Sleep -Milliseconds 400

    Mark "$Kind e2e: stop console monitor"
    $flashed = StopConsoleMonitor $monitor
    $monitor = $null
    $flashDetail = if ($flashed.Count -gt 0) { $flashed -join '; ' } else { "0 console windows (ffmpeg=$hasFfmpeg, md_plugin=$hasPython)" }
    Record "$Kind E2E: no console windows on video/Markdown" ($flashed.Count -eq 0) $flashDetail

    Mark "$Kind e2e: stop"
    Stop-Process $proc -Force -ErrorAction SilentlyContinue
    $proc = $null
    Start-Sleep -Milliseconds 800

    # Local mock update server check via Command Palette.
    $tcp = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $tcp.Start()
    $port = ([System.Net.IPEndPoint]$tcp.LocalEndpoint).Port
    $tcp.Stop()
    $prefix = "http://127.0.0.1:$port/"
    $listener = New-Object System.Net.HttpListener
    $listener.Prefixes.Add($prefix)
    $listener.Start()
    $manifestJson = "{`"version`":`"99.0.0`",`"notes`":`"QA post-install mock update`",`"assets`":[{`"name`":`"ferret-rs-99.0.0-windows-x86_64.zip`",`"url`":`"${prefix}ferret.zip`",`"sha256`":`"0000000000000000000000000000000000000000000000000000000000000000`",`"size`":1048576}]}"
    $srvJob = [runspacefactory]::CreateRunspace(); $srvJob.Open()
    $srvPs = [powershell]::Create(); $srvPs.Runspace = $srvJob
    [void]$srvPs.AddScript({
      param($L, $Json)
      try {
        $ctx = $L.GetContext()
        $buf = [System.Text.Encoding]::UTF8.GetBytes($Json)
        $ctx.Response.ContentType = 'application/json'
        $ctx.Response.ContentLength64 = $buf.Length
        $ctx.Response.OutputStream.Write($buf, 0, $buf.Length)
        $ctx.Response.Close()
      } catch {}
    }).AddArgument($listener).AddArgument($manifestJson)
    $srvAsync = $srvPs.BeginInvoke()

    $env:FERRET_UPDATE_MANIFEST = "${prefix}latest.json"
    Mark "$Kind update: start"
    $updProc = Start-Process $Exe -ArgumentList "`"$fixtureDir`"" -PassThru
    $updHwnd = [IntPtr]::Zero
    for ($i = 0; $i -lt 60 -and $updHwnd -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 500; $updHwnd = [W]::Find($updProc.Id) }
    if ($updHwnd -ne [IntPtr]::Zero) {
      [W]::ShowWindow($updHwnd, 9) | Out-Null
      [W]::MoveWindow($updHwnd, 100, 100, 1100, 720, $true) | Out-Null
      [W]::SetForegroundWindow($updHwnd) | Out-Null
      Start-Sleep -Milliseconds 1500
      Mark "$Kind update: keys"
      [System.Windows.Forms.SendKeys]::SendWait('^k')
      Start-Sleep -Milliseconds 500
      [System.Windows.Forms.SendKeys]::SendWait('Check for Updates')
      Start-Sleep -Milliseconds 500
      [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
      Start-Sleep -Milliseconds 2500
      Shot "$Kind-e2e-update"
      $alive = -not $updProc.HasExited
      Record "$Kind E2E: Software Update dialog against mock manifest" $alive "alive=$alive url=$env:FERRET_UPDATE_MANIFEST"
    } else {
      Record "$Kind E2E: Software Update dialog against mock manifest" $false 'window did not appear'
    }
    Mark "$Kind update: stop server"
    try { $listener.Stop(); $srvPs.Dispose(); $srvJob.Dispose() } catch {}
    $listener = $null
  } finally {
    Mark "$Kind e2e: clean"
    if ($monitor) { [void](StopConsoleMonitor $monitor) }
    if ($proc) { Stop-Process $proc -Force -ErrorAction SilentlyContinue }
    if ($updProc) { Stop-Process $updProc -Force -ErrorAction SilentlyContinue }
    if ($listener) { try { $listener.Stop() } catch {} }
    if ($null -eq $prevManifest) { Remove-Item Env:FERRET_UPDATE_MANIFEST -ErrorAction SilentlyContinue } else { $env:FERRET_UPDATE_MANIFEST = $prevManifest }
    if (Test-Path $pluginRoot) { Remove-Item -Recurse -Force $pluginRoot -ErrorAction SilentlyContinue }
    if ($null -ne $cfgBackup) {
      Set-Content $cfgPath $cfgBackup -Encoding utf8
    } elseif (Test-Path $cfgPath) {
      Remove-Item -Force $cfgPath -ErrorAction SilentlyContinue
    }
  }
}

# --- MSI -------------------------------------------------------------------------------------
if ($Msi) {
  $code = RunInstaller 'msiexec' @('/i', "`"$Msi`"", '/qb', '/norestart', '/l*v', "`"$Out\msi-install.log`"")
  Record 'MSI: installs' ($code -eq 0) "exit=$code"
  if ($code -ne 0) { ShowMsiFailure "$Out\msi-install.log" }
  Inspect 'MSI'
  $exe = FindInstalledExe
  Record 'MSI: ferret-rs.exe installed' ([bool] $exe) "$exe"
  if ($exe) {
    CheckIcon 'MSI' $exe
    CheckAlone 'MSI' $exe
    TitleBarDrag 'MSI' $exe
    RunPostInstallE2E 'MSI' $exe
    CheckFolders 'MSI' $exe
  }
  WaitFerretGone 'MSI'
  if ($GlDir -and $exe) { Get-ChildItem $GlDir -Filter *.dll | ForEach-Object { Remove-Item (Join-Path (Split-Path $exe) $_.Name) -ErrorAction SilentlyContinue } }
  # Without /norestart, a silent msiexec restarts the computer when a file is still in use, and
  # the machine of the test never answers again. 3010: done, the rest goes when it restarts.
  $code = RunInstaller 'msiexec' @('/x', "`"$Msi`"", '/qn', '/norestart', '/l*v', "`"$Out\msi-uninstall.log`"")
  Record 'MSI: uninstalls' ($code -in 0, 3010) "exit=$code"
  if ($code -notin 0, 3010) { ShowMsiFailure "$Out\msi-uninstall.log" }
  $verbs = FolderVerbs
  Record 'MSI: uninstalling gives the folders back' ($verbs.Count -eq 0) ($verbs -join ' ')
}

# --- NSIS setup.exe --------------------------------------------------------------------------
CheckIcon 'setup.exe itself' $Setup
$code = RunInstaller $Setup @('/S')
Record 'setup.exe: installs silently' ($code -eq 0) "exit=$code"
Inspect 'setup.exe'
$exe = FindInstalledExe
Record 'setup.exe: ferret-rs.exe installed' ([bool] $exe) "$exe"
if ($exe) {
  CheckIcon 'setup.exe' $exe
  CheckAlone 'setup.exe' $exe
  TitleBarDrag 'setup.exe' $exe
  RunPostInstallE2E 'setup.exe' $exe
  CheckFolders 'setup.exe' $exe
}
$uninstaller = if ($exe) {
  $dir = Split-Path $exe
  Get-ChildItem $dir -Filter '*uninstall*.exe' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
} else { $null }
WaitFerretGone 'setup.exe'
if ($GlDir -and $exe) { Get-ChildItem $GlDir -Filter *.dll | ForEach-Object { Remove-Item (Join-Path (Split-Path $exe) $_.Name) -ErrorAction SilentlyContinue } }
if ($uninstaller) {
  $code = RunInstaller $uninstaller @('/S')
  # It goes on in a copy of itself.
  for ($i = 0; $i -lt 60 -and (Test-Path $exe); $i++) { Start-Sleep -Milliseconds 500 }
  $left = if (Test-Path $exe) {
    $files = @(Get-ChildItem (Split-Path $exe) -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object Name) -join ', '
    $running = @(Get-Process ferret-rs, *uninst*, Un_* -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name) $($_.Id)" }) -join ', '
    $why = try { Remove-Item $exe -ErrorAction Stop; 'it can be deleted now' } catch { "$_" }
    "left: $files; running: $running; $why"
  }
  Record 'setup.exe: uninstalls' (-not $left) "exit=$code $left"
  $verbs = FolderVerbs
  Record 'setup.exe: uninstalling gives the folders back' ($verbs.Count -eq 0) ($verbs -join ' ')
}

# --- .zip --------------------------------------------------------------------------------------
if ($Zip) {
  $dir = Join-Path ([IO.Path]::GetTempPath()) 'ferret portable'
  Expand-Archive $Zip $dir -Force
  $exe = Join-Path $dir 'ferret-rs.exe'
  CheckIcon 'zip' $exe
  CheckAlone 'zip' $exe
  TitleBarDrag 'zip' $exe
  CheckFolders 'zip' $exe
  $code = RunInstaller $exe @('--give-back-folders') 30
  $verbs = FolderVerbs
  Record 'zip: leaves nothing in the registry' ($verbs.Count -eq 0) ($verbs -join ' ')
  WaitFerretGone 'zip'
  Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
}

Mark 'script done'
$table = "| Check | Result | Detail |`n|---|---|---|`n" +
  (($results | ForEach-Object { "| $($_.Check) | $($_.Status) | $($_.Detail -replace '\|', '/') |" }) -join "`n")
$table | Set-Content "$Out\summary.md" -Encoding utf8
if ($env:GITHUB_STEP_SUMMARY) { "## Windows installers`n`n$table`n" | Add-Content $env:GITHUB_STEP_SUMMARY -Encoding utf8 }
if ($results | Where-Object Status -eq 'FAIL') { exit 1 }
