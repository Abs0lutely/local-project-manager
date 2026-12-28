Unicode true
!include "MUI2.nsh"
Name "盘点 · Windows x64 安装预览"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Pandian"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include "native_install_guard.nsh"
SetOverwrite off
ShowInstDetails show
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE ValidatePage
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Var ProgramCanon
Var ProgramDevice
Var DataCanon
Var DataDevice
Var SelectedCustom
Var FailureReason

; Component boundary comparison after local device and long-path checking.
Function IsNested
  Pop $2
  Pop $1
  StrCmp $1 $2 equal
  StrLen $3 $2
  StrCpy $4 $1 $3
  StrCmp $4 $2 0 not_equal
  StrCpy $4 $1 1 $3
  StrCmp $4 "\" equal not_equal
equal:
  Push "yes"
  Return
not_equal:
  Push "no"
FunctionEnd

Function CheckDisjoint
  Call GuardCanonical
  Pop $DataCanon
  StrCmp $DataCanon "" overlap
  StrCpy $DataDevice $GuardCanonicalDevice
  StrCmp $ProgramDevice $DataDevice 0 disjoint
  StrCpy $0 $ProgramCanon "" 2
  StrCpy $1 $DataCanon "" 2
  Push $0
  Push $1
  Call IsNested
  Pop $5
  StrCmp $5 "yes" overlap
  StrCpy $0 $DataCanon "" 2
  StrCpy $1 $ProgramCanon "" 2
  Push $0
  Push $1
  Call IsNested
  Pop $5
  StrCmp $5 "yes" overlap
disjoint:
  Push "yes"
  Return
overlap:
  Push "no"
FunctionEnd

Function EmptyOrMissingFresh
  Pop $0
  System::Call 'kernel32::GetFileAttributesW(w r0) i.r1 ?e'
  Pop $2
  IntCmp $1 -1 maybe_missing 0 0
  IntOp $2 $1 & 0x410
  IntCmp $2 0x10 0 no no
  ClearErrors
  FindFirst $1 $2 "$0\*"
  IfErrors no
again:
  StrCmp $2 "" yesclose
  StrCmp $2 "." next
  StrCmp $2 ".." next
  FindClose $1
  Goto no
next:
  ClearErrors
  FindNext $1 $2
  IfErrors yesclose
  Goto again
yesclose:
  FindClose $1
  Goto yes
maybe_missing:
  IntCmp $2 2 yes
  IntCmp $2 3 yes no no
yes:
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

; Read-only existing custom configuration. Fixed built-in Windows
; PowerShell command reads JSON; never executes contents or changes policy.
; Base64 of UTF16 keeps Unicode intact through nsExec. Unsupported/malformed
; configuration fails closed before any installation write.
Function ReadExistingCustom
  StrCpy $SelectedCustom ""
  StrCpy $0 "$LOCALAPPDATA\Pandian\catalog-location.json"
  System::Call 'kernel32::GetFileAttributesW(w r0) i.r1 ?e'
  Pop $2
  IntCmp $1 -1 missing 0 0
  IntOp $2 $1 & 0x410
  IntCmp $2 0 0 bad bad
  nsExec::ExecToStack /TIMEOUT=5000 '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -Command "$$ErrorActionPreference=$\'Stop$\';$$p=Join-Path ([Environment]::GetFolderPath($\'LocalApplicationData$\')) $\'Pandian\catalog-location.json$\';if((Get-Item -LiteralPath $$p).Length -gt 131072){exit 2};$$r=[Text.UTF8Encoding]::new($$false,$$true).GetString([IO.File]::ReadAllBytes($$p));$$q=[char]34;$$w=$\'[ \t\r\n]*$\';$$s=$\'\A$\'+$$w+$\'\{$\'+$$w+$$q+$\'path$\'+$$q+$$w+$\':$\'+$$w+$$q+$\'(?:[^$\'+$$q+$\'\\\x00-\x1F]|\\(?:[$\'+$$q+$\'\\/bfnrt]|u[0-9a-fA-F]{4}))*$\'+$$q+$$w+$\'\}$\'+$$w+$\'\z$\';if($$r -cnotmatch $$s){exit 2};$$x=($$r|ConvertFrom-Json).path;if($$x.Length -lt 1 -or $$x.Length -gt 320 -or $$x.IndexOf([char]0) -ge 0){exit 2};[Console]::Write([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($$x+[char]0)))"'
  Pop $0
  Pop $1
  StrCmp $0 "0" 0 bad
  StrCmp $1 "" bad
  System::Call 'crypt32::CryptStringToBinaryW(w r1, i 0, i 1, p 0, *i .r2, p 0, p 0) i.r3'
  IntCmp $3 0 bad
  IntCmp $2 4 0 bad 0
  IntCmp $2 644 0 0 bad
  System::Alloc 644
  Pop $4
  StrCmp $4 "0" bad
  System::Call 'crypt32::CryptStringToBinaryW(w r1, i 0, i 1, p r4, *i r2, p 0, p 0) i.r3'
  IntCmp $3 0 free_bad
  System::Call '*$4(&w321 .r5)'
  System::Free $4
  StrCmp $5 "" bad
  StrCpy $SelectedCustom $5
  Push "yes"
  Return
