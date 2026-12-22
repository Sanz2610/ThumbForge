param(
    [Parameter(Mandatory=$true)][string]$File,
    [Parameter(Mandatory=$true)][string]$Before,
    [Parameter(Mandatory=$true)][string]$After,
    [ValidateRange(1,30)][int]$Runs=5
)
$ErrorActionPreference='Stop'
$inputFile=Get-Item -LiteralPath $File
if($inputFile.Extension -notin '.psd','.psb' -or ($inputFile.Attributes -band 0x541400)){throw 'Expected local PSD or PSB.'}
$engines=@((Get-Item -LiteralPath $Before).FullName,(Get-Item -LiteralPath $After).FullName)
$dir=Join-Path ([IO.Path]::GetTempPath()) ('ThumbForge-'+[guid]::NewGuid())
$null=New-Item -ItemType Directory -Path $dir
try {
    for($i=0;$i -le $Runs;$i++){
        foreach($j in 0,1){
            $k=($i+$j)%2
            $exe=$engines[$k]
            $output=& $exe --out (Join-Path $dir "$i-$k") $inputFile.FullName
            if($LASTEXITCODE -or $output -notmatch '^(.+?) \| (\d+x\d+) \| (\d+) bytes read \| ([0-9.]+)(\D+?) extract \| .*? \| (\d+) KiB process peak'){
                throw 'Unexpected extraction result'
            }
            if($i -eq 0){continue}
            $ms=[double]::Parse($Matches[4],[Globalization.CultureInfo]::InvariantCulture)
            if($Matches[5] -eq 's'){$ms*=1000}elseif($Matches[5] -ne 'ms'){$ms/=1000}
            [pscustomobject]@{
                Build=@('Before','After')[$k]; Run=$i; Source=$Matches[1]; Size=$Matches[2]
                ReadBytes=[long]$Matches[3]; ExtractMs=$ms; PeakKiB=[long]$Matches[6]
            }
        }
    }
} finally {
    Remove-Item -LiteralPath $dir -Recurse -Force
}
