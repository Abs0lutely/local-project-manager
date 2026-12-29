Unicode true
!include "MUI2.nsh"
!include "nsDialogs.nsh"
Name "盘点 · Windows x64 安装预览 ${APP_VERSION}"
VIProductVersion "0.1.0.3"
VIAddVersionKey /LANG=2052 "ProductName" "盘点"
VIAddVersionKey /LANG=2052 "FileDescription" "盘点 · Windows x64 安装预览"
VIAddVersionKey /LANG=2052 "LegalCopyright" "Abs0lutely"
VIAddVersionKey /LANG=2052 "ProductVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=2052 "FileVersion" "${APP_VERSION}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Pandian"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include "native_install_guard.nsh"
SetOverwrite off
ShowInstDetails show
!define MUI_PAGE_CUSTOMFUNCTION_PRE PrepareInstallPage
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE ValidatePage
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_UNCONFIRMPAGE_TEXT_TOP "默认只卸载本次安装的程序文件和快捷方式，并保留数据。只有上一页明确确认清除本次台账及绑定时才尝试清除；其他文件、缓存和日志仍保留。"
UninstPage custom un.OwnedDataPage un.OwnedDataLeave
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Var ProgramCanon
Var ProgramDevice
Var DataCanon
Var DataDevice
Var SelectedCustom
Var FailureReason
Var AutoData
Var AutoSibling
Var ExpectedAutoData
Var StandardDevice
Var TempBinding
Var CatalogCheckPath
Var CatalogEmpty
Var RequestedProgram
!include "${DELETE_LIST}"
!include "normal_lifecycle.nsh"
!include "same_build_maintenance.nsh"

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
  ; Use actual Win32 end-of-enumeration status: an I/O error while
  ; checking emptiness must not be mistaken for a fresh directory.
  System::Alloc 592
  Pop $4
  StrCmp $4 "0" no
  System::Call 'kernel32::FindFirstFileW(w "$0\*", p r4) p.r1 ?e'
  Pop $2
  IntCmp $1 -1 find_failed
again:
  ; WIN32_FIND_DATAW.cFileName offset, UTF-16 buffer.
  IntOp $5 $4 + 44
  System::Call '*$5(&w260 .r2)'
  StrCmp $2 "." next
  StrCmp $2 ".." next
  System::Call 'kernel32::FindClose(p r1)'
  System::Free $4
  Goto no
next:
  System::Call 'kernel32::FindNextFileW(p r1, p r4) i.r6 ?e'
  Pop $2
  IntCmp $6 0 ended
  Goto again
ended:
  System::Call 'kernel32::FindClose(p r1)'
  System::Free $4
  IntCmp $2 18 yes no no
find_failed:
  System::Free $4
  ; ERROR_FILE_NOT_FOUND can represent an ordinary empty directory.
  IntCmp $2 2 yes no no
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

; Match the existing normal startup's ordinary-directory and catalog
; accessibility checks without opening SQLite or creating/truncating anything.
Function ExistingCatalogUsable
  Pop $CatalogCheckPath
  StrCpy $CatalogEmpty "no"
  Push $CatalogCheckPath
  Call ExistingDataAccessible
  Pop $0
  StrCmp $0 "yes" 0 no
  Push $CatalogCheckPath
  Call EmptyOrMissingFresh
  Pop $0
  StrCmp $0 "yes" empty
  System::Call 'kernel32::GetFileAttributesW(w "$CatalogCheckPath\catalog.sqlite3") i.r1'
  IntCmp $1 -1 no
  IntOp $1 $1 & 0x411
  IntCmp $1 0 0 no no
  System::Call 'kernel32::CreateFileW(w "$CatalogCheckPath\catalog.sqlite3", i 0xC0000000, i 7, p 0, i 3, i 0x00200000, p 0) p.r2'
  IntCmp $2 -1 no
  System::Call 'kernel32::CloseHandle(p r2)'
  Goto yes
empty:
  StrCpy $CatalogEmpty "yes"
yes:
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

; Read explicit environment or custom binding without falling through on errors.
Function ReadSelectedData
  System::Call 'kernel32::SetLastError(i 0)'
  System::Call 'kernel32::GetEnvironmentVariableW(w "LPM_DATA_DIR", w .r0, i 1024) i.r1 ?e'
  Pop $2
  IntCmp $1 0 env_empty 0 0
  IntCmp $1 1024 no 0 no
  StrCpy $SelectedCustom $0
  Push "yes"
  Return
env_empty:
  IntCmp $2 203 read_custom no no
read_custom:
  Call ReadExistingCustom
  Return
no:
  Push "no"
FunctionEnd

; Existing defaults are kept even on a different program drive.
Function SelectFreshData
  StrCpy $AutoData ""
  StrCpy $AutoSibling ""
  Call ReadSelectedData
  Pop $0
  StrCmp $0 "yes" 0 no
  StrCmp $SelectedCustom "" standard
  Push $SelectedCustom
  Call CheckDisjoint
  Pop $0
  StrCmp $0 "yes" 0 no
  Push $DataCanon
  Call ExistingCatalogUsable
  Pop $0
  StrCmp $0 "yes" yes no
