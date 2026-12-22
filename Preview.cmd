@echo off
setlocal
cd /d "%~dp0"
powershell.exe -NoProfile -STA -Command "Add-Type -AssemblyName System.Windows.Forms; $dialog=New-Object Windows.Forms.OpenFileDialog; $dialog.Multiselect=$true; $dialog.Filter='Adobe artwork|*.psd;*.psb;*.ai;*.eps'; if($dialog.ShowDialog() -eq 'OK'){ $out=Join-Path $PWD ('previews\'+(Get-Date -Format yyyyMMdd-HHmmss-fff)); foreach($file in $dialog.FileNames){ & '.\target\release\thumbforge.exe' --out $out $file }; if(Test-Path -LiteralPath $out){Invoke-Item -LiteralPath $out} }"
pause
