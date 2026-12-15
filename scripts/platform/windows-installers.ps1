# What a Windows user sees after installing Ferret: a Start menu entry, an entry in
# Settings > Apps (Add/Remove Programs), and a window that moves when its title bar is dragged.
# Checks the MSI and the NSIS setup.exe one after the other.
#
# Usage: windows-installers.ps1 -Msi <path> -Setup <path> -Out <dir> [-GlDir <dir>]
param(
  [Parameter(Mandatory)] [string] $Msi,
  [Parameter(Mandatory)] [string] $Setup,
  [Parameter(Mandatory)] [string] $Out,
  # Software OpenGL DLLs (Mesa) copied next to the exe on a runner without a GPU.
  [string] $GlDir = ''
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class W {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool r);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(int f, int dx, int dy, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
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
}
"@
[W]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force $Out | Out-Null
$results = [System.Collections.Generic.List[object]]::new()
function Record([string] $Name, [bool] $Ok, [string] $Detail = '', [switch] $Soft) {
  $status = if ($Ok) { 'PASS' } elseif ($Soft) { 'WARN' } else { 'FAIL' }
  $results.Add([pscustomobject]@{ Check = $Name; Status = $status; Detail = $Detail })
  Write-Host "[$status] $Name $Detail"
}
function Shot([string] $Name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save("$Out\$Name.png"); $g.Dispose(); $bmp.Dispose()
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
  $installer = New-Object -ComObject WindowsInstaller.Installer
  $prop = { param($product, $name) try { $product.InstallProperty($name) } catch { '' } }
  $msi = @($installer.ProductsEx('', '', 7)) | Where-Object { (& $prop $_ 'ProductName') -like '*Ferret*' } |
    ForEach-Object { "msi $($_.ProductCode) context=$($_.Context) version=$(& $prop $_ 'VersionString')" }
  Record "$Kind`: in Settings > Apps" ([bool] $arp -or [bool] $msi) ((@($arp | ForEach-Object { "$($_.PSPath -replace '.*::','') name=$($_.DisplayName) version=$($_.DisplayVersion)" }) + @($msi)) -join '; ')
}

function TitleBarDrag([string] $Kind, [string] $Exe) {
  if ($GlDir) { Get-ChildItem $GlDir -Filter *.dll | Copy-Item -Destination (Split-Path $Exe) -ErrorAction SilentlyContinue }
  $p = Start-Process $Exe -PassThru
  $hwnd = [IntPtr]::Zero
  for ($i = 0; $i -lt 60 -and $hwnd -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 500; $hwnd = [W]::Find($p.Id) }
  if ($hwnd -eq [IntPtr]::Zero) { Record "$Kind`: window appears" $false ''; return }
  [W]::ShowWindow($hwnd, 9) | Out-Null
  [W]::MoveWindow($hwnd, 100, 100, 1000, 700, $true) | Out-Null
  [W]::SetForegroundWindow($hwnd) | Out-Null
  Start-Sleep 3
  # Press on the empty title bar at 50 % and 35 % of its width.
  foreach ($fx in @(0.5, 0.35)) {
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
  Stop-Process $p -Force -ErrorAction SilentlyContinue
  Start-Sleep 1
}

# --- MSI -------------------------------------------------------------------------------------
$i = Start-Process msiexec -ArgumentList '/i', "`"$Msi`"", '/qb', '/l*v', "`"$Out\msi-install.log`"" -Wait -PassThru
Record 'MSI: installs' ($i.ExitCode -eq 0) "exit=$($i.ExitCode)"
Inspect 'MSI'
$exe = FindInstalledExe
Record 'MSI: ferret-rs.exe installed' ([bool] $exe) "$exe"
if ($exe) { TitleBarDrag 'MSI' $exe }
if ($GlDir -and $exe) { Get-ChildItem $GlDir -Filter *.dll | ForEach-Object { Remove-Item (Join-Path (Split-Path $exe) $_.Name) -ErrorAction SilentlyContinue } }
$u = Start-Process msiexec -ArgumentList '/x', "`"$Msi`"", '/qn', '/l*v', "`"$Out\msi-uninstall.log`"" -Wait -PassThru
Record 'MSI: uninstalls' ($u.ExitCode -eq 0) "exit=$($u.ExitCode)"

# --- NSIS setup.exe --------------------------------------------------------------------------
$s = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Record 'setup.exe: installs silently' ($s.ExitCode -eq 0) "exit=$($s.ExitCode)"
Inspect 'setup.exe'
$exe = FindInstalledExe
Record 'setup.exe: ferret-rs.exe installed' ([bool] $exe) "$exe"
if ($exe) { TitleBarDrag 'setup.exe' $exe }
$uninstaller = if ($exe) {
  $dir = Split-Path $exe
  Get-ChildItem $dir -Filter '*uninstall*.exe' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
} else { $null }
if ($GlDir -and $exe) { Get-ChildItem $GlDir -Filter *.dll | ForEach-Object { Remove-Item (Join-Path (Split-Path $exe) $_.Name) -ErrorAction SilentlyContinue } }
if ($uninstaller) {
  $u = Start-Process $uninstaller -ArgumentList '/S' -Wait -PassThru
  Start-Sleep 3
  Record 'setup.exe: uninstalls' (-not (Test-Path $exe)) "exit=$($u.ExitCode)"
}

$table = "| Check | Result | Detail |`n|---|---|---|`n" +
  (($results | ForEach-Object { "| $($_.Check) | $($_.Status) | $($_.Detail -replace '\|', '/') |" }) -join "`n")
$table | Set-Content "$Out\summary.md" -Encoding utf8
if ($env:GITHUB_STEP_SUMMARY) { "## Windows installers`n`n$table`n" | Add-Content $env:GITHUB_STEP_SUMMARY -Encoding utf8 }
if ($results | Where-Object Status -eq 'FAIL') { exit 1 }
