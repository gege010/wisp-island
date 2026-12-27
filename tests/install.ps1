# Waits only for the started process itself (Start-Process -Wait would also
# wait for the island it launches).
# Installs, launches, upgrades over a running copy, and uninstalls Wisp.
# Usage: pwsh tests/install.ps1 <path to wisp.exe>
param([string]$Exe)
$ErrorActionPreference = "Stop"
function Check($ok, $what) { if ($ok) { "ok   $what" } else { Write-Error "FAIL $what" } }
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class W2 {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
}
"@
function IslandUp {
  foreach ($q in Get-Process wisp -ErrorAction SilentlyContinue) {
    $c = New-Object System.Text.StringBuilder 64
    [void][W2]::GetClassName($q.MainWindowHandle, $c, 64)
    if ($c.ToString() -eq "WispIslandHost") { return $q }
  }
  return $null
}
$dl = Join-Path $env:RUNNER_TEMP "download"
New-Item -ItemType Directory -Force $dl | Out-Null
$setup = Join-Path $dl "wisp-setup.exe"
Copy-Item $Exe $setup
$dir = Join-Path $env:LOCALAPPDATA "Programs\Wisp"
$installed = Join-Path $dir "wisp.exe"
$lnk = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Wisp.lnk"
$un = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Wisp"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value

# Fresh install
(Start-Process $setup -ArgumentList "--quiet", "--autostart" -PassThru).WaitForExit()
Check (Test-Path $installed) "wisp.exe installed in $dir"
Check (Test-Path $lnk) "Start Menu shortcut"
$entry = Get-ItemProperty $un -ErrorAction SilentlyContinue
Check ($entry.DisplayVersion -eq $version) "Apps entry shows version $version"
Check ($entry.UninstallString -like "*--uninstall*") "Apps entry has an uninstall command"
Check ((Get-ItemProperty $run -ErrorAction SilentlyContinue).Wisp -like "*--background*") "starts with Windows"

# Launch
Start-Process $installed -ArgumentList "--background"
Start-Sleep -Seconds 6
$first = IslandUp
Check ($first -ne $null) "installed copy shows the island"

# Upgrade over the running copy
(Start-Process $setup -ArgumentList "--quiet", "--launch" -PassThru).WaitForExit()
Start-Sleep -Seconds 6
Check ($first.HasExited) "running copy was closed for the upgrade"
$second = IslandUp
Check ($second -ne $null -and $second.Id -ne $first.Id) "upgraded copy is running"
Check ((Get-ItemProperty $run -ErrorAction SilentlyContinue).Wisp -like "*--background*") "upgrade kept start with Windows"

# Uninstall
(Start-Process $installed -ArgumentList "--uninstall", "--quiet" -PassThru).WaitForExit()
Start-Sleep -Seconds 6
Check ((IslandUp) -eq $null) "island closed"
Check (-not (Test-Path $installed)) "wisp.exe removed"
Check (-not (Test-Path $dir)) "install folder removed"
Check (-not (Test-Path $lnk)) "shortcut removed"
Check (-not (Test-Path $un)) "Apps entry removed"
Check ($null -eq (Get-ItemProperty $run -ErrorAction SilentlyContinue).Wisp) "start with Windows removed"
"install test: PASS"
