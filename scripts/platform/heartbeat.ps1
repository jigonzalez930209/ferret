# Tells GitHub how far the installer check got, as statuses of the commit. Sometimes the
# machine of the test stops answering and leaves no log: the statuses stay.
#   gh api repos/<owner>/<repo>/commits/<sha>/statuses
param([string] $Trace, [string] $Name)
$url = "https://api.github.com/repos/$env:GITHUB_REPOSITORY/statuses/$env:GITHUB_SHA"
$headers = @{ Authorization = "Bearer $env:GH_TOKEN"; Accept = 'application/vnd.github+json' }
$last = ''; $beat = 0; $sent = [DateTime]::MinValue
while ($true) {
  $now = [DateTime]::UtcNow
  $mark = ''
  try { $mark = [string](Get-Content $Trace -Tail 1 -ErrorAction Stop) } catch {}
  if ($mark -ne $last -or ($now - $sent).TotalSeconds -ge 20) {
    $beat++
    [GC]::Collect()
    $gc = [GC]::GetGCMemoryInfo()
    $free = [int](($gc.TotalAvailableMemoryBytes - $gc.MemoryLoadBytes) / 1MB)
    $ferret = (Get-Process ferret-rs -ErrorAction SilentlyContinue | ForEach-Object { "$([int]($_.WorkingSet64 / 1MB))MB/$([int]$_.CPU)s" }) -join ','
    $text = "#$beat $($now.ToString('HH:mm:ss')) free=${free}MB ferret=$ferret | $mark"
    if ($text.Length -gt 139) { $text = $text.Substring(0, 139) }
    $body = @{ state = 'success'; context = $Name; description = $text } | ConvertTo-Json
    try { Invoke-RestMethod $url -Method Post -Headers $headers -Body $body -ContentType 'application/json' -TimeoutSec 10 | Out-Null } catch {}
    $last = $mark; $sent = $now
  }
  Start-Sleep -Milliseconds 700
}
