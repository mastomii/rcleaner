# Builds the release binary and both Windows downloads into dist\:
#   rusty-cleaner-<version>-setup.exe                  installer (Inno Setup 6)
#   rusty-cleaner-<version>-windows-x64-portable.zip   unzip and run; data stays in its data\ folder
#   SHA256SUMS.txt                                     checksums of both
# Usage: powershell -ExecutionPolicy Bypass -File packaging\package.ps1 [-SkipBuild] [-NoInstaller]

param([switch]$SkipBuild, [switch]$NoInstaller)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $SkipBuild) { cargo build --release --locked; if ($LASTEXITCODE) { exit $LASTEXITCODE } }
$exe = Join-Path $root "target\release\rusty-cleaner.exe"
$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force $dist | Out-Null
Get-ChildItem $dist -File | Where-Object { $_.Name -like "rusty-cleaner-*" -or $_.Name -eq "SHA256SUMS.txt" } | Remove-Item -Force

# Portable zip: the exe, an empty data\ folder (which switches Rusty Cleaner to portable mode) and licenses.
$stage = Join-Path $dist "Rusty Cleaner"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force (Join-Path $stage "data") | Out-Null
Copy-Item $exe (Join-Path $stage "Rusty Cleaner.exe")
Copy-Item LICENSE (Join-Path $stage "LICENSE.txt")
Copy-Item assets\fonts\LICENSES.txt (Join-Path $stage "FONT-LICENSES.txt")
Set-Content -Encoding utf8 (Join-Path $stage "data\README.txt") @"
Rusty Cleaner keeps its settings, history and registry backups in this folder while it exists,
so the whole folder can be moved or carried on a USB drive. Delete this folder to use
%APPDATA%\Rusty Cleaner instead.
"@
$zip = Join-Path $dist "rusty-cleaner-$version-windows-x64-portable.zip"
Compress-Archive -Path $stage -DestinationPath $zip -CompressionLevel Optimal
Remove-Item -Recurse -Force $stage

# Installer.
if (-not $NoInstaller) {
    $iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $iscc) { throw "Inno Setup 6 not found. Install it with: winget install --id JRSoftware.InnoSetup -e   (or run with -NoInstaller)" }
    & $iscc /Q "/DAppVersion=$version" "/DExe=$exe" "/DOutDir=$dist" packaging\rusty-cleaner.iss
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}

Get-ChildItem $dist -File | Where-Object Name -like "rusty-cleaner-*" | ForEach-Object {
    $hash = (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower()
    "{0}  {1}" -f $hash, $_.Name
} | Set-Content -Encoding ascii (Join-Path $dist "SHA256SUMS.txt")
Get-ChildItem $dist -File | Format-Table Name, @{n = "MB"; e = { [math]::Round($_.Length / 1MB, 1) } }