standard:
  Push "$LOCALAPPDATA\Pandian\m0-catalog"
  Call GuardCanonical
  Pop $DataCanon
  StrCmp $DataCanon "" no
  StrCpy $StandardDevice $GuardCanonicalDevice
  System::Call 'kernel32::GetFileAttributesW(w "$DataCanon") i.r1 ?e'
  Pop $2
  IntCmp $1 -1 default_missing 0 0
  Push $DataCanon
  Call ExistingCatalogUsable
  Pop $0
  StrCmp $0 "yes" 0 no
  StrCmp $CatalogEmpty "yes" default_fresh yes
default_missing:
  IntCmp $2 2 default_fresh
  IntCmp $2 3 default_fresh no no
default_fresh:
  StrCmp $StandardDevice $ProgramDevice yes
  StrCpy $AutoSibling "$ProgramCanon-data"
  StrCpy $AutoData "$AutoSibling\m0-catalog"
  ; The existing custom configuration reader supports up to 320 characters.
  StrLen $0 $AutoData
  IntCmp $0 320 validate_auto validate_auto no
validate_auto:
  Push $AutoData
  Call CheckDisjoint
  Pop $0
  StrCmp $0 "yes" 0 no
  StrCmp $DataDevice $ProgramDevice 0 no
  StrCmp $DataCanon $AutoData 0 no
yes:
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

; Even an empty pre-existing sibling is not ours to borrow.
Function RequireNewSibling
  StrCmp $AutoData "" yes
  System::Call 'kernel32::GetFileAttributesW(w "$AutoSibling") i.r1 ?e'
  Pop $2
  IntCmp $1 -1 missing no no
missing:
  IntCmp $2 2 yes
  IntCmp $2 3 yes no no
yes:
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

; Create only fresh directories, after successful program-copy. A late data
; selection or another process creating the proposed sibling is a failure,
; never a reason to silently fall back to the default C catalog.
Function BindFreshData
  StrCpy $TempBinding ""
  Call SelectFreshData
  Pop $0
  StrCmp $0 "yes" 0 no
  StrCmp $AutoData $ExpectedAutoData 0 no
  Call RequireNewSibling
  Pop $0
  StrCmp $0 "yes" 0 no
  System::Call 'kernel32::CreateDirectoryW(w "$AutoSibling", p 0) i.r0'
  IntCmp $0 0 no
  System::Call 'kernel32::CreateDirectoryW(w "$AutoData", p 0) i.r0'
  IntCmp $0 0 no
  Call CaptureCreatedDataDirectory
  Push "$LOCALAPPDATA\Pandian"
  Call GuardCanonical
  Pop $0
  StrCmp $0 "" no
  System::Call 'kernel32::GetFileAttributesW(w "$LOCALAPPDATA\Pandian") i.r1 ?e'
  Pop $2
  IntCmp $1 -1 create_home home_ready home_ready
create_home:
  IntCmp $2 2 create_home_checked
  IntCmp $2 3 create_home_checked no no
create_home_checked:
  System::Call 'kernel32::CreateDirectoryW(w "$LOCALAPPDATA\Pandian", p 0) i.r0'
  IntCmp $0 0 no
home_ready:
  Push "$LOCALAPPDATA\Pandian"
  Call GuardCanonical
  Pop $0
  StrCmp $0 "" no
  Push "$LOCALAPPDATA\Pandian"
  Call ExistingDataAccessible
  Pop $0
  StrCmp $0 "yes" 0 no

  ; Serialize the known absolute Win32 directory as a JSON string. Quotes
  ; and ambiguous Win32 components were rejected by the existing guard.
  StrCpy $0 '{"path":"'
  StrCpy $1 0
json_loop:
  StrCpy $2 $AutoData 1 $1
  StrCmp $2 "" json_end
  StrCmp $2 "\" escape_slash
  StrCpy $0 "$0$2"
  Goto json_next
escape_slash:
  StrCpy $0 "$0\\"
json_next:
  IntOp $1 $1 + 1
  Goto json_loop
