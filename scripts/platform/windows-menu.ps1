# Tries the menu of other programs: adds one entry to the menu of Windows, asks Ferret for
# the menu of a file, runs that entry and looks for what it did. For the machines of the CI.
param([Parameter(Mandatory)][string]$Ferret)
$ErrorActionPreference = 'Stop'
$work = Join-Path $env:RUNNER_TEMP 'menu'
New-Item -ItemType Directory -Force $work | Out-Null
$file = "$work\a file.txt"
$done = "$work\done.txt"
Set-Content -LiteralPath $file 'x'
Remove-Item $done -ErrorAction SilentlyContinue

# `*` is a name here, not a pattern: the classes of all files.
$classes = [Microsoft.Win32.Registry]::CurrentUser
$key = 'Software\Classes\*\shell\FerretTry'
$entry = $classes.CreateSubKey($key)
$entry.SetValue('', 'Tried by &Ferret')
$entry.CreateSubKey('command').SetValue('', "cmd.exe /c copy `"%1`" `"$done`"")

try {
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = (Resolve-Path $Ferret).Path
    $start.Arguments = '--shell-menu'
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.StandardOutputEncoding = [Text.Encoding]::UTF8
    $start.RedirectStandardError = $true
    # Without the mark of UTF-8 at the start, that Windows PowerShell would add: Ferret
    # writes none.
    [Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
    $menu = [System.Diagnostics.Process]::Start($start)
    $errors = $menu.StandardError.ReadToEndAsync()
    $menu.StandardInput.WriteLine((@{ paths = @($file) } | ConvertTo-Json -Compress))
    $menu.StandardInput.Flush()
    $read = $menu.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(30000)) { $menu.Kill(); throw 'no answer in 30 s' }
    if (-not $read.Result) {
        $menu.WaitForExit(5000) | Out-Null
        throw "it left without answering, code $($menu.ExitCode): $($errors.Result)"
    }
    Write-Host $read.Result
    $answer = $read.Result | ConvertFrom-Json
    $mine = $answer.items | Where-Object { $_.label -eq 'Tried by &Ferret' }
    if (-not $mine) { throw 'the entry added to Windows is not in the answer' }
    $menu.StandardInput.WriteLine((@{ run = $mine.id } | ConvertTo-Json -Compress))
    $menu.StandardInput.Flush()
    if (-not $menu.WaitForExit(30000)) { $menu.Kill(); throw 'it did not leave after running' }
    for ($i = 0; $i -lt 100 -and -not (Test-Path $done); $i++) { Start-Sleep -Milliseconds 100 }
    if (-not (Test-Path $done)) { throw 'the entry was not run' }
    Write-Host 'the menu of other programs works'
} finally {
    $classes.DeleteSubKeyTree($key, $false)
}
