$ErrorActionPreference='Stop'
Push-Location (Join-Path $PSScriptRoot '..')
$previous=$env:CARGO_ENCODED_RUSTFLAGS
try {
    $env:CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/user"+[char]31+"--remap-path-prefix=$PWD=/thumbforge"
    $iscc=Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'
    if(!(Test-Path $iscc)){$iscc=(Get-Command ISCC.exe).Source}
    & .\tools\get-pdfium.ps1
    & .\cargo.cmd fetch --locked --quiet
    if($LASTEXITCODE){throw 'Dependency download failed'}
    & .\cargo.cmd build --release --locked --quiet
    if($LASTEXITCODE){throw 'Build failed'}
    & .\cargo.cmd test --release --locked --quiet
    if($LASTEXITCODE){throw 'Tests failed'}
    & .\tools\notices.ps1
    & $iscc /Q .\installer\ThumbForge.iss
    if($LASTEXITCODE){throw 'Installer compilation failed'}
    Get-FileHash .\dist\ThumbForge-Setup-x64.exe
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS=$previous
    Pop-Location
}
