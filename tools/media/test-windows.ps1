$ErrorActionPreference = 'Stop'
$package = Get-ChildItem "$PSScriptRoot/../../dist/Paida-Setup-*-x64.exe" | Select-Object -First 1
if (-not $package) { throw "Missing setup executable" }
if ($env:RUNNER_ENVIRONMENT -ne "github-hosted") { throw "For disposable GitHub-hosted Windows runners only" }
$exe = Join-Path $env:LOCALAPPDATA "Programs\Paida\Paida.exe"
if (Test-Path $exe) { throw "Installer target already present" }
$check = Join-Path $PSScriptRoot 'verify.py'
$evidence = Join-Path $PSScriptRoot '../../evidence'
New-Item -Type Directory -Force -Path $evidence | Out-Null
# Resolve the test driver once. WindowsApps may also advertise an alias.
$python = Get-Command python.exe -CommandType Application | Select-Object -First 1 -ExpandProperty Source
if (!$python -or !(Test-Path -LiteralPath $python)) { throw "Missing test driver" }
$hostTools = @(Get-Command ffmpeg.exe,ffprobe.exe -CommandType Application -ErrorAction SilentlyContinue)
Write-Host "External tools visible before restricting the environment: $($hostTools.Count)"
$env:Path = "$env:SystemRoot\System32;$env:SystemRoot"
if (Get-Command ffmpeg.exe,ffprobe.exe -ErrorAction SilentlyContinue) { throw "Media utilities on clean PATH" }
$install = Start-Process -FilePath $package.FullName -ArgumentList '/S' -Wait -PassThru
if ($install.ExitCode -ne 0 -or !(Test-Path $exe)) { throw "Installer failed $($install.ExitCode)" }
$dir = Split-Path $exe
$repoRoot = (Resolve-Path "$PSScriptRoot/../..").Path
$noticeCheck = Join-Path $PSScriptRoot 'check-notices.py'
& $python -X utf8 $noticeCheck --platform windows --root $dir --source-root $repoRoot --evidence "$evidence/notices-windows.json"
if ($LASTEXITCODE) { throw 'Installed notices or controls verification failed' }
$client = Join-Path $PSScriptRoot '../check-service.py'
& $python $client $exe --desktop --media --evidence "$evidence/mcp-windows.json"
if ($LASTEXITCODE) { throw 'Packaged MCP process failed' }
$directorCheck = Join-Path $PSScriptRoot '../check-installed-director.py'
& $python -B -X utf8 $directorCheck $exe --evidence "$evidence/director-windows.json"
if ($LASTEXITCODE) { throw 'Packaged audio and director checks failed' }
& $python $client $exe --live --media --evidence "$evidence/mcp-windows-live.json"
if ($LASTEXITCODE) { throw 'Live MCP commands failed' }
$contract = Join-Path $PSScriptRoot '../check-generation.py'
& $python $contract $exe --desktop --evidence "$evidence/generation-windows.json"
if ($LASTEXITCODE) { throw 'Installed generation service contract failed' }
& $python $contract $exe --live --evidence "$evidence/generation-windows-live.json"
if ($LASTEXITCODE) { throw 'Live generation service contract failed' }
$before = Get-FileHash "$dir\media\bin\ffmpeg.exe"
& $python $check $exe "$evidence\windows.json" --window
if ($LASTEXITCODE) { throw 'Installed media test failed' }
& $python $check $exe "$evidence\windows-cpu.json" --window --cpu
if ($LASTEXITCODE) { throw 'Installed CPU media test failed' }
# The hosted runner has only the Basic Render Driver. Both unconfigured
# launch and the manual CPU launcher must present actual decoded pictures.
foreach ($mode in 'windows', 'windows-cpu') {
    $report = Get-Content -Raw "$evidence\$mode.json" | ConvertFrom-Json
    foreach ($shot in $report.window.shots) {
        if ([int]$shot.cpu_pictures -lt 4) { throw "No SDR frames in $mode" }
    }
    if ([int]$report.handoff.inspection.cpu_pictures -lt 1) { throw "No CPU handoff in $mode" }
}
& $python -X utf8 "$PSScriptRoot/../studio11_fixture.py" $exe --evidence "$evidence/live-candidates.json"
if ($LASTEXITCODE) { throw 'Installed two-candidate playback failed' }
& $python -X utf8 "$PSScriptRoot/../check-pilot-loopback.py" $exe --live --evidence "$evidence/pilot-live.json"
if ($LASTEXITCODE) { throw 'Installed generation loopback failed' }
# An in-place reinstallation should also restore an interrupted tools copy.
$other = New-Item -ItemType Directory -Path "$env:RUNNER_TEMP\outside helpers"
Move-Item "$dir\media\bin\ffprobe.exe" "$other\ffprobe.exe"
$env:PAIDA_FFMPEG_DIR = $other.FullName
$missing = Join-Path $env:RUNNER_TEMP 'missing.json'
$negative = Start-Process -FilePath $exe -ArgumentList '--check-media', ('"' + $missing + '"') -Wait -PassThru
if ($negative.ExitCode -ne 1 -or (Get-Content -Raw $missing | ConvertFrom-Json).error -ne '内置 ffprobe 缺失或损坏，请重新安装拍嗒') {
    throw 'Missing helper was not diagnosed correctly'
}
$repair = Start-Process -FilePath $package.FullName -ArgumentList '/S' -Wait -PassThru
if ($repair.ExitCode -ne 0 -or !(Test-Path "$dir\media\bin\ffprobe.exe")) { throw 'Repair failed' }
if ($before.Hash -ne (Get-FileHash "$dir\media\bin\ffmpeg.exe").Hash) { throw 'Unstable install' }
& $python $check $exe "$evidence\windows-repair.json"
if ($LASTEXITCODE) { throw 'Repaired media test failed' }
# An unrelated file inside the install folder must survive the uninstall.
$userFile = Join-Path $dir '我的素材.txt'
Set-Content -LiteralPath $userFile -Value 'keep me'
$uninstall = Start-Process -FilePath "$dir\Uninstall.exe" -ArgumentList '/S' -PassThru -Wait
for ($attempt = 0; ($attempt -lt 40) -and (Test-Path $exe); $attempt++) { Start-Sleep -Milliseconds 250 }
if ($uninstall.ExitCode -ne 0 -or (Test-Path $exe)) { throw 'Uninstall failed' }
if ((Get-Content -LiteralPath $userFile) -ne 'keep me') { throw 'Uninstall removed user data' }
if (Test-Path "$dir\media\bin\ffmpeg.exe") { throw 'Helper left behind' }
foreach ($removed in @("$dir\Rune-LICENSE.txt", "$dir\notices", "$dir\Software-preview.cmd", "$dir\README.md")) {
    if (Test-Path -LiteralPath $removed) { throw "Package file left behind after uninstall: $removed" }
}
$portable = Join-Path $env:RUNNER_TEMP "拍嗒 portable"
Expand-Archive -LiteralPath "$PSScriptRoot/../../dist/Paida-win-x64.zip" -DestinationPath $portable
& $python -X utf8 $noticeCheck --platform windows --root $portable --source-root $repoRoot --evidence "$evidence/notices-windows-portable.json"
if ($LASTEXITCODE) { throw 'Portable notices or controls verification failed' }
& $python $check "$portable\Paida.exe" "$evidence\windows-portable.json"
if ($LASTEXITCODE) { throw 'Portable media test failed' }
& $python -B -X utf8 $directorCheck "$portable\Paida.exe" --evidence "$evidence/director-windows-portable.json"
if ($LASTEXITCODE) { throw 'Portable audio and director checks failed' }
@{
    firstInstall=$true
    hiddenHostTools=$hostTools.Count
    pathOnlySystem=$true
    missingHelperDetected=$true
    repair=$true
    uninstall=$true
    userFilesKept=$true
    portable=$true
} | ConvertTo-Json | Set-Content "$evidence\setup.json" -Encoding utf8
