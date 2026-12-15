# Automatic Windows frame probe for the affected machine (see LEEME-frame-debug.txt).
# Starts ferret-rs.exe with CRISOL_FRAME_DEBUG=1, places the cursor at known points with the
# window restored and maximized, takes full-screen screenshots, measures in each one
#   - render offset: magenta frame painted by crisol vs. the Win32 client rect,
#   - input offset:  green crosshair (egui's pointer) vs. the real cursor,
# and zips screenshots, measurements, the frame log and system info next to this script.
# It does not change the screen resolution or scaling.
#   -NoRepaint  keep the style filter, drop the repaint after a frame change
#   -NoFix      every crisol frame correction off (plain winit)
#   -Exe        path to ferret-rs.exe (default: next to this script, then the installed copy)
param([switch]$NoFix, [switch]$NoRepaint, [string]$Exe)

$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$out = Join-Path $here "ferret-probe-$stamp$(if ($NoFix) { '-sin-parches' } elseif ($NoRepaint) { '-sin-repintado' })"
New-Item -ItemType Directory $out | Out-Null

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @"
using System; using System.Text; using System.Drawing; using System.Drawing.Imaging;
using System.Runtime.InteropServices;
public static class P {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool r);
  [DllImport("user32.dll")] public static extern void mouse_event(int f, int dx, int dy, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern int GetDpiForWindow(IntPtr h);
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
  // Bounding box of exact-colour pixels, and the row/column with most of them.
  public static int[] Scan(Bitmap bmp, int r, int g, int b) {
    var d = bmp.LockBits(new Rectangle(0, 0, bmp.Width, bmp.Height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
    int w = bmp.Width, h = bmp.Height; var px = new int[w * h];
    Marshal.Copy(d.Scan0, px, 0, px.Length); bmp.UnlockBits(d);
    int minX = int.MaxValue, minY = int.MaxValue, maxX = -1, maxY = -1;
    var rows = new int[h]; var cols = new int[w];
    int want = (r << 16) | (g << 8) | b;
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
      if ((px[y * w + x] & 0xFFFFFF) != want) continue;
      if (x < minX) minX = x; if (y < minY) minY = y; if (x > maxX) maxX = x; if (y > maxY) maxY = y;
      rows[y]++; cols[x]++;
    }
    if (maxX < 0) return null;
    int bestRow = 0, bestCol = 0;
    for (int y = 0; y < h; y++) if (rows[y] > rows[bestRow]) bestRow = y;
    for (int x = 0; x < w; x++) if (cols[x] > cols[bestCol]) bestCol = x;
    return new int[] { minX, minY, maxX + 1, maxY + 1, bestCol, bestRow };
  }
}
"@
# Physical pixels everywhere: screenshots, cursor and window rects.
[P]::SetProcessDPIAware() | Out-Null

$results = New-Object System.Collections.Generic.List[object]
function Measure-Step($name, $cursor) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size); $g.Dispose()
  $bmp.Save((Join-Path $out "$name.png"))
  $wr = New-Object P+RECT; $cr = New-Object P+RECT; $o = New-Object P+POINT
  [P]::GetWindowRect($script:hwnd, [ref]$wr) | Out-Null
  [P]::GetClientRect($script:hwnd, [ref]$cr) | Out-Null
  [P]::ClientToScreen($script:hwnd, [ref]$o) | Out-Null
  $ox = $o.X - $b.Left; $oy = $o.Y - $b.Top
  $frame = [P]::Scan($bmp, 255, 0, 255)
  $cross = if ($cursor) { [P]::Scan($bmp, 0, 255, 0) } else { $null }
  if ($cursor) {
    # Mark the real cursor (screenshots do not include it): yellow ring.
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::Yellow), 2
    $g.DrawEllipse($pen, $cursor[0] - $b.Left - 9, $cursor[1] - $b.Top - 9, 18, 18)
    $g.Dispose(); $pen.Dispose()
    $bmp.Save((Join-Path $out "$name.png"))
  }
  $bmp.Dispose()
  $row = [ordered]@{
    paso = $name; maximizada = [P]::IsZoomed($script:hwnd)
    ventana = "($($wr.L),$($wr.T))-($($wr.R),$($wr.B))"
    cliente = "($($o.X),$($o.Y)) $($cr.R)x$($cr.B)"
    marco = if ($frame) { "($($frame[0]),$($frame[1]))-($($frame[2]),$($frame[3]))" } else { 'NO ENCONTRADO' }
    desfase_dibujo = if ($frame) { "x=$($frame[0]-$ox) y=$($frame[1]-$oy) derecha=$($frame[2]-($ox+$cr.R)) abajo=$($frame[3]-($oy+$cr.B))" } else { '?' }
    cursor = if ($cursor) { "($($cursor[0]),$($cursor[1]))" } else { '' }
    desfase_puntero = if ($cursor -and $cross) { "x=$($cross[4]-($cursor[0]-$b.Left)) y=$($cross[5]-($cursor[1]-$b.Top))" } elseif ($cursor) { 'CRUZ NO ENCONTRADA' } else { '' }
  }
  $results.Add([pscustomobject]$row)
  Write-Host ("{0,-22} dibujo: {1,-36} puntero: {2}" -f $name, $row.desfase_dibujo, $row.desfase_puntero)
}
function Test-Points($prefix) {
  $cr = New-Object P+RECT; $o = New-Object P+POINT
  [P]::GetClientRect($script:hwnd, [ref]$cr) | Out-Null
  [P]::ClientToScreen($script:hwnd, [ref]$o) | Out-Null
  $i = 0
  foreach ($f in @(@(0.15, 0.2), @(0.55, 0.5), @(0.85, 0.8), @(0.5, 0.985))) {
    $x = $o.X + [int]($cr.R * $f[0]); $y = $o.Y + [int]($cr.B * $f[1])
    [P]::SetCursorPos($x + 2, $y) | Out-Null; Start-Sleep -Milliseconds 250
    [P]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 1200
    Measure-Step "$prefix-p$i" @($x, $y); $i++
  }
}

