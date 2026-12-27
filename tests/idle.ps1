# Starts the real island, lets it settle, then samples its memory and CPU.
# Usage: pwsh tests/idle.ps1 <path to wisp.exe>
param([string]$Exe)
$ErrorActionPreference = "Stop"
$data = Join-Path $env:RUNNER_TEMP "wisp-idle"
New-Item -ItemType Directory -Force $data | Out-Null
'{"tour_done": true, "update_check": false, "weather": false}' | Set-Content (Join-Path $data "settings.json")
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class W {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$out = Join-Path $env:RUNNER_TEMP "wisp-out.txt"
$err = Join-Path $env:RUNNER_TEMP "wisp-err.txt"
$env:WISP_TRACE = "1"
$p = Start-Process -FilePath $Exe -ArgumentList "--data-dir", $data, "--background" -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
Start-Sleep -Seconds 25
if ($p.HasExited) {
  "wisp exited with code $($p.ExitCode)"
  Get-Content $out, $err -ErrorAction SilentlyContinue
  Get-Content (Join-Path $data "crash.log") -ErrorAction SilentlyContinue
  Write-Error "wisp is not running"
}
$h = (Get-Process -Id $p.Id).MainWindowHandle
$cls = New-Object System.Text.StringBuilder 64
[void][W]::GetClassName($h, $cls, 64)
$r = New-Object W+RECT
[void][W]::GetWindowRect($h, [ref]$r)
"window: class=$cls handle=$h visible=$([W]::IsWindowVisible($h)) rect=$($r.Left),$($r.Top),$($r.Right),$($r.Bottom)"
Get-Content $out, $err -ErrorAction SilentlyContinue
if ($h -eq [IntPtr]::Zero -or $cls.ToString() -ne "WispIslandHost") {
  Get-Process -Id $p.Id | Format-List Id, Responding, MainWindowHandle, Threads, SessionId | Out-String | Write-Output
  Write-Error "island window not found"
}
# Screenshot of the top of the primary screen, as evidence the island drew.
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $b.Width, 160
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
$bmp.Save((Join-Path $env:RUNNER_TEMP "island.png"))
$cpu0 = (Get-Process -Id $p.Id).TotalProcessorTime
$t0 = Get-Date
$rows = @()
for ($i = 0; $i -lt 15; $i++) {
  $q = Get-Process -Id $p.Id
  $rows += [pscustomobject]@{ sample = $i; private_mb = [math]::Round($q.PrivateMemorySize64 / 1MB, 2); working_set_mb = [math]::Round($q.WorkingSet64 / 1MB, 2); threads = $q.Threads.Count }
  Start-Sleep -Seconds 2
}
$q = Get-Process -Id $p.Id
$cpu = ($q.TotalProcessorTime - $cpu0).TotalMilliseconds / ((Get-Date) - $t0).TotalMilliseconds * 100 / [Environment]::ProcessorCount
$rows | Format-Table -AutoSize | Out-String | Write-Output
"cpu_percent_of_machine: $([math]::Round($cpu, 3))"
"private_mb_median: $(($rows.private_mb | Sort-Object)[7])"
"working_set_mb_median: $(($rows.working_set_mb | Sort-Object)[7])"
# Task Manager's Memory column is the private working set.
try {
  $name = (Get-Process -Id $p.Id).ProcessName
  $pws = (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $_.IDProcess -eq $p.Id }).WorkingSetPrivate
  "task_manager_memory_mb: $([math]::Round($pws / 1MB, 2))"
} catch { "task_manager_memory_mb: unavailable ($_)" }
Stop-Process -Id $p.Id
