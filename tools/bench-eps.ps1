param([Parameter(Mandatory=$true)][string]$Folder,
      [Parameter(Mandatory=$true)][string]$Engine,
      [ValidateRange(1,20)][int]$Runs=3)
$ErrorActionPreference='Stop'
if(!(Test-Path -LiteralPath $Folder -PathType Container)){throw 'EPS folder is unavailable. Check the drive and folder path.'}
$files=@(Get-ChildItem -LiteralPath $Folder -File -Filter '*.eps' | Where-Object { !($_.Attributes -band 0x541400) })
if(!$files.Count){throw 'No local EPS files'}
for($i=1;$i -le $Runs;$i++){
    $dest=Join-Path ([IO.Path]::GetTempPath()) ('ThumbForge-'+[guid]::NewGuid())
    $null=New-Item -ItemType Directory -Path $dest
    try {
        $info=New-Object Diagnostics.ProcessStartInfo
        $info.FileName=(Resolve-Path -LiteralPath $Engine).Path
        $quoted=@($files | ForEach-Object {'"'+$_.FullName+'"'})
        $info.Arguments='--out "'+$dest+'" '+($quoted -join ' ')
        $info.UseShellExecute=$false
        $info.RedirectStandardOutput=$info.RedirectStandardError=$true
        $watch=[Diagnostics.Stopwatch]::StartNew()
        $proc=[Diagnostics.Process]::Start($info)
        $errors=$proc.StandardError.ReadToEndAsync()
        $output=$proc.StandardOutput.ReadToEnd()
        $proc.WaitForExit()
        $watch.Stop()
        $values=[regex]::Matches($output,'(\d+) KiB process peak') | ForEach-Object {[int]$_.Groups[1].Value}
        $bytes=[regex]::Matches($output,'(\d+) bytes read') | ForEach-Object {[long]$_.Groups[1].Value}
        [pscustomobject]@{Run=$i;Total=$files.Count;PNG=@(Get-ChildItem -LiteralPath $dest -File).Count;ElapsedMs=$watch.ElapsedMilliseconds;PeakKiB=($values|Measure-Object -Maximum).Maximum;SuccessBytes=($bytes|Measure-Object -Sum).Sum;Exit=$proc.ExitCode}
        $proc.Dispose()
    }finally{
        Remove-Item -LiteralPath $dest -Recurse -Force
    }
}
