$ErrorActionPreference='Stop'
$tools=Join-Path $PSScriptRoot '..\.tools'
$null=New-Item -ItemType Directory -Path $tools -Force
$zip=Join-Path $tools 'pdfium.zip'
$dir=Join-Path $tools 'pdfium'
$url='https://files.pythonhosted.org/packages/9d/52/65bdecbc4f7114ec841e10d919226f2e159aee0437ca8f0453d3292389ab/pypdfium2-5.16.0-py3-none-win_amd64.whl'
if(!(Test-Path $zip)){
    Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $zip
}
if ((Get-FileHash $zip).Hash -ne '20b6c37a2e88c2f8a446f4c64fa782fb55851202026bff743583be7ea7be47dc'){
    throw 'pypdfium2 SHA-256 mismatch'
}
Expand-Archive $zip $dir -Force
$dll=Join-Path $dir 'pypdfium2_raw\pdfium.dll'
if ((Get-FileHash $dll).Hash -ne '8CE04D95762C702E1CA4AD22DC32CB3FBC196DB80D77DFC9B5682059CB127EAA'){
    throw 'pdfium.dll SHA-256 mismatch'
}
$release=Join-Path $PSScriptRoot '..\target\release'
$null=New-Item -ItemType Directory -Path $release -Force
Copy-Item $dll $release -Force
Copy-Item (Join-Path $dir 'pypdfium2-5.16.0.dist-info\licenses') $release -Recurse -Force
