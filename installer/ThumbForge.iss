#define Ver "0.5.0"
#define Provider "{594AD93A-9CDE-4B4F-82B2-01D7A2B55812}"
#define Handler "{E357FCCD-A995-4576-B01F-234630154E96}"
[Setup]
AppId=ThumbForge.Windows.x64
AppName=ThumbForge
AppVersion={#Ver}
AppPublisher=ThumbForge
DefaultDirName={localappdata}\Programs\ThumbForge
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableWelcomePage=yes
DisableFinishedPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=ThumbForge-Setup-x64
SetupIconFile=..\assets\ThumbForge.ico
UninstallDisplayIcon={app}\{#Ver}\assets\ThumbForge.ico
AppPublisherURL=https://github.com/Sanz2610/ThumbForge
Compression=lzma2
SolidCompression=yes
ChangesAssociations=yes
CloseApplications=no
RestartApplications=no
UninstallDisplayName=ThumbForge {#Ver}
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Messages]
ReadyLabel1=Install thumbnails for Photoshop (PSD, PSB) and Illustrator (AI, EPS).
ReadyLabel2a=Thumbnails automatically fit your File Explorer view. Just open a folder using medium, large or extra large icons. ThumbForge Manager is optional.

[Files]
Source: "..\assets\ThumbForge.ico"; DestDir: "{app}\{#Ver}\assets"; Flags: ignoreversion
Source: "..\target\release\thumbforge.dll"; DestDir: "{app}\{#Ver}"; Flags: ignoreversion
Source: "..\target\release\pdfium.dll"; DestDir: "{app}\{#Ver}"; Flags: ignoreversion
Source: "..\target\release\thumbforge.exe"; DestDir: "{app}\{#Ver}"; Flags: ignoreversion
Source: "..\target\release\cache.exe"; DestDir: "{app}\{#Ver}"; Flags: ignoreversion
Source: "..\target\release\licenses\*"; DestDir: "{app}\{#Ver}\licenses"; Flags: recursesubdirs ignoreversion
Source: "..\Manager.ps1"; DestDir: "{app}\{#Ver}"; Flags: ignoreversion
Source: "..\ThumbForge.cmd"; DestDir: "{app}\{#Ver}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\ThumbForge Manager"; Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -STA -WindowStyle Hidden -File ""{app}\{#Ver}\Manager.ps1"""; WorkingDir: "{app}\{#Ver}"; IconFilename: "{app}\{#Ver}\assets\ThumbForge.ico"

[Registry]
Root: HKCU; Subkey: "Software\Classes\CLSID\{{#Provider}"; ValueType: string; ValueName: ""; ValueData: "ThumbForge Thumbnail Provider"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\CLSID\{{#Provider}\InprocServer32"; ValueType: string; ValueName: ""; ValueData: "{app}\{#Ver}\thumbforge.dll"
Root: HKCU; Subkey: "Software\Classes\CLSID\{{#Provider}\InprocServer32"; ValueType: string; ValueName: "ThreadingModel"; ValueData: "Apartment"

[Code]
const
  Provider = '{#Provider}';
  Handler = '{#Handler}';
  Backup = 'Software\ThumbForge\Previous';
function Ext(I: Integer): String;
begin
  case I of
    0: Result := '.psd';
    1: Result := '.psb';
    2: Result := '.ai';
    3: Result := '.eps';
  end;
end;
function PathFor(I: Integer): String;
begin
  Result := 'Software\Classes\' + Ext(I) + '\ShellEx\' + Handler;
end;
procedure Restore;
var I: Integer; Value, Old, Key: String;
begin
  for I := 0 to 3 do begin
    Key := PathFor(I);
    if RegQueryStringValue(HKCU, Key, '', Value) and (CompareText(Value, Provider) = 0) then begin
      if RegQueryStringValue(HKCU, Backup, Ext(I), Old) then
        RegWriteStringValue(HKCU, Key, '', Old)
      else begin
        RegDeleteValue(HKCU, Key, '');
        RegDeleteKeyIfEmpty(HKCU, Key);
        RegDeleteKeyIfEmpty(HKCU, 'Software\Classes\' + Ext(I) + '\ShellEx');
      end;
    end;
    RegDeleteValue(HKCU, Backup, Ext(I));
  end;
  RegDeleteKeyIfEmpty(HKCU, Backup);
  RegDeleteKeyIfEmpty(HKCU, 'Software\ThumbForge');
end;
procedure CurStepChanged(Step: TSetupStep);
var I: Integer; Old, Key: String;
begin
  if Step <> ssPostInstall then Exit;
  for I := 0 to 3 do begin
    Key := PathFor(I);
    if RegQueryStringValue(HKCU, Key, '', Old) then begin
      if CompareText(Old, Provider) = 0 then Continue;
      if not RegWriteStringValue(HKCU, Backup, Ext(I), Old) then
        RaiseException('Could not save the previous provider for ' + Ext(I));
    end else
      RegDeleteValue(HKCU, Backup, Ext(I));
    if not RegWriteStringValue(HKCU, Key, '', Provider) then begin
      Restore;
      RaiseException('Could not enable thumbnails for ' + Ext(I));
    end;
  end;
end;
procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then Restore;
end;
