# Installs disclaude.exe and disclaudew.exe from a GitHub release after checking SHA256SUMS.
#   irm https://raw.githubusercontent.com/XSaitoKung2X/disclaude/main/packaging/install.ps1 | iex
# Environment:
#   DISCLAUDE_VERSION      release tag such as v0.1.0 (default: latest)
#   DISCLAUDE_INSTALL_DIR  target directory (default: %LOCALAPPDATA%\disclaude)
#   DISCLAUDE_RELEASE_URL  base URL of the releases (default: GitHub)
#   DISCLAUDE_NO_PATH      set to 1 to leave the user PATH alone
$ErrorActionPreference = 'Stop'

$repoUrl = if ($env:DISCLAUDE_RELEASE_URL) { $env:DISCLAUDE_RELEASE_URL } else { 'https://github.com/XSaitoKung2X/disclaude/releases' }
$version = if ($env:DISCLAUDE_VERSION) { $env:DISCLAUDE_VERSION } else { 'latest' }
$installDir = if ($env:DISCLAUDE_INSTALL_DIR) { $env:DISCLAUDE_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'disclaude' }

$arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
if ($arch -ne 'X64') { throw "disclaude install: unsupported CPU $arch (only x86_64 builds exist for Windows)" }
$asset = 'disclaude-x86_64-pc-windows-msvc.zip'
$base = if ($version -eq 'latest') { "$repoUrl/latest/download" } else { "$repoUrl/download/$version" }

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("disclaude-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Write-Host "Downloading $asset ($version)"
    Invoke-WebRequest -UseBasicParsing -Uri "$base/$asset" -OutFile (Join-Path $tmp $asset)
    Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile (Join-Path $tmp 'SHA256SUMS')

    $expected = $null
    foreach ($line in Get-Content (Join-Path $tmp 'SHA256SUMS')) {
        $parts = $line -split '\s+', 2
        if ($parts.Count -eq 2 -and $parts[1].TrimStart('*') -eq $asset) { $expected = $parts[0].ToLowerInvariant() }
    }
    if (-not $expected) { throw "disclaude install: SHA256SUMS has no entry for $asset" }
    $actual = (Get-FileHash -Algorithm SHA256 (Join-Path $tmp $asset)).Hash.ToLowerInvariant()
    if ($expected -ne $actual) { throw "disclaude install: checksum mismatch for $asset, nothing was installed" }

    $extract = Join-Path $tmp 'extract'
    Expand-Archive -Path (Join-Path $tmp $asset) -DestinationPath $extract
    foreach ($exe in 'disclaude.exe', 'disclaudew.exe') {
        if (-not (Test-Path (Join-Path $extract $exe))) { throw "disclaude install: the archive does not contain $exe" }
    }

    New-Item -ItemType Directory -Force -Path $installDir | Out-Null
    foreach ($exe in 'disclaude.exe', 'disclaudew.exe') {
        Copy-Item -Force (Join-Path $extract $exe) (Join-Path $installDir $exe)
    }
    Write-Host "Installed $installDir\disclaude.exe"

    if ($env:DISCLAUDE_NO_PATH -ne '1') {
        $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        $entries = if ($userPath) { $userPath -split ';' } else { @() }
        if ($entries -notcontains $installDir) {
            [Environment]::SetEnvironmentVariable('Path', (($entries + $installDir) -join ';').Trim(';'), 'User')
            Write-Host "Added $installDir to your user PATH. Open a new terminal before you start Claude Code."
        }
    }
    Write-Host "Next: run 'disclaude setup' (add --statusline for plan limits)."
}
finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
