# The installed client must also run on machines without the VC redistributable.
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path $PSScriptRoot)
$oldFlags = $env:RUSTFLAGS
try {
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    python tools/paida-cargo.py build --release --locked --target x86_64-pc-windows-msvc --features bundled-media,software-preview
    if ($LASTEXITCODE) { throw "Windows build failed" }
    $vswhere = Join-Path "${env:ProgramFiles(x86)}" 'Microsoft Visual Studio\Installer\vswhere.exe'
    $tools = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe'
    $dumpbin = $tools | Select-Object -First 1
    if (-not $dumpbin) { throw "Missing MSVC dependency inspector" }
    $app = 'target/x86_64-pc-windows-msvc/release/paida.exe'
    $media = 'target/media-runtime/windows/media/bin'
    foreach ($file in @($app, "$media/ffmpeg.exe", "$media/ffprobe.exe")) {
        $info = & $dumpbin /NOLOGO /DEPENDENTS $file
        if ($LASTEXITCODE) { throw "Cannot inspect $file" }
        $info | Write-Host
        if ($info -match '^\s*(VCRUNTIME|MSVCP[0-9]|libwinpthread|libgcc|libstdc\+\+|libx264|zlib1|avcodec-|avformat-|avutil-).*\.dll\s*$') {
            throw "Unbundled runtime in $file"
        }
    }
    python tools/package-windows.py
    if ($LASTEXITCODE) { throw "Installer build failed" }
} finally {
    $env:RUSTFLAGS = $oldFlags
    Pop-Location
}
