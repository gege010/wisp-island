# The update path without a login: the public release can be read and
# downloaded anonymously, and the Update button's download and swap works.
$ErrorActionPreference = "Stop"
$fail = 0
function Check($ok, $what) {
    if ($ok) { Write-Host "ok   $what" } else { Write-Host "FAIL $what"; $script:fail = 1 }
}
$repo = "gege010/wisp-island"
$latest = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases/latest" -Headers @{ "User-Agent" = "Wisp" }
Check ($latest.tag_name -match '^v\d') "latest release readable without a login ($($latest.tag_name))"
# While a release is being built its files are not attached yet, so test
# against the newest release that already has wisp.exe.
$all = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases?per_page=20" -Headers @{ "User-Agent" = "Wisp" }
$rel = $all | Where-Object { -not $_.draft -and ($_.assets | Where-Object { $_.name -eq "wisp.exe" }) } | Select-Object -First 1
$urls = @($rel.assets | ForEach-Object { $_.browser_download_url })
$asset = $urls | Where-Object { $_.EndsWith("/wisp.exe") } | Select-Object -First 1
Check ($null -ne $asset) "a published release has wisp.exe ($($rel.tag_name))"
$old = $urls | Where-Object { $_.ToLower().EndsWith(".exe") } | Select-Object -First 1
Write-Host "     asset that Wisp 0.1.0 would pick there: $old"

$dir = Join-Path $env:RUNNER_TEMP "update-test"
New-Item -ItemType Directory -Force $dir | Out-Null
$probe = Join-Path $dir "probe.exe"
Invoke-WebRequest -Uri $asset -OutFile $probe -UseBasicParsing
Check ((Get-Item $probe).Length -gt 200000) "wisp.exe downloads without a login"

$exe = Join-Path $dir "wisp.exe"
Copy-Item target/release/wisp.exe $exe
$env:WISP_UPDATE_TEST = $asset
$out = (& $exe 2>&1 | Out-String).Trim(); Write-Host "     $out"
Remove-Item Env:WISP_UPDATE_TEST
Check (Test-Path (Join-Path $dir "wisp.old.exe")) "old copy set aside"
$v = (& $exe --version | Out-String).Trim()
Check ($v -eq "wisp $($rel.tag_name.TrimStart('v'))") "swapped wisp.exe runs as $v"
exit $fail
