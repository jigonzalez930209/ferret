# How long Ferret and the Explorer take to open a folder: from starting them until they stop
# working. As scripts/desktop/window-times.py does on Linux.
#
#   powershell -ExecutionPolicy Bypass -File scripts\platform\windows-window-times.ps1 <ferret-rs.exe>
#
# It opens and closes windows of folders: not on a computer in use.
param([string]$Ferret)
$ErrorActionPreference = 'Stop'

$work = Join-Path ([IO.Path]::GetTempPath()) "ferret-times-$PID"
New-Item -ItemType Directory -Force "$work\ferret-portable-data" | Out-Null
Copy-Item $Ferret "$work\ferret-rs.exe"
Set-Content "$work\ferret-portable-data\settings.toml" 'welcomed = true'

# Processor seconds and memory of the processes of that name.
function Taken($name) {
    $all = @(Get-Process -Name $name -ErrorAction SilentlyContinue)
    [pscustomobject]@{
        Cpu = ($all | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum
        Memory = ($all | Measure-Object WorkingSet64 -Sum).Sum
    }
}
function Close-Folders {
    # The windows of folders only: the Explorer that draws the desktop stays.
    @((New-Object -ComObject Shell.Application).Windows()) | ForEach-Object { $_.Quit() }
    Get-Process ferret-rs -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "$work\ferret-rs.exe" } |
        ForEach-Object { $_.Kill(); $_.WaitForExit() }
    Start-Sleep -Seconds 3
}
function Once($name, $start) {
    Close-Folders
    $before = Taken $name
    $clock = [Diagnostics.Stopwatch]::StartNew()
    & $start
    $samples = @(, @(0.0, 0.0))
    $busy = 0.0; $most = 0; $seen = 0.0
    # Idle: two seconds with less than 5 % of one processor.
    while ($clock.Elapsed.TotalSeconds -lt 180) {
        $now = $clock.Elapsed.TotalSeconds
        $got = Taken $name
        $seen = [Math]::Max($seen, $got.Cpu - $before.Cpu)
        $most = [Math]::Max($most, $got.Memory - $before.Memory)
        $samples += , @($now, $seen)
        $old = 0.0
        for ($i = $samples.Count - 1; $i -ge 0; $i--) {
            if ($now - $samples[$i][0] -ge 0.5) { $old = $samples[$i][1]; break }
        }
        if ($seen - $old -gt 0.025) { $busy = $now }
        if ($seen -and $now - $busy -ge 2) { return @($busy, ($most / 1MB)) }
        Start-Sleep -Milliseconds 50
    }
    throw "$name did not get quiet"
}
function Median($values) { ($values | Sort-Object)[1] }

try {
    '| Files | Program | Until quiet | Memory added |'
    '|---|---|---|---|'
    foreach ($count in 1000, 100000) {
        $folder = "$work\$count"
        New-Item -ItemType Directory $folder | Out-Null
        foreach ($i in 1..$count) { [IO.File]::Create("$folder\file $i.txt").Dispose() }
        foreach ($one in @(
                @{ Title = 'Ferret'; Name = 'ferret-rs'; Start = { Start-Process "$work\ferret-rs.exe" "`"$folder`"" } },
                @{ Title = 'Explorer'; Name = 'explorer'; Start = { Start-Process explorer.exe "`"$folder`"" } })) {
            try {
                $runs = @(1..3 | ForEach-Object { , (Once $one.Name $one.Start) })
                '| {0} | {1} | {2:N2} s | {3:N0} MB |' -f $count, $one.Title,
                    (Median ($runs | ForEach-Object { $_[0] })), (Median ($runs | ForEach-Object { $_[1] }))
            } catch {
                "| $count | $($one.Title) | $_ | |"
            }
        }
    }
} finally {
    Close-Folders
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