json_end:
  StrCpy $0 '$0"}'
  System::Call 'kernel32::WideCharToMultiByte(i 65001, i 0x80, w r0, i -1, p 0, i 0, p 0, p 0) i.r3'
  IntCmp $3 1 no no 0
  System::Alloc $3
  Pop $4
  StrCmp $4 "0" no
  System::Call 'kernel32::WideCharToMultiByte(i 65001, i 0x80, w r0, i -1, p r4, i r3, p 0, p 0) i.r5'
  IntCmp $5 $3 0 free_no free_no
  IntOp $3 $3 - 1
  System::Call 'kernel32::GetCurrentProcessId() i.r0'
  System::Call 'kernel32::GetTickCount() i.r1'
  StrCpy $TempBinding "$LOCALAPPDATA\Pandian\catalog-location.$0-$1.tmp"
  ; CREATE_NEW claims only this temporary file, never an existing object.
  System::Call 'kernel32::CreateFileW(w "$TempBinding", i 0x40000000, i 0, p 0, i 1, i 0x00200080, p 0) p.r2'
  IntCmp $2 -1 unowned_temp
  System::Call 'kernel32::WriteFile(p r2, p r4, i r3, *i .r5, p 0) i.r6'
  IntCmp $6 0 close_no
  IntCmp $5 $3 0 close_no close_no
  System::Call 'kernel32::FlushFileBuffers(p r2) i.r6'
  IntCmp $6 0 close_no
  ; Record this exact CREATE_NEW file's origin while its handle is open.
  Push $4
  Push $2
  Push $2
  Push "origin"
  Call OwnedFingerprint
  Pop $CreatedConfigOrigin
  Pop $2
  Pop $4
  System::Call 'kernel32::CloseHandle(p r2)'
  System::Free $4

  ; Recheck all selection sources and the fresh empty data directory
  ; immediately before publishing the complete UTF-8 file. MoveFileW within
  ; the same directory is no-replace: a competing actual config wins.
  Call SelectFreshData
  Pop $0
  StrCmp $0 "yes" 0 cleanup_no
  StrCmp $AutoData $ExpectedAutoData 0 cleanup_no
  Push $AutoData
  Call GuardCanonical
  Pop $0
  StrCmp $0 $AutoData 0 cleanup_no
  Push $AutoData
  Call ExistingDataAccessible
  Pop $0
  StrCmp $0 "yes" 0 cleanup_no
  Push $AutoData
  Call EmptyOrMissingFresh
  Pop $0
  StrCmp $0 "yes" 0 cleanup_no
  System::Call 'kernel32::MoveFileW(w "$TempBinding", w "$LOCALAPPDATA\Pandian\catalog-location.json") i.r0'
  IntCmp $0 0 cleanup_no
  StrCpy $TempBinding ""
  Call CaptureCreatedData
  Push "yes"
  Return
close_no:
  System::Call 'kernel32::CloseHandle(p r2)'
  System::Free $4
  Goto cleanup_no
unowned_temp:
  StrCpy $TempBinding ""
free_no:
  System::Free $4
  Goto no
cleanup_no:
  ; The CREATE_NEW path was ours; do not remove any directories or existing
  ; configuration. Keep program/data directories for the user's next choice.
  StrCmp $TempBinding "" no
  Delete "$TempBinding"
no:
  Push "no"
FunctionEnd

Function ValidateProgramDirectory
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
  Push "yes"
  Return
invalid:
  Push "no"
FunctionEnd

Function ValidateFresh
  StrCpy $FailureReason "当前用户已存在盘点的卸载登记或开始菜单位置。请先核对现有安装。"
  Call LifecycleFree
  Pop $0
  StrCmp $0 "yes" 0 invalid
  Call ValidateProgramDirectory
  Pop $0
  StrCmp $0 "yes" 0 invalid
  Call SelectFreshData
  Pop $0
  StrCmp $0 "yes" 0 custom_unknown
  StrCpy $FailureReason "拟新建的同盘数据目录已经存在，或者无法核对。请更换安装目录，原有目录不会被复用。"
  Call RequireNewSibling
  Pop $0
  StrCmp $0 "yes" 0 invalid
  StrCpy $FailureReason "此安装目录已有文件。请选择空的新文件夹；本预览不会覆盖、升级或卸载已有程序。"
  Push $ProgramCanon
  Call EmptyOrMissingFresh
  Pop $0
  StrCmp $0 "yes" 0 invalid
  StrCpy $INSTDIR $ProgramCanon
  StrCpy $ExpectedAutoData $AutoData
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
  SetRegView 64
  SetShellVarContext current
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
  StrCpy $RequestedProgram $ProgramCanon
  Goto choose_mode
no_override:
  IfSilent reject
choose_mode:
  Call SelectMaintenanceMode
  Pop $0
  StrCmp $0 "yes" 0 reject
  Return
reject:
  IfSilent reject_exit
  MessageBox MB_OK|MB_ICONSTOP "命令行指定的安装目录无法核实；没有回退到默认位置。请正常打开安装程序并核对所选位置。"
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

Function ExtractInstalledPayload
  File /r "${PAYLOAD}\*"
FunctionEnd

Section "普通安装"
  StrCmp $MaintenanceRoot "" fresh
  Call MaintainInstallation
  Pop $0
  StrCmp $0 "yes" done message
fresh:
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
  Call ExtractInstalledPayload
  IfErrors failed
  StrCmp $ExpectedAutoData "" no_auto_binding
  Call BindFreshData
  Pop $0
  StrCmp $0 "yes" no_auto_binding
  StrCpy $FailureReason "程序文件已复制，但未能完成同盘数据位置登记。没有替换现有位置，也没有建立台账。请核对位置并重新选择安装目录。"
  Goto message
no_auto_binding:
  Call RegisterFreshLifecycle
  Pop $0
  StrCmp $0 "yes" registered
  StrCpy $FailureReason "文件已复制，但未能完成开始菜单或卸载登记。安装未完成；现有数据位置、用户文件及其他软件不变。"
  Goto message
registered:
  ; No auto-start, data initialization, relocation, upgrade, external runtime installation.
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