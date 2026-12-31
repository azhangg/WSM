# Assemble a self-contained distribution folder in .\dist
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$rel = Join-Path $root "target\release"
$dist = Join-Path $root "dist"

foreach ($f in @("wsm.exe", "wsm-host.exe", "wsm-test-child.exe")) {
    $src = Join-Path $rel $f
    if (-not (Test-Path $src)) {
        throw "缺少 $src，请先运行: cargo build --release -p wsm -p wsm-host -p wsm-test-child"
    }
}

if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Path $dist | Out-Null

Copy-Item (Join-Path $rel "wsm.exe") $dist
Copy-Item (Join-Path $rel "wsm-host.exe") $dist
New-Item -ItemType Directory -Path (Join-Path $dist "samples") -Force | Out-Null
Copy-Item (Join-Path $rel "wsm-test-child.exe") (Join-Path $dist "samples\wsm-test-child.exe") -Force
New-Item -ItemType Directory -Path (Join-Path $dist "assets\fonts") -Force | Out-Null
Copy-Item (Join-Path $root "assets\fonts\*") (Join-Path $dist "assets\fonts") -Force
Copy-Item (Join-Path $root "README.md") $dist -Force
Copy-Item (Join-Path $root "LICENSE") $dist -Force
if (Test-Path (Join-Path $root "docs")) {
    Copy-Item (Join-Path $root "docs") (Join-Path $dist "docs") -Recurse -Force
}
New-Item -ItemType Directory -Path (Join-Path $dist "scripts") -Force | Out-Null
Copy-Item (Join-Path $root "tools\ui_smoke.ps1") (Join-Path $dist "scripts") -Force -ErrorAction SilentlyContinue
Copy-Item (Join-Path $root "tools\ui_install_test.ps1") (Join-Path $dist "scripts") -Force -ErrorAction SilentlyContinue

$total = (Get-ChildItem $dist -Recurse -File | Measure-Object Length -Sum).Sum / 1MB
Write-Host ("dist 已生成: {0} ({1:N1} MB)" -f $dist, $total)
Get-ChildItem $dist | Select-Object Mode, Name, @{n = "MB"; e = { if ($_.PSIsContainer) { "" } else { "{0:N2}" -f ($_.Length / 1MB) } } } | Format-Table -AutoSize