free_bad:
  System::Free $4
  Goto bad
missing:
  IntCmp $2 2 good
  IntCmp $2 3 good bad bad
good:
  Push "yes"
  Return
bad:
  Push "no"
FunctionEnd

; Verify the existing binding is currently an ordinary writable directory.
; No file is created; this only requests directory add/read-attribute rights.
Function ExistingDataAccessible
  Pop $0
  System::Call 'kernel32::GetFileAttributesW(w r0) i.r1'
  IntCmp $1 -1 access_no
  IntOp $1 $1 & 0x410
  IntCmp $1 0x10 0 access_no access_no
  System::Call 'kernel32::CreateFileW(w r0, i 0x86, i 7, p 0, i 3, i 0x02200000, p 0) p.r2'
  IntCmp $2 -1 access_no
  System::Call 'kernel32::CloseHandle(p r2)'
  Push "yes"
  Return
access_no:
  Push "no"
FunctionEnd

Function ValidateFresh
  StrCpy $FailureReason "安装位置不是可验证的本机独立目录。请选择新文件夹，不要选择盘符根目录或链接。"
  Push $INSTDIR
  Call GuardCanonical
  Pop $ProgramCanon
  StrCmp $ProgramCanon "" invalid
  StrCpy $ProgramDevice $GuardCanonicalDevice
  StrLen $0 $ProgramCanon
  IntCmp $0 3 invalid invalid 0
  StrCmp $ProgramCanon $PROFILE invalid
  StrCmp $ProgramCanon $LOCALAPPDATA invalid
  StrCmp $ProgramCanon $APPDATA invalid
  StrCmp $ProgramCanon $DESKTOP invalid
  StrCmp $ProgramCanon $DOCUMENTS invalid
  Push "$WINDIR"
  Call CheckDisjoint
  Pop $0
  StrCmp $0 "yes" 0 invalid
  Push "$PROGRAMFILES"
  Call CheckDisjoint
  Pop $0
  StrCmp $0 "yes" 0 invalid
  Push "$PROGRAMFILES64"
  Call CheckDisjoint
  Pop $0
  StrCmp $0 "yes" 0 invalid
  StrCpy $FailureReason "安装目录不能与台账或缓存目录重叠。原数据不会被移动或覆盖。"
  Push "$LOCALAPPDATA\Pandian"
  Call CheckDisjoint
  Pop $0
  StrCmp $0 "yes" 0 invalid
  Call ReadExistingCustom
  Pop $0
  StrCmp $0 "yes" 0 custom_unknown
  StrCmp $SelectedCustom "" no_custom
  Push $SelectedCustom
  Call CheckDisjoint
  Pop $0
  StrCmp $0 "yes" 0 invalid
  Push $SelectedCustom
  Call ExistingDataAccessible
  Pop $0
  StrCmp $0 "yes" 0 custom_unknown
