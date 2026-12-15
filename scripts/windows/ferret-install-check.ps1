# Read-only report of every trace a Ferret install leaves (see LEEME-frame-debug.txt):
# Start menu shortcuts, Desktop shortcuts, Settings > Apps entries, Windows Installer products,
# and ferret-rs.exe copies. With -Msi it also installs that MSI with a full log.
# Writes ferret-install-*.txt.
param([string]$Msi)
$ErrorActionPreference = 'Continue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$out = Join-Path $here "ferret-install-$(Get-Date -Format 'yyyyMMdd-HHmmss').txt"
function Say($text) { $text | Tee-Object -Append $out | Write-Host }

Say "== Usuario: $env:USERNAME  admin=$(([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators'))"
Say "== Windows: $((Get-CimInstance Win32_OperatingSystem).Caption) $((Get-CimInstance Win32_OperatingSystem).Version)"
if ($Msi) {
  $log = Join-Path $here 'ferret-msi-install.log'
  Say "== Instalando $Msi (log: $log)"
  $p = Start-Process msiexec -ArgumentList '/i', "`"$Msi`"", '/l*v', "`"$log`"" -Wait -PassThru
  Say "msiexec exit=$($p.ExitCode)"
  Start-Sleep 5
}
Say '== Accesos en el menu Inicio y Escritorio'
$menus = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs", "$env:ProgramData\Microsoft\Windows\Start Menu\Programs", "$env:USERPROFILE\Desktop", "$env:PUBLIC\Desktop"
$ws = New-Object -ComObject WScript.Shell
Get-ChildItem $menus -Recurse -Filter *.lnk -ErrorAction SilentlyContinue | Where-Object Name -like '*Ferret*' | ForEach-Object {
  $sc = $ws.CreateShortcut($_.FullName)
  Say "$($_.FullName) -> '$($sc.TargetPath)' existe=$(Test-Path $sc.TargetPath)"
}
Say '== Get-StartApps'
Get-StartApps | Where-Object Name -like '*Ferret*' | ForEach-Object { Say "$($_.Name) = $($_.AppID)" }
Say '== Configuracion > Aplicaciones (registro Uninstall)'
'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' | ForEach-Object {
  Get-ItemProperty $_ -ErrorAction SilentlyContinue | Where-Object DisplayName -like '*Ferret*' | ForEach-Object {
    Say "$($_.PSPath -replace '.*::','') name=$($_.DisplayName) version=$($_.DisplayVersion) location=$($_.InstallLocation) SystemComponent=$($_.SystemComponent)"
  }
}
Say '== Productos de Windows Installer'
$installer = New-Object -ComObject WindowsInstaller.Installer
foreach ($product in @($installer.ProductsEx('', '', 7))) {
  $name = try { $product.InstallProperty('ProductName') } catch { '' }
  if ($name -like '*Ferret*') {
    $loc = try { $product.InstallProperty('InstallLocation') } catch { '' }
    $ver = try { $product.InstallProperty('VersionString') } catch { '' }
    Say "$($product.ProductCode) context=$($product.Context) version=$ver location=$loc"
  }
}
Say '== Copias de ferret-rs.exe'
"$env:LOCALAPPDATA\Ferret", "$env:LOCALAPPDATA\Programs", $env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:USERPROFILE | ForEach-Object {
  Get-ChildItem $_ -Recurse -Filter ferret-rs.exe -ErrorAction SilentlyContinue -Depth 4 | ForEach-Object {
    Say "$($_.FullName) $($_.LastWriteTime) $($_.Length) bytes"
  }
}
Say "== Listo. Envia $out$(if ($Msi) { ' y ferret-msi-install.log' })"
