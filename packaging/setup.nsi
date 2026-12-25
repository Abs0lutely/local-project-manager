Unicode true
!include "MUI2.nsh"
Name "盘点 V90 独立资格实验版"
OutFile "${OUT}"
!ifndef QUAL_DRIVE
  !error "Specify QUAL_DRIVE as a local fixed drive letter followed by a colon."
!endif
InstallDir "${QUAL_DRIVE}\Pandian-Qualification\Pandian\V90\安装"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include "native_install_guard.nsh"
!define REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\PandianNativeV90Qualification-C9D90B6A"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
Var Expected
Var Registered
Section "Native preview"
  ; Dedicated qualification layout on a user-selected local fixed drive.
  ; Explicit build-time default; /D or directory chooser may select another drive ONLY with
  ; this exact fresh isolated suffix. Never install to arbitrary directories.
  Push $INSTDIR
  Call GuardCanonical
  Pop $Expected
  StrCmp $Expected "" unsafe
  StrCpy $0 $Expected 2
  StrCpy $0 "$0\Pandian-Qualification\Pandian\V90\安装"
  StrCmp $Expected $0 0 unsafe
  StrCpy $INSTDIR $Expected
  ; Sibling data/logs may not be reparse aliases or existing data stores.
  ${GetParent} "$Expected" $0
  Push "$0\数据"
  Call GuardCanonical
  Pop $0
  StrCmp $0 "" unsafe
  Push $0
  Call EmptyOrMissing
  Pop $0
  StrCmp $0 "yes" 0 unsafe
  ${GetParent} "$Expected" $0
  Push "$0\日志"
  Call GuardCanonical
  Pop $0
  StrCmp $0 "" unsafe
  Push $0
  Call EmptyOrMissing
  Pop $0
  StrCmp $0 "yes" 0 unsafe
  ; Download staging may contain this installer. Reject aliases or non-directory
  ; ancestors, but do not delete, empty, or create the download folder.
  ${GetParent} "$Expected" $0
  Push "$0\下载"
  Call GuardCanonical
  Pop $0
  StrCmp $0 "" unsafe
  ReadRegStr $Registered HKCU "${REG}" "InstallLocation"
  StrCmp $Registered "" unregistered
  Push $Registered
  Call GuardCanonical
  Pop $Registered
  StrCmp $Registered $Expected 0 unsafe
  ; Initial V90 qualification deliberately offers no in-place upgrade.
  Goto unsafe
  ; Registered directory without our marker is not safe to overwrite.
  Goto unsafe
unregistered:
  Push "$INSTDIR"
  Call EmptyOrMissing
  Pop $0
  StrCmp $0 "yes" 0 unsafe
  SetOutPath "$INSTDIR"
  Push "$INSTDIR"
  Call GuardCanonical
  Pop $0
  StrCmp $0 $Expected 0 unsafe
  SetOverwrite off
  File /r "${PAYLOAD}\*"
  ; Qualification never modifies Start menu or uninstall registry.
  Goto done
unsafe:
  IfSilent skip_message
  MessageBox MB_OK|MB_ICONSTOP "只允许本机固定盘 X:\Pandian-Qualification\Pandian\V90\安装，且安装、数据与日志目录为空或不存在；下载目录须为普通目录。未覆盖已有安装和台账。"
skip_message:
  SetErrorLevel 2
  Abort
done:
SectionEnd

; Caller already verified canonical ordinary local directory. Re-check
; existing directory attributes before enumerating only its own entries.
Function EmptyOrMissing
  Pop $0
  System::Call 'kernel32::GetFileAttributesW(w r0) i.r1 ?e'
  Pop $2
  IntCmp $1 -1 empty_missing 0 0
  IntOp $2 $1 & 0x410
  IntCmp $2 0x10 0 empty_no empty_no
  ClearErrors
  FindFirst $1 $2 "$0\*"
  IfErrors empty_no
empty_loop:
  StrCmp $2 "" empty_yes_close
  StrCmp $2 "." empty_next
  StrCmp $2 ".." empty_next
  FindClose $1
  Goto empty_no
empty_next:
  ClearErrors
  FindNext $1 $2
  IfErrors empty_yes_close
  Goto empty_loop
empty_yes_close:
  FindClose $1
  Push "yes"
  Return
empty_missing:
  IntCmp $2 2 empty_yes
  IntCmp $2 3 empty_yes empty_no empty_no
empty_yes:
  Push "yes"
  Return
empty_no:
  Push "no"
FunctionEnd