# Drag the window by its title bar, pressing at 35 %, 50 % and 65 % of its width.
# Each press must move the window by the drag distance.
function Test-TitleDrag($prefix) {
  foreach ($fx in @(0.35, 0.5, 0.65)) {
    $before = New-Object P+RECT; [P]::GetWindowRect($script:hwnd, [ref]$before) | Out-Null
    $x = $before.L + [int](($before.R - $before.L) * $fx); $y = $before.T + 14
    [P]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 400
    [P]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 150   # LEFTDOWN
    for ($k = 1; $k -le 20; $k++) { [P]::SetCursorPos($x + 3 * $k, $y + 2 * $k) | Out-Null; Start-Sleep -Milliseconds 30 }
    Start-Sleep -Milliseconds 400
    [P]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 800  # LEFTUP
    $after = New-Object P+RECT; [P]::GetWindowRect($script:hwnd, [ref]$after) | Out-Null
    $dx = $after.L - $before.L; $dy = $after.T - $before.T
    $row = [ordered]@{ paso = "$prefix-barra-titulo-$([int]($fx * 100))"; maximizada = $false; ventana = ''; cliente = ''; marco = ''
      desfase_dibujo = "ventana movida dx=$dx dy=$dy (esperado ~60,40)"; cursor = ''
      desfase_puntero = if ($dx -ge 30 -and $dy -ge 20) { 'ARRASTRA' } else { 'NO ARRASTRA' } }
    $results.Add([pscustomobject]$row)
    Write-Host ("{0,-22} {1} {2}" -f $row.paso, $row.desfase_dibujo, $row.desfase_puntero)
    # Put the window back for the next press.
    [P]::MoveWindow($script:hwnd, $before.L, $before.T, $before.R - $before.L, $before.B - $before.T, $true) | Out-Null
    Start-Sleep -Milliseconds 800
  }
}

# System info: Windows, GPU, scaling, monitors.
$info = Join-Path $out 'sistema.txt'
Get-CimInstance Win32_OperatingSystem | Format-List Caption, Version, BuildNumber | Out-File $info
Get-CimInstance Win32_VideoController | Format-List Name, DriverVersion, CurrentHorizontalResolution, CurrentVerticalResolution | Out-File -Append $info
[System.Windows.Forms.Screen]::AllScreens | Format-List DeviceName, Primary, Bounds, WorkingArea | Out-File -Append $info
Get-ItemProperty 'HKCU:\Control Panel\Desktop' -Name LogPixels, Win8DpiScaling -ErrorAction SilentlyContinue | Out-File -Append $info
Get-ItemProperty 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers' -ErrorAction SilentlyContinue | Out-File -Append $info

