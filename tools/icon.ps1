using namespace System.Drawing
using namespace System.Drawing.Drawing2D
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
$dir=(New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot '..\assets') -Force).FullName
function Card([int]$x,[int]$y,[int]$w,[int]$h,[int]$r){
    $path=[GraphicsPath]::new()
    $d=2*$r
    $path.AddArc($x,$y,$d,$d,180,90)
    $path.AddArc(($x+$w-$d),$y,$d,$d,270,90)
    $path.AddArc(($x+$w-$d),($y+$h-$d),$d,$d,0,90)
    $path.AddArc($x,($y+$h-$d),$d,$d,90,90)
    $path.CloseFigure()
    return $path
}
function Ink($a,$b){
    return [LinearGradientBrush]::new([Point]::new(26,33),[Point]::new(205,237),[ColorTranslator]::FromHtml($a),[ColorTranslator]::FromHtml($b))
}
$master=[Bitmap]::new(1024,1024)
$g=[Graphics]::FromImage($master)
$g.SmoothingMode='AntiAlias'
$g.ScaleTransform(4,4)
$back=Card 45 19 201 173 38
$front=Card 10 58 202 178 38
$gap=Card 0 48 222 198 48
$cyan=Ink '#21E6D3' '#257BFF'
$blue=Ink '#08BFF4' '#7029EF'
$g.FillPath($cyan,$back)
$g.CompositingMode='SourceCopy'
$g.FillPath([Brushes]::Transparent,$gap)
$g.CompositingMode='SourceOver'
$g.FillPath($blue,$front)
$g.FillEllipse([Brushes]::White,49,93,35,35)
$ridge=[GraphicsPath]::new()
$ridge.AddLine(42,186,76,150)
$ridge.AddBezier(76,150,81,145,86,145,92,151)
$ridge.AddLine(92,151,104,163)
$ridge.AddLine(104,163,137,122)
$ridge.AddBezier(137,122,143,115,149,115,155,123)
$ridge.AddLine(155,123,184,163)
$ridge.AddLine(184,163,184,190)
$ridge.AddBezier(184,190,184,201,178,207,167,207)
$ridge.AddLine(167,207,56,207)
$ridge.AddBezier(56,207,47,207,42,200,42,190)
$ridge.CloseFigure()
$g.FillPath([Brushes]::White,$ridge)
foreach($obj in $g,$back,$front,$gap,$cyan,$blue,$ridge){$obj.Dispose()}
$sizes=16,20,24,32,40,48,64,96,128,256
$images=@{}
foreach($n in $sizes){
    $bmp=[Bitmap]::new($n,$n)
    $g=[Graphics]::FromImage($bmp)
    $g.InterpolationMode='HighQualityBicubic'
    $g.PixelOffsetMode='Half'
    $g.DrawImage($master,0,0,$n,$n)
    $stream=[IO.MemoryStream]::new()
    $bmp.Save($stream,[Imaging.ImageFormat]::Png)
    $images[$n]=$stream.ToArray()
    $stream.Dispose()
    $g.Dispose()
    $bmp.Dispose()
}
$master.Dispose()
[IO.File]::WriteAllBytes("$dir\ThumbForge.png",$images[256])
$ico=[IO.BinaryWriter]::new([IO.File]::Create("$dir\ThumbForge.ico"))
try {
    $ico.Write([uint16]0)
    $ico.Write([uint16]1)
    $ico.Write([uint16]$sizes.Count)
    $offset=6+16*$sizes.Count
    foreach($n in $sizes){
        $edge=$n%256
        $ico.Write([byte[]]@($edge,$edge,0,0,1,0,32,0))
        $ico.Write([uint32]$images[$n].Length)
        $ico.Write([uint32]$offset)
        $offset+=$images[$n].Length
    }
    foreach($n in $sizes){$ico.Write([byte[]]$images[$n])}
}finally{$ico.Dispose()}
