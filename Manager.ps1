param([switch]$SelfTest)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()

$scriptDir = $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($scriptDir)) {
    $scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
}

function Resolve-Engine([string]$name) {
    $local = Join-Path $scriptDir $name
    if (Test-Path -LiteralPath $local) { return $local }
    return (Join-Path $scriptDir ('target\release\' + $name))
}

$installed = (Test-Path -LiteralPath (Join-Path $scriptDir 'thumbforge.exe')) -or (Test-Path -LiteralPath (Join-Path $scriptDir 'cache.exe'))
$previewExe = Resolve-Engine 'thumbforge.exe'
$cacheExe = Resolve-Engine 'cache.exe'

$app = New-Object Windows.Forms.Form
$app.Text = 'ThumbForge Manager'
$app.Icon=[Drawing.Icon]::new((Join-Path $scriptDir 'assets\ThumbForge.ico'),32,32)
$app.StartPosition = 'CenterScreen'
$app.ClientSize = [Drawing.Size]::new(760,560)
$app.Font = [Drawing.Font]::new('Segoe UI',10)
$app.BackColor = [Drawing.Color]::FromArgb(245,247,250)
$app.FormBorderStyle = 'FixedSingle'
$app.MaximizeBox = $false

function Widget($type,$text,$x,$y,$w,$h) {
    $item = New-Object "Windows.Forms.$type"
    $item.Text = $text
    $item.SetBounds($x,$y,$w,$h)
    $app.Controls.Add($item)
    return $item
}

$brand = Widget PictureBox '' 24 16 40 40
$brand.Image=[Drawing.Icon]::new((Join-Path $scriptDir 'assets\ThumbForge.ico'),40,40).ToBitmap()
$title = Widget Label 'ThumbForge 0.6' 72 15 300 42
$title.Font = [Drawing.Font]::new('Segoe UI Semibold',20)
$null = Widget Label 'PSD   /   PSB   /   AI   /   EPS' 520 29 215 26
$path = Widget TextBox '' 25 73 565 28
$path.ReadOnly = $true
$browse = Widget Button 'Browse folder' 596 69 140 34
$null = Widget Label 'File Explorer creates and sizes thumbnails automatically as you browse.' 25 113 705 24
$null = Widget Label 'If a folder still shows old thumbnails, select it and choose Refresh thumbnails.' 25 144 705 24
$preview = Widget Button 'Export PNG' 24 184 155 36
$status = Widget Button 'Check cache' 187 184 155 36
$refresh = Widget Button 'Refresh thumbnails' 350 184 216 36
$pause = Widget Button 'Pause' 574 184 161 36
$pause.Enabled = $false
$progress = Widget ProgressBar '' 25 232 708 10
$summary = Widget Label 'Optional tools apply to the selected folder only.' 25 250 705 26
$log = Widget TextBox '' 25 280 708 210
$log.Multiline=$true
$log.ReadOnly=$true
$log.ScrollBars='Both'
$log.WordWrap=$false
$log.BackColor=[Drawing.Color]::White
$open = Widget Button 'Open exported images' 25 506 170 36
$open.Enabled=$false
$cancel = Widget Button 'Stop after batch' 565 506 170 36
$cancel.Enabled=$false

$timer = New-Object Windows.Forms.Timer
$timer.Interval=32
$state=@{proc=$null;paused=$false;stop=$false;output='';size=512}
$actions=@($preview,$status,$refresh)
foreach($b in $actions){$b.Enabled=$false}

function Get-OutputRoot {
    if ($installed) {
        $pictures = [Environment]::GetFolderPath([Environment+SpecialFolder]::MyPictures)
        if ([string]::IsNullOrWhiteSpace($pictures)) { $pictures = Join-Path $env:USERPROFILE 'Pictures' }
        return (Join-Path $pictures 'ThumbForge')
    }
    return (Join-Path $scriptDir 'previews')
}

function New-BatchOutputDir {
    $rootOut = Get-OutputRoot
    try {
        if (-not (Test-Path -LiteralPath $rootOut)) {
            [void][IO.Directory]::CreateDirectory($rootOut)
        }
        $batchName = [DateTime]::Now.ToString('yyyyMMdd-HHmmss-fff')
        $out = Join-Path $rootOut $batchName
        if (Test-Path -LiteralPath $out) {
            $out = Join-Path $rootOut ($batchName + '-' + [Guid]::NewGuid().ToString('N').Substring(0,8))
        }
        [void][IO.Directory]::CreateDirectory($out)
        return $out
    } catch [UnauthorizedAccessException] {
        throw ('No write access to "' + $rootOut + '". Check folder permissions and try again.')
    } catch {
        throw ('Could not create output folder "' + $rootOut + '": ' + $_.Exception.Message)
    }
}

$browse.Add_Click({
    $d=New-Object Windows.Forms.FolderBrowserDialog
    if($d.ShowDialog() -eq 'OK'){
        $path.Text=$d.SelectedPath
        foreach($b in $actions){$b.Enabled=$true}
    }
    $d.Dispose()
})
function StartBatch($mode) {
    try {
        $root=Get-Item -LiteralPath $path.Text
        # Skip network, reparse, offline and recall-on-access placeholders.
        $skip=0x541400
        if($root.FullName.StartsWith('\\') -or [IO.DriveInfo]::new($root.Root.FullName).DriveType -eq 'Network' -or ($root.Attributes -band $skip)){throw 'Choose a local folder that is fully downloaded.'}
        $state.files=@(Get-ChildItem -LiteralPath $root.FullName -File | Where-Object {
            $_.Extension -in '.psd','.psb','.ai','.eps' -and !($_.Attributes -band $skip)
        })
        if(!$state.files.Count){throw 'No supported files found in the folder.'}
        $state.mode=$mode
        $state.i=0
        $state.errors=0
        $state.stop=$false
        $state.paused=$false
        $open.Enabled=$false
        if($mode -eq 'preview'){
            $state.output=New-BatchOutputDir
        }else{
            $state.output=''
        }
        $progress.Value=0
        $progress.Maximum=$state.files.Count
        $log.Clear()
        $pause.Text='Pause'
        foreach($b in $actions+@($browse)){$b.Enabled=$false}
        $pause.Enabled=$cancel.Enabled=$true
        $timer.Start()
    } catch {$summary.Text=$_.Exception.Message}
}
function TickBatch {
    if($state.proc){
        if(!$state.proc.HasExited){
            if(([DateTime]::UtcNow - $state.started).TotalSeconds -gt 30){
                try {$state.proc.Kill()} catch {}
                $log.AppendText(('Timed out: ' + $state.files[$state.i].Name + "`r`n"))
            }
            return
        }
        $msg=$state.stdout.Result+$state.stderr.Result
        if($state.proc.ExitCode -ne 0){
            if($state.mode -ne 'preview' -and $msg -match 'summary: \d+ ok, (\d+) failed,'){
                $state.errors+=[int]$Matches[1]
            }else{
                $state.errors+=$state.count
            }
        }
        $state.proc.Dispose()
        $state.proc=$null
        if($log.TextLength -gt 100000){$log.Clear()}
        $log.AppendText($msg.Trim()+"`r`n")
        $state.i+=$state.count
        $progress.Value=$state.i
    }
    $summary.Text="$($state.i) / $($state.files.Count)   •   Errors: $($state.errors)"
    if($state.stop -or $state.i -eq $state.files.Count){
        $timer.Stop()
        $pause.Enabled=$cancel.Enabled=$false
        foreach($b in $actions+@($browse)){$b.Enabled=$true}
        $open.Enabled=($state.output.Length -gt 0 -and (Test-Path -LiteralPath $state.output))
        return
    }
    if($state.paused){return}
    $file=$state.files[$state.i]
    $state.count=1
    $info=New-Object Diagnostics.ProcessStartInfo
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.RedirectStandardOutput=$info.RedirectStandardError=$true
    $info.StandardOutputEncoding=$info.StandardErrorEncoding=[Text.Encoding]::UTF8
    if($state.mode -eq 'preview'){
        $info.FileName=$previewExe
        $info.Arguments='--out "'+$state.output+'" "'+$file.FullName+'"'
    }else{
        $info.FileName=$cacheExe
        # Reuse COM initialization across short batches. Keep the command
        # line below the Windows limit even for long Unicode filenames.
        $argsText=$state.mode+' --size '+$state.size+' -- "'+$file.FullName+'"'
        $limit=if($state.mode -eq 'status'){64}else{8}
        while($state.count -lt $limit -and $state.i+$state.count -lt $state.files.Count){
            $extra=' "'+$state.files[$state.i+$state.count].FullName+'"'
            if($argsText.Length+$extra.Length -gt 30000){break}
            $argsText+=$extra
            $state.count++
        }
        $info.Arguments=$argsText
    }
    try {
        $state.started=[DateTime]::UtcNow
        $state.proc=[Diagnostics.Process]::Start($info)
        $state.stdout=$state.proc.StandardOutput.ReadToEndAsync()
        $state.stderr=$state.proc.StandardError.ReadToEndAsync()
    }catch{
        $log.AppendText($_.Exception.Message)
        $state.stop=$true
    }
}
$timer.Add_Tick({TickBatch})
$app.Add_FormClosing({
    param($sender,$eventArgs)
    if($timer.Enabled){
        $state.stop=$true
        $eventArgs.Cancel=$true
        $summary.Text='Stopping. Close the window after the current batch finishes.'
    }
})
$preview.Add_Click({StartBatch preview})
$status.Add_Click({StartBatch status})
$refresh.Add_Click({StartBatch refresh})
$pause.Add_Click({
    $state.paused=!$state.paused
    $pause.Text=if($state.paused){'Resume'}else{'Pause'}
})
$cancel.Add_Click({$state.stop=$true})
$open.Add_Click({Invoke-Item -LiteralPath $state.output})
if($SelfTest){
    if($app.Text -ne 'ThumbForge Manager'){throw 'Unexpected window title'}
    $dir=New-Item -ItemType Directory -Path (Join-Path $scriptDir ('target\gui-test-'+[guid]::NewGuid()))
    $path.Text=$dir.FullName
    [IO.File]::WriteAllText((Join-Path $dir 'bản thử.eps'),"%!PS`n%%BeginPreview: 3 1 1 1`n%a0`n%%EndPreview`n")
    [IO.File]::WriteAllText((Join-Path $dir 'invalid.ai'),"%PDF-1.5`n")
    StartBatch preview
    if(!$timer.Enabled){throw $summary.Text}
    $timer.Stop()
    $state.paused=$true
    TickBatch
    if($state.proc){throw 'Pause failed'}
    $state.paused=$false
    for($i=0;$i -le $state.files.Count;$i++){
        TickBatch
        if($state.proc -and !$state.proc.WaitForExit(10000)){throw 'Timeout'}
    }
    if(!$open.Enabled -or $state.errors -ne 1 -or $state.i -ne 2 -or !(Test-Path -LiteralPath (Join-Path $state.output 'bản thử.eps.png'))){throw $log.Text}
    $summary.Text
    StartBatch status
    if(!$timer.Enabled){throw $summary.Text}
    $timer.Stop()
    TickBatch
    if($state.count -ne 2 -or !$state.proc.WaitForExit(10000)){throw 'Cache batch failed'}
    TickBatch
    if($state.errors -or $state.i -ne 2 -or $log.Text -notmatch 'summary: 2 ok, 0 failed'){throw $log.Text}
    $summary.Text
}else{
    [void]$app.ShowDialog()
}
$timer.Dispose()
$app.Dispose()
