param(
    [ValidatePattern('^[A-Fa-f0-9]{40}$')][string]$SigningThumbprint,
    [uri]$TimestampServer='http://timestamp.digicert.com'
)
$ErrorActionPreference='Stop'
Push-Location (Join-Path $PSScriptRoot '..')
$previous=$env:CARGO_ENCODED_RUSTFLAGS
try {
    if($SigningThumbprint){
        $cert=Get-Item -LiteralPath "Cert:\CurrentUser\My\$SigningThumbprint" -CodeSigningCert -ErrorAction Stop
        if(!$cert -or !$cert.HasPrivateKey -or $cert.NotAfter -le (Get-Date) -or $cert.NotBefore -gt (Get-Date)){
            throw 'Signing requires a current code signing certificate with its private key.'
        }
        if(!$TimestampServer.IsAbsoluteUri -or $TimestampServer.Scheme -notin 'http','https'){
            throw 'Invalid timestamp server'
        }
        $signTool=(Get-Command signtool.exe -ErrorAction SilentlyContinue).Source
        if(!$signTool){
            $signTool=(Get-Item "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
                Sort-Object FullName -Descending | Select-Object -First 1).FullName
        }
        if(!$signTool){throw 'Install Windows SDK SignTool to sign this build.'}
    }
    $env:CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/user"+[char]31+"--remap-path-prefix=$PWD=/thumbforge"
    $iscc=Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'
    if(!(Test-Path $iscc)){$iscc=(Get-Command ISCC.exe).Source}
    & .\tools\get-pdfium.ps1
    & .\cargo.cmd fetch --locked --quiet
    if($LASTEXITCODE){throw 'Dependency download failed'}
    & .\cargo.cmd build --release --locked --quiet
    if($LASTEXITCODE){throw 'Build failed'}
    & .\cargo.cmd test --release --locked --lib --bins --tests --quiet
    if($LASTEXITCODE){throw 'Tests failed'}
    & .\tools\notices.ps1
    & $iscc /Q .\installer\ThumbForge.iss
    if($LASTEXITCODE){throw 'Installer compilation failed'}
    $installer=Join-Path $PWD 'dist\ThumbForge-Setup-x64.exe'
    if($SigningThumbprint){
        try{
            & $signTool sign /sha1 $SigningThumbprint /fd SHA256 /tr $TimestampServer.AbsoluteUri /td SHA256 $installer
            if($LASTEXITCODE){throw 'Signing failed'}
            & $signTool verify /pa /tw $installer
            $signature=Get-AuthenticodeSignature -LiteralPath $installer
            if($LASTEXITCODE -or $signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or $signature.SignerCertificate.Thumbprint -ne $SigningThumbprint){
                throw 'Installer signature or timestamp verification failed'
            }
        } catch {
            Remove-Item -LiteralPath $installer -Force
            throw
        }
    }else{Write-Warning 'Unsigned installer: no signing certificate selected.'}
    $hash=Get-FileHash $installer
    [IO.File]::WriteAllText("$installer.sha256",$hash.Hash.ToLowerInvariant()+"  ThumbForge-Setup-x64.exe`n",[Text.Encoding]::ASCII)
    $hash
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS=$previous
    Pop-Location
}
