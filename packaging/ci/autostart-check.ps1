# CI check on Windows: setup --autostart writes a Run entry that starts disclaudew.exe from a path with
# spaces and a Start menu shortcut. The login start undoes a quit, the daemon reads the Claude config
# directory chosen at setup time, uninstall removes everything.
# It changes the real user setup, so run it only on disposable CI runners.
param([Parameter(Mandatory = $true)][string]$BinDir)
$ErrorActionPreference = 'Stop'
$work = Join-Path ([System.IO.Path]::GetTempPath()) ("disclaude autostart " + [guid]::NewGuid())
$install = Join-Path $work 'Program Dir'
New-Item -ItemType Directory -Force -Path $install | Out-Null
Copy-Item (Join-Path $BinDir 'disclaude.exe'), (Join-Path $BinDir 'disclaudew.exe') $install
$exe = Join-Path $install 'disclaude.exe'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

$env:CLAUDE_CONFIG_DIR = Join-Path $work 'custom claude'
$projects = Join-Path $env:CLAUDE_CONFIG_DIR 'projects\-p'
New-Item -ItemType Directory -Force -Path $projects | Out-Null
$ts = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
$line = '{"type":"assistant","requestId":"r","timestamp":"' + $ts + '","message":{"id":"m","model":"claude-opus-5-5","usage":{"input_tokens":2,"output_tokens":3}}}'
[System.IO.File]::WriteAllText((Join-Path $projects 's.jsonl'), $line + "`n")

foreach ($round in 1, 2) {
    & $exe setup --no-plugin --autostart
    if ($LASTEXITCODE -ne 0) { throw "setup failed in round $round" }
}
$run = (Get-ItemProperty $runKey).disclaude
$expected = '"' + (Join-Path $install 'disclaudew.exe') + '" start'
if ($run -ne $expected) { throw "unexpected Run entry: $run" }

$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'disclaude.lnk'
if (-not (Test-Path $shortcut)) { throw "missing Start menu shortcut $shortcut" }

& $exe quit
if ($LASTEXITCODE -ne 0) { throw 'quit failed' }
Get-Process disclaude, disclaudew -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
Remove-Item Env:\CLAUDE_CONFIG_DIR
Start-Process -FilePath (Join-Path $install 'disclaudew.exe') -ArgumentList 'start'

$ok = $false
for ($i = 0; $i -lt 50; $i++) {
    $status = & $exe status --json 2>$null
    if ($LASTEXITCODE -eq 0 -and ($status | Out-String | ConvertFrom-Json).tokensToday.total -eq 5) { $ok = $true; break }
    Start-Sleep -Milliseconds 200
}
if (-not $ok) { throw 'the autostarted daemon did not read the configured Claude directory' }
if (Get-Process disclaude, disclaudew -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 }) {
    throw 'the daemon opened a window'
}

& $exe uninstall --keep-plugin
& $exe status *> $null
if ($LASTEXITCODE -eq 0) { throw 'the daemon still runs after uninstall' }
if ((Get-ItemProperty $runKey).disclaude) { throw 'the Run entry is still there' }
if (Test-Path $shortcut) { throw 'the Start menu shortcut is still there' }
Write-Host 'autostart check passed'
# The last native call above is expected to fail; its exit code must not become the script's.
exit 0