$env:CRISOL_FRAME_DEBUG = '1'
$env:CRISOL_FRAME_FIX = if ($NoFix) { '0' } else { '1' }
$env:CRISOL_FRAME_REPAINT = if ($NoRepaint) { '0' } else { '1' }
Remove-Item "$env:TEMP\crisol-frame.log" -ErrorAction SilentlyContinue
if (-not $Exe) {
  $Exe = Join-Path $here 'ferret-rs.exe'
  if (-not (Test-Path $Exe)) { $Exe = Join-Path $env:LOCALAPPDATA 'Ferret\ferret-rs.exe' }
  if (-not (Test-Path $Exe)) { $Exe = Join-Path $env:LOCALAPPDATA 'Programs\Ferret\ferret-rs.exe' }
}
if (-not (Test-Path $Exe)) { throw "No se encontro ferret-rs.exe ($Exe)" }
"exe=$Exe" | Out-File -Append $info
$p = Start-Process $Exe -ArgumentList "`"$here`"" -PassThru
$script:hwnd = [IntPtr]::Zero
for ($i = 0; $i -lt 60 -and $script:hwnd -eq [IntPtr]::Zero; $i++) {
  Start-Sleep -Milliseconds 500; $script:hwnd = [P]::Find($p.Id)
}
if ($script:hwnd -eq [IntPtr]::Zero) { throw 'La ventana de Ferret no aparecio' }
"dpi_ventana=$([P]::GetDpiForWindow($script:hwnd))" | Out-File -Append $info

Write-Host 'No toques el raton ni el teclado durante ~2 minutos...'
[P]::ShowWindow($script:hwnd, 9) | Out-Null   # SW_RESTORE
[P]::SetForegroundWindow($script:hwnd) | Out-Null
Start-Sleep 5
# Fit the restored window inside the work area so every edge is on screen.
$work = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
[P]::MoveWindow($script:hwnd, $work.Left + 20, $work.Top + 20, $work.Width - 40, $work.Height - 40, $true) | Out-Null
Start-Sleep 3; Test-Points '1-normal'; Test-TitleDrag '1-normal'
[P]::ShowWindow($script:hwnd, 3) | Out-Null   # SW_MAXIMIZE
Start-Sleep 3; Test-Points '2-maximizada'
[P]::ShowWindow($script:hwnd, 9) | Out-Null   # SW_RESTORE
Start-Sleep 3; Test-Points '3-normal-otra-vez'
# Everyday actions, captured BEFORE the mouse moves (no extra frame is triggered).
[P]::ShowWindow($script:hwnd, 6) | Out-Null; Start-Sleep 2      # SW_MINIMIZE
[P]::ShowWindow($script:hwnd, 9) | Out-Null; Start-Sleep 3      # restore from taskbar
Measure-Step '4-tras-minimizar-sin-mover' $null; Test-Points '4-tras-minimizar'
[P]::ShowWindow($script:hwnd, 3) | Out-Null; Start-Sleep 2
[P]::ShowWindow($script:hwnd, 6) | Out-Null; Start-Sleep 2
[P]::ShowWindow($script:hwnd, 9) | Out-Null; Start-Sleep 3      # back to maximized
Measure-Step '5-maximizada-tras-minimizar-sin-mover' $null; Test-Points '5-maximizada-tras-minimizar'
$sh = Start-Process notepad -PassThru; Start-Sleep 2           # focus goes elsewhere
[P]::SetForegroundWindow($script:hwnd) | Out-Null; Start-Sleep 2
Measure-Step '6-tras-cambiar-foco-sin-mover' $null; Test-Points '6-tras-cambiar-foco'
Stop-Process $sh -Force -ErrorAction SilentlyContinue

Stop-Process $p -Force

$results | Format-Table -AutoSize | Out-String -Width 300 | Out-File (Join-Path $out 'mediciones.txt')
$results | ConvertTo-Json | Out-File (Join-Path $out 'mediciones.json')
Copy-Item "$env:TEMP\crisol-frame.log" $out -ErrorAction SilentlyContinue
$zip = "$out.zip"
Compress-Archive -Path "$out\*" -DestinationPath $zip -Force
Write-Host ''
Write-Host "Listo. Envia este archivo: $zip"