no_custom:
  ReadEnvStr $0 "LPM_DATA_DIR"
  StrCmp $0 "" no_env
  StrCpy $SelectedCustom $0
  Push $0
  Call CheckDisjoint
  Pop $0
  StrCmp $0 "yes" 0 invalid
  Push $SelectedCustom
  Call ExistingDataAccessible
  Pop $0
  StrCmp $0 "yes" 0 custom_unknown
no_env:
  StrCpy $FailureReason "此安装目录已有文件。请选择空的新文件夹；本预览不会覆盖、升级或卸载已有程序。"
  Push $ProgramCanon
  Call EmptyOrMissingFresh
  Pop $0
  StrCmp $0 "yes" 0 invalid
  StrCpy $INSTDIR $ProgramCanon
  Push "yes"
  Return
custom_unknown:
  StrCpy $FailureReason "已有自定义台账位置无法核实。未改动原配置或文件；请先核对旧位置，再选择独立安装目录。"
invalid:
  Push "no"
FunctionEnd

; NSIS strips /D= from $CMDLINE and may silently ignore invalid values.
; Read original Win32 command line and confirm an explicit requested location.
; Silent fresh install requires an explicit unquoted final /D= path.
Function .onInit
  System::Call 'kernel32::GetCommandLineW() w.r0'
  StrLen $1 $0
  IntCmp $1 1023 reject 0 reject
  StrCpy $2 0
scan_raw:
  IntCmp $2 $1 no_override 0 no_override
  StrCpy $3 $0 4 $2
  StrCmp $3 " /D=" override_found
  IntOp $2 $2 + 1
  Goto scan_raw
override_found:
  IntOp $2 $2 + 4
  StrCpy $3 $0 "" $2
  StrCmp $3 "" reject
  Push $3
  Call GuardCanonical
  Pop $4
  StrCmp $4 "" reject
  StrLen $5 $4
  IntCmp $5 3 reject reject 0
  StrCpy $ProgramCanon $4
  Push $INSTDIR
  Call GuardCanonical
  Pop $4
  StrCmp $4 $ProgramCanon 0 reject
  StrCpy $INSTDIR $ProgramCanon
  Return
no_override:
  IfSilent reject
  Return
reject:
  IfSilent reject_exit
  MessageBox MB_OK|MB_ICONSTOP "命令行指定的安装目录无法核实；没有回退到默认位置。请正常打开安装程序并选择独立空目录。"
reject_exit:
  SetErrorLevel 2
  Abort
FunctionEnd

Function ValidatePage
  Call ValidateFresh
  Pop $0
  StrCmp $0 "yes" ok
  MessageBox MB_OK|MB_ICONSTOP "$FailureReason"
  Abort
ok:
FunctionEnd

Section "Fresh ordinary installation"
  Call ValidateFresh
  Pop $0
  StrCmp $0 "yes" 0 unsafe
  ClearErrors
  SetOutPath "$INSTDIR"
  IfErrors unsafe
  Push $INSTDIR
  Call GuardCanonical
  Pop $1
  StrCmp $1 $ProgramCanon 0 unsafe
  Push $INSTDIR
  Call EmptyOrMissingFresh
  Pop $1
  StrCmp $1 "yes" 0 unsafe
  ClearErrors
  SetOverwrite off
  File /r "${PAYLOAD}\*"
  IfErrors failed
  ; No auto-start, ARP, fictitious uninstaller, data initialization,
  ; relocation, or external runtime installation.
  Goto done
unsafe:
  StrCmp $FailureReason "" 0 message
  StrCpy $FailureReason "安装位置在准备时发生变化，未覆盖原文件。"
message:
  IfSilent fail
  MessageBox MB_OK|MB_ICONSTOP "$FailureReason"
fail:
  SetErrorLevel 2
  Abort
failed:
  IfSilent fail
  MessageBox MB_OK|MB_ICONSTOP "安装文件复制未完成。已保留原文件及当前安装输出，请选择新的空目录重新安装。"
  Goto fail
done:
SectionEnd