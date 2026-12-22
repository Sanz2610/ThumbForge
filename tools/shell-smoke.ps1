$ErrorActionPreference='Stop'
$bin=Join-Path $env:LOCALAPPDATA 'Programs\ThumbForge\0.5.0'
$cache=Join-Path $bin 'cache.exe'
$folder=Join-Path $PSScriptRoot ('..\target\shell-'+[guid]::NewGuid().ToString('N'))
$dir=(New-Item -ItemType Directory -Path $folder -Force).FullName
$provider='{594AD93A-9CDE-4B4F-82B2-01D7A2B55812}'
foreach($ext in '.psd','.psb','.ai','.eps'){
    $key=[Microsoft.Win32.Registry]::ClassesRoot.OpenSubKey("$ext\ShellEx\{e357fccd-a995-4576-b01f-234630154e96}")
    if (!$key -or $key.GetValue('') -ne $provider){throw "Missing provider: $ext"}
    $key.Dispose()
}
foreach($version in 1,2){
    $extension=if($version -eq 1){'psd'}else{'psb'}
    [byte[]]$data=[Text.Encoding]::ASCII.GetBytes('8BPS') + [byte[]](0,$version,0,0,0,0,0,0,0,3,0,0,0,32,0,0,0,64,0,8,0,3) + [byte[]]::new((10+4*$version)) + [byte[]](@(255)*2048) + [byte[]]::new(4096)
    [IO.File]::WriteAllBytes("$dir\check.$extension",$data)
}
[IO.File]::WriteAllText("$dir\check.eps","%!PS-Adobe-3.0 EPSF-3.0`n%%BeginPreview: 8 8 1 1`n% 3c4281a58199423c`n%%EndPreview`n")
$paint='1 0 0 rg 0 0 200 100 re f'
$pdf="%PDF-1.4`n"
$xref="xref`n0 5`n0000000000 65535 f `n"
$index=0
foreach($object in '<< /Type /Catalog /Pages 2 0 R >>','<< /Type /Pages /Count 1 /Kids [3 0 R] >>','<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << >> /Contents 4 0 R >>',"<< /Length $($paint.Length) >>`nstream`n$paint`nendstream"){
    $index++
    $xref+=$pdf.Length.ToString('D10')+" 00000 n `n"
    $pdf+="$index 0 obj`n$object`nendobj`n"
}
$pdf+=$xref+"trailer`n<< /Size 5 /Root 1 0 R >>`nstartxref`n$($pdf.Length)`n%%EOF`n"
[IO.File]::WriteAllText("$dir\check.ai",$pdf,[Text.Encoding]::ASCII)
foreach($mode in 'refresh','status'){
    $result=& $cache $mode $dir --size 256
    $result
    if($LASTEXITCODE -ne 0 -or $result -match 'not cached' -or !($result -match '4 ok, 0 failed') -or @($result -match '256x128').Count -ne 3 -or !($result -match '256x256')){throw "$mode failed"}
}
