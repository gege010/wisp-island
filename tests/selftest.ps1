# Runs the island's built-in self test (open, tabs, close, settings window)
# and prints its frame times and memory. Usage: pwsh tests/selftest.ps1 <wisp.exe>
param([string]$Exe)
$ErrorActionPreference = "Stop"
$data = Join-Path $env:RUNNER_TEMP "wisp-selftest"
New-Item -ItemType Directory -Force $data | Out-Null
'{"tour_done": true, "update_check": false, "weather": false}' | Set-Content (Join-Path $data "settings.json")
$err = Join-Path $env:RUNNER_TEMP "selftest-err.txt"
$out = Join-Path $env:RUNNER_TEMP "selftest-out.txt"
$env:WISP_SELFTEST = "1"
$p = Start-Process -FilePath $Exe -ArgumentList "--data-dir", $data, "--background" -PassThru -RedirectStandardError $err -RedirectStandardOutput $out
if (-not $p.WaitForExit(90000)) { Stop-Process -Id $p.Id; Write-Error "self test did not finish" }
Remove-Item Env:WISP_SELFTEST
$text = Get-Content $err -Raw
$text
if ($text -notmatch "idle again") { Write-Error "self test incomplete" }
Add-Type -AssemblyName System.Windows.Forms
"screen: $([System.Windows.Forms.Screen]::PrimaryScreen.Bounds)"
