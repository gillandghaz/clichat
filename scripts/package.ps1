# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 gillandghaz and Clichat contributors
#
# Builds the Windows setup file: dist\Clichat-Setup-<version>.exe
#
#   1. Clichat itself (release)
#   2. setup without a payload  -> the small uninstall.exe
#   3. setup carrying both      -> the file people download
#
# Run from anywhere: powershell -File native\scripts\package.ps1

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:Path += ";$env:USERPROFILE\.cargo\bin" }

function Invoke-Cargo([string[]]$CargoArgs) {
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo $($CargoArgs -join ' ') failed (exit $LASTEXITCODE)" }
}

# Link the C runtime into the executables, so they run on a fresh Windows
# without the Visual C++ Redistributable (VCRUNTIME140.dll).
$env:RUSTFLAGS = "-C target-feature=+crt-static"

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$work = Join-Path $root 'target\package'
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $work, $dist | Out-Null

Write-Host "1/3 Building Clichat $version"
Invoke-Cargo @('build', '--release', '-p', 'clichat')
Copy-Item target\release\clichat.exe "$work\Clichat.exe" -Force

Write-Host '2/3 Building the uninstaller'
Remove-Item Env:CLICHAT_PAYLOAD, Env:CLICHAT_UNINSTALLER -ErrorAction SilentlyContinue
Invoke-Cargo @('build', '--release', '-p', 'clichat-setup')
Copy-Item target\release\clichat-setup.exe "$work\uninstall.exe" -Force

Write-Host '3/3 Building the setup file'
$env:CLICHAT_PAYLOAD = "$work\Clichat.exe"
$env:CLICHAT_UNINSTALLER = "$work\uninstall.exe"
try {
    Invoke-Cargo @('build', '--release', '-p', 'clichat-setup')
} finally {
    Remove-Item Env:CLICHAT_PAYLOAD, Env:CLICHAT_UNINSTALLER -ErrorAction SilentlyContinue
}
$out = Join-Path $dist "Clichat-Setup-$version.exe"
Copy-Item target\release\clichat-setup.exe $out -Force

$mb = [math]::Round((Get-Item $out).Length / 1MB, 1)
Write-Host "Done: $out ($mb MB)"
