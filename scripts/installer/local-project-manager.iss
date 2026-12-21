#ifndef AppName
  #define AppName "盘点 Local Project Manager"
#endif

[Setup]
AppId={#AppId}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Local Project Manager
AppPublisherURL=https://github.com/Abs0lutely/local-project-manager
AppUpdatesURL=https://github.com/Abs0lutely/local-project-manager/releases
DefaultDirName={localappdata}\Programs\{#AppId}
DisableDirPage=no
DisableProgramGroupPage=yes
DisableWelcomePage=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\LocalProjectManager.exe
SetupIconFile=..\..\desktop\icons\icon.ico
VersionInfoVersion={#FileVersion}
VersionInfoProductVersion={#FileVersion}
VersionInfoProductTextVersion={#AppVersion}
VersionInfoProductName={#AppName} ({#AppId})
WizardStyle=modern
Compression=lzma2/fast
SolidCompression=yes
OutputDir={#OutputPath}
OutputBaseFilename=LocalProjectManager-Setup
ChangesEnvironment=yes
ChangesAssociations=yes

[Tasks]
Name: startmenu; Description: "在开始菜单创建快捷方式"
Name: desktopicon; Description: "在桌面创建快捷方式"; Flags: unchecked
Name: addpath; Description: "将 lpm 命令加入当前用户的 PATH"; Flags: unchecked
Name: explorermenu; Description: "在文件夹的资源管理器菜单中加入盘点预览"; Flags: unchecked

[Messages]
WelcomeLabel2=此向导将安装盘点。程序与免安装版使用相同的数据目录。卸载会保留台账、个人笔记和备份。默认数据位置是 %%LOCALAPPDATA%%\LocalProjectManager，可运行 lpm data-dir 查看实际位置。

[Files]
Source: "{#Payload}\LocalProjectManager.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LpmWindow.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\lpm.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\build-info.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\RELEASE-NOTES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "explorer-preview.ps1"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\LocalProjectManager.exe"; WorkingDir: "{app}"; Tasks: startmenu; Check: not FileExists(ExpandConstant('{userprograms}\{#AppName}.lnk'))
Name: "{userdesktop}\{#AppName}"; Filename: "{app}\LocalProjectManager.exe"; WorkingDir: "{app}"; Tasks: desktopicon; Check: not FileExists(ExpandConstant('{userdesktop}\{#AppName}.lnk'))

[Run]
Filename: "{app}\LocalProjectManager.exe"; Description: "打开盘点"; Flags: postinstall nowait skipifsilent unchecked

[Code]
const
  EnvironmentKey = '{#EnvironmentKey}';
  PathValue = 'Path';
  OwnerKey = 'Software\{#AppId}\Installer';
  MenuKey = 'Software\Classes\Directory\shell\{#AppId}.Preview';
  MenuLabel = '盘点 · 预览此文件夹';

function RegGetValueW(hkey: LongWord; subkey, value: string; flags: LongWord;
  dataType, data: LongWord; var dataSize: LongWord): Longint;
  external 'RegGetValueW@advapi32.dll stdcall';

function SamePath(const Left, Right: string): Boolean;
begin
  Result := CompareText(RemoveBackslashUnlessRoot(Trim(Left)),
    RemoveBackslashUnlessRoot(Trim(Right))) = 0;
end;

function RegWritePath(const Value: string): Boolean;
var
  Size: LongWord;
begin
  Size := 0;
  { Preserve REG_SZ. A missing PATH uses the usual REG_EXPAND_SZ type. }
  if RegGetValueW(HKCU, EnvironmentKey, PathValue, $10000002, 0, 0, Size) = 0 then
    Result := RegWriteStringValue(HKCU, EnvironmentKey, PathValue, Value)
  else
    Result := RegWriteExpandStringValue(HKCU, EnvironmentKey, PathValue, Value);
end;

procedure ReportIntegrationFailure(const Name: string);
begin
  Log('Failed to update optional integration: ' + Name);
  SuppressibleMsgBox('无法更新可选集成：' + Name, mbError, MB_OK, IDOK);
end;

procedure AddPath(const Directory: string);
var
  Existing, Updated: string;
  Entries: TArrayOfString;
  Index: Integer;
  HadValue: Boolean;
begin
  HadValue := RegQueryStringValue(HKCU, EnvironmentKey, PathValue, Existing);
  Entries := StringSplit(Existing, [';'], stAll);
  for Index := 0 to GetArrayLength(Entries) - 1 do
    if SamePath(Entries[Index], Directory) then
      Exit;

  if Pos(';', Directory) > 0 then begin
    ReportIntegrationFailure('PATH');
    Exit;
  end;

  Updated := Directory;
  if Existing <> '' then
    Updated := Existing + ';' + Directory;
  if not RegWriteStringValue(HKCU, OwnerKey, 'AddedPath', Directory) then begin
    ReportIntegrationFailure('PATH');
    Exit;
  end;
  if not (RegWriteDWordValue(HKCU, OwnerKey, 'HadPathValue', Ord(HadValue)) and
    RegWritePath(Updated)) then begin
    RegDeleteValue(HKCU, OwnerKey, 'AddedPath');
    RegDeleteValue(HKCU, OwnerKey, 'HadPathValue');
    ReportIntegrationFailure('PATH');
  end;
end;

procedure RemovePath;
var
  Directory, Current, Updated: string;
  Entries: TArrayOfString;
  I, Match: Integer;
  HadValue: Cardinal;
  NeedSeparator, Succeeded: Boolean;
begin
  if not RegQueryStringValue(HKCU, OwnerKey, 'AddedPath', Directory) then
    Exit;
  if RegQueryStringValue(HKCU, EnvironmentKey, PathValue, Current) then begin
    Entries := StringSplit(Current, [';'], stAll);
    Match := -1;
    for I := 0 to GetArrayLength(Entries) - 1 do
      if Entries[I] = Directory then
        Match := I;
    if Match >= 0 then begin
      NeedSeparator := False;
      for I := 0 to GetArrayLength(Entries) - 1 do
        if I <> Match then begin
          if NeedSeparator then
            Updated := Updated + ';';
          Updated := Updated + Entries[I];
          NeedSeparator := True;
        end;
      HadValue := 1;
      RegQueryDWordValue(HKCU, OwnerKey, 'HadPathValue', HadValue);
      if (not NeedSeparator) and (HadValue = 0) then
        Succeeded := RegDeleteValue(HKCU, EnvironmentKey, PathValue)
      else
        Succeeded := RegWritePath(Updated);
      if not Succeeded then begin
        ReportIntegrationFailure('PATH');
        Exit;
      end;
    end;
  end;
  RegDeleteValue(HKCU, OwnerKey, 'AddedPath');
  RegDeleteValue(HKCU, OwnerKey, 'HadPathValue');
end;

procedure AddExplorerMenu;
var
  CommandLine: string;
begin
  if RegKeyExists(HKCU, MenuKey) then
    Exit;
  CommandLine := ExpandConstant('"{sys}\WindowsPowerShell\v1.0\powershell.exe"') +
    ' -NoProfile -ExecutionPolicy RemoteSigned -File ' + ExpandConstant('"{app}\explorer-preview.ps1"') + ' "%1"';
  if not RegWriteStringValue(HKCU, OwnerKey, 'ExplorerCommand', CommandLine) then begin
    ReportIntegrationFailure('资源管理器');
    Exit;
  end;
  if not (RegWriteStringValue(HKCU, MenuKey, '', MenuLabel) and
    RegWriteStringValue(HKCU, MenuKey + '\command', '', CommandLine)) then begin
    RegDeleteValue(HKCU, MenuKey, '');
    RegDeleteKeyIfEmpty(HKCU, MenuKey + '\command');
    RegDeleteKeyIfEmpty(HKCU, MenuKey);
    RegDeleteValue(HKCU, OwnerKey, 'ExplorerCommand');
    ReportIntegrationFailure('资源管理器');
  end;
end;

procedure RemoveExplorerMenu;
var
  OwnedCommand, CurrentCommand, CurrentLabel: string;
begin
  if not RegQueryStringValue(HKCU, OwnerKey, 'ExplorerCommand', OwnedCommand) then
    Exit;
  if RegQueryStringValue(HKCU, MenuKey + '\command', '', CurrentCommand) and
    (OwnedCommand = CurrentCommand) then begin
    RegDeleteValue(HKCU, MenuKey + '\command', '');
    RegDeleteKeyIfEmpty(HKCU, MenuKey + '\command');
    if RegQueryStringValue(HKCU, MenuKey, '', CurrentLabel) and (CurrentLabel = MenuLabel) then
      RegDeleteValue(HKCU, MenuKey, '');
    RegDeleteKeyIfEmpty(HKCU, MenuKey);
  end;
  RegDeleteValue(HKCU, OwnerKey, 'ExplorerCommand');
end;

function PrepareToInstall(var NeedsRestart: Boolean): string;
var
  Directory, ExistingUninstall: string;
  Item: TFindRec;
begin
  Result := '';
  Directory := ExpandConstant('{app}');
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppId}_is1',
    'InstallLocation', ExistingUninstall) then begin
    if not SamePath(Directory, ExistingUninstall) then
      Result := '盘点已安装在其他目录。若要更改位置，请先卸载现有安装。';
    Exit;
  end;
  if FindFirst(Directory + '\*', Item) then begin
    try
      repeat
        if (Item.Name <> '.') and (Item.Name <> '..') then begin
          Result := '所选目录存有文件或文件夹。请选择空目录进行安装。';
          Exit;
        end;
      until not FindNext(Item);
    finally
      FindClose(Item);
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    Exit;
  if WizardIsTaskSelected('addpath') then
    AddPath(ExpandConstant('{app}'))
  else
    RemovePath;
  if WizardIsTaskSelected('explorermenu') then
    AddExplorerMenu
  else
    RemoveExplorerMenu;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep <> usUninstall then
    Exit;
  RemovePath;
  RemoveExplorerMenu;
  RegDeleteKeyIfEmpty(HKCU, OwnerKey);
  RegDeleteKeyIfEmpty(HKCU, 'Software\{#AppId}');
end;
