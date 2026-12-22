param(
    [Parameter(Mandatory=$true)][string]$Before,
    [Parameter(Mandatory=$true)][string]$After,
    [ValidateRange(1,30)][int]$Runs=5
)
$ErrorActionPreference='Stop'
# A tall 1024 x 200000 PSB with a 5 GiB layer section. Seek over the
# layer section using an NTFS sparse file, never allocate the full gap.
$dir=Join-Path ([IO.Path]::GetTempPath()) ('ThumbForge-'+[guid]::NewGuid())
$null=New-Item -ItemType Directory -Path $dir
try{
    $file=Join-Path $dir 'large.psb'
    $null=New-Item -ItemType File -Path $file
    $null=fsutil.exe sparse setflag $file
    if($LASTEXITCODE -or !((Get-Item -LiteralPath $file).Attributes -band [IO.FileAttributes]::SparseFile)){
        throw 'This test needs a local filesystem with sparse files.'
    }
    $s=[IO.File]::OpenWrite($file)
    try{
        [byte[]]$header=[Text.Encoding]::ASCII.GetBytes('8BPS')+[byte[]](0,2,0,0,0,0,0,0,0,3,0,3,13,64,0,0,4,0,0,8,0,3)+[byte[]]::new(8)+[byte[]](0,0,0,1,64,0,0,0)
        $s.Write($header,0,$header.Length)
        $s.Position+=5GB
        $s.WriteByte(0)
        $s.WriteByte(1)
        [byte[]]$table=@(0,0,0,16)*1000
        for($i=0;$i -lt 600;$i++){$s.Write($table,0,$table.Length)}
        foreach($value in 32,124,197){
            [byte[]]$block=@(129,$value)*8000
            for($i=0;$i -lt 200;$i++){$s.Write($block,0,$block.Length)}
        }
    }finally{$s.Dispose()}
    & (Join-Path $PSScriptRoot 'bench-psd.ps1') -File $file -Before $Before -After $After -Runs $Runs
}finally{
    Remove-Item -LiteralPath $dir -Recurse -Force
}
