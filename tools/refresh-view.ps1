param([Parameter(Mandatory=$true)][string]$Folder)
$ErrorActionPreference='Stop'
$directory=Get-Item -LiteralPath $Folder
if(!$directory.PSIsContainer -or ($directory.Attributes -band 0x541400)){throw 'Expected local directory'}
$cache=Join-Path $env:LOCALAPPDATA 'Programs\ThumbForge\0.5.0\cache.exe'
if(!(Test-Path $cache)){throw 'Install ThumbForge before refreshing.'}
$key=[Microsoft.Win32.Registry]::ClassesRoot.OpenSubKey('CLSID\{594AD93A-9CDE-4B4F-82B2-01D7A2B55812}\InprocServer32')
if(!$key -or $key.GetValue('') -ne (Join-Path (Split-Path $cache) 'thumbforge.dll')){throw 'ThumbForge is not active.'}
$key.Dispose()
$files=@(Get-ChildItem -LiteralPath $directory.FullName -File | Where-Object {$_.Extension -in '.psd','.psb','.ai','.eps' -and !($_.Attributes -band 0x541400)})
foreach($file in $files){
    $result=& $cache refresh $file.FullName --size 256
    if($LASTEXITCODE){throw ($result -join "`n")}
    $result | Where-Object {$_ -match 'refreshed'}
}
# Ask only views displaying this folder to read their thumbnail cache again.
foreach($window in (New-Object -ComObject Shell.Application).Windows()){
    if($window.Document.Folder.Self.Path -eq $directory.FullName){$window.Refresh()}
}
