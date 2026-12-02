# CI check for install.ps1: a wrong checksum must abort with nothing installed, a correct one installs both binaries.
$ErrorActionPreference = 'Stop'
$root = Join-Path ([System.IO.Path]::GetTempPath()) ("disclaude-install-test-" + [guid]::NewGuid())
$release = Join-Path $root 'release\download\v0.0.0'
$payload = Join-Path $root 'payload'
New-Item -ItemType Directory -Force -Path $release, $payload | Out-Null
'fake' | Set-Content (Join-Path $payload 'disclaude.exe')
'fake' | Set-Content (Join-Path $payload 'disclaudew.exe')
$zip = Join-Path $release 'disclaude-x86_64-pc-windows-msvc.zip'
Compress-Archive -Path (Join-Path $payload '*') -DestinationPath $zip

$env:DISCLAUDE_RELEASE_URL = ([System.Uri](Join-Path $root 'release')).AbsoluteUri
$env:DISCLAUDE_VERSION = 'v0.0.0'
$env:DISCLAUDE_NO_PATH = '1'
$script = Join-Path $PSScriptRoot 'install.ps1'

$env:DISCLAUDE_INSTALL_DIR = Join-Path $root 'bad'
"$('0' * 64)  disclaude-x86_64-pc-windows-msvc.zip" | Set-Content (Join-Path $release 'SHA256SUMS')
$failed = $false
try { & $script } catch { $failed = $true }
if (-not $failed) { throw 'install.ps1 accepted a wrong checksum' }
if (Test-Path $env:DISCLAUDE_INSTALL_DIR) { throw 'install.ps1 created the install directory despite a wrong checksum' }

$env:DISCLAUDE_INSTALL_DIR = Join-Path $root 'good'
$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
"$hash  disclaude-x86_64-pc-windows-msvc.zip" | Set-Content (Join-Path $release 'SHA256SUMS')
& $script
foreach ($exe in 'disclaude.exe', 'disclaudew.exe') {
    if (-not (Test-Path (Join-Path $env:DISCLAUDE_INSTALL_DIR $exe))) { throw "$exe was not installed" }
}
Remove-Item -Recurse -Force $root
Write-Host 'install.ps1 checks passed'
