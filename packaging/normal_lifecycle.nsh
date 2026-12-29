!define PANDIAN_REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\Abs0lutely.Pandian.Rebuild"
!define PANDIAN_OWNER "Abs0lutely.Pandian.Rebuild.NormalInstalledV1"
!define PANDIAN_NAME "盘点（预览版）"
!define PANDIAN_VERSION "${APP_VERSION}"
!define PANDIAN_PUBLISHER "Abs0lutely"
!define PANDIAN_MENU "$SMPROGRAMS\盘点（Abs0lutely）"
!define PANDIAN_LINK "$SMPROGRAMS\盘点（Abs0lutely）\盘点.lnk"

Var MaintenanceVersion
Var MaintenanceCliSha
Var LifecycleRegHandle
Var LifecycleRegCount
Var LifecycleMenuOwned
Var LifecycleRoot
Var LifecyclePath
Var LifecycleParent
Var LifecycleCommand
Var LifecycleLink
!include "owned_data_uninstall.nsh"

; The preflight rejects even an existing empty product registration/menu.
; It never appropriates a previous or third-party install.
Function LifecycleFree
  System::Call 'advapi32::RegOpenKeyExW(i 0x80000001, w "${PANDIAN_REG}", i 0, i 0x20119, *p .r0) i.r1'
  IntCmp $1 0 occupied
  IntCmp $1 2 0 no no
  Push "${PANDIAN_MENU}"
  Call GuardCanonical
  Pop $0
  StrCmp $0 "" no
  System::Call 'kernel32::GetFileAttributesW(w "${PANDIAN_MENU}") i.r1 ?e'
  Pop $2
  IntCmp $1 -1 absent no no
absent:
  IntCmp $2 2 yes
  IntCmp $2 3 yes no no
occupied:
  System::Call 'advapi32::RegCloseKey(p r0)'
no:
  Push "no"
  Return
yes:
  Push "yes"
FunctionEnd

; Validate a real shortcut without executing it. No arbitrary script is read.
; The only process-local variables carry the known selected root and link.
!macro LifecycleLinkCheck Prefix
Function ${Prefix}LifecycleLinkCheck
  StrCpy $LifecycleLink "${PANDIAN_LINK}"
  Push "${PANDIAN_MENU}"
  Call ${Prefix}GuardCanonical
  Pop $0
  StrCmp $0 "" no
  System::Call 'kernel32::GetFileAttributesW(w "$LifecycleLink") i.r1 ?e'
  Pop $2
  IntCmp $1 -1 absent 0 0
  IntOp $1 $1 & 0x410
  IntCmp $1 0 0 no no
  System::Call 'kernel32::SetEnvironmentVariableW(w "PANDIAN_SETUP_LINK_CHECK", w "$LifecycleLink") i.r0'
  IntCmp $0 0 no
  System::Call 'kernel32::SetEnvironmentVariableW(w "PANDIAN_SETUP_ROOT_CHECK", w "$LifecycleRoot") i.r0'
  IntCmp $0 0 clear_no
  nsExec::ExecToStack /TIMEOUT=5000 '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -Command "$$ErrorActionPreference=$\'Stop$\';$$s=(New-Object -ComObject WScript.Shell).CreateShortcut($$env:PANDIAN_SETUP_LINK_CHECK);$$r=$$env:PANDIAN_SETUP_ROOT_CHECK;if($$s.TargetPath -ine (Join-Path $$r $\'lpm-desktop.exe$\') -or $$s.WorkingDirectory -ine $$r -or $$s.Arguments -ne $\'$\'){exit 2};exit 0"'
  Pop $0
  Pop $1
  StrCpy $2 $0
  System::Call 'kernel32::SetEnvironmentVariableW(w "PANDIAN_SETUP_LINK_CHECK", p 0)'
  System::Call 'kernel32::SetEnvironmentVariableW(w "PANDIAN_SETUP_ROOT_CHECK", p 0)'
  StrCmp $2 "0" owned no
clear_no:
  System::Call 'kernel32::SetEnvironmentVariableW(w "PANDIAN_SETUP_LINK_CHECK", p 0)'
  Goto no
owned:
  Push "owned"
  Return
absent:
  IntCmp $2 2 missing
  IntCmp $2 3 missing no no
missing:
  Push "missing"
  Return
no:
  Push "no"
FunctionEnd
!macroend
!insertmacro LifecycleLinkCheck ""
!insertmacro LifecycleLinkCheck "un."

; Atomically claim a newly-created key; no write to an existing key.
Function LifecycleClaimReg
  StrCpy $LifecycleRegHandle ""
  StrCpy $LifecycleRegCount 0
  System::Call 'advapi32::RegCreateKeyExW(i 0x80000001, w "${PANDIAN_REG}", i 0, p 0, i 0, i 0x2011f, p 0, *p .r0, *i .r1) i.r2'
  IntCmp $2 0 0 no no
  IntCmp $1 1 created
  System::Call 'advapi32::RegCloseKey(p r0)'
  Goto no
created:
  StrCpy $LifecycleRegHandle $0
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

Function LifecycleWriteValue
  Pop $0
  Pop $1
  StrLen $2 $0
  IntOp $2 $2 + 1
  IntOp $2 $2 * 2
  System::Call 'advapi32::RegSetValueExW(p $LifecycleRegHandle, w r1, i 0, i 1, w r0, i r2) i.r3'
  IntCmp $3 0 good no no
good:
  IntOp $LifecycleRegCount $LifecycleRegCount + 1
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

!macro LifecycleValue Name Value
  Push "${Name}"
  Push "${Value}"
  Call LifecycleWriteValue
  Pop $0
  StrCmp $0 "yes" +2
  Goto failed
!macroend

Function LifecycleRollbackReg
  StrCmp $LifecycleRegHandle "" done
  ; Only the held key claimed as new in this installer is eligible. Retain
  ; anything with extra values/subkeys or a changed ownership value.
  System::Call 'advapi32::RegQueryInfoKeyW(p $LifecycleRegHandle, p 0, p 0, p 0, *i .r1, p 0, p 0, *i .r2, p 0, p 0, p 0, p 0) i.r0'
  IntCmp $0 0 0 close_only close_only
  IntCmp $1 0 0 close_only close_only
  IntCmp $2 $LifecycleRegCount 0 close_only close_only
  IntCmp $LifecycleRegCount 0 remove
  ReadRegStr $3 HKCU "${PANDIAN_REG}" "PandianOwner"
  StrCmp $3 "${PANDIAN_OWNER}" 0 close_only
remove:
  System::Call 'advapi32::RegCloseKey(p $LifecycleRegHandle)'
  System::Call 'advapi32::RegDeleteKeyExW(i 0x80000001, w "${PANDIAN_REG}", i 0x100, i 0) i.r0'
  Goto done
close_only:
  System::Call 'advapi32::RegCloseKey(p $LifecycleRegHandle)'
done:
  StrCpy $LifecycleRegHandle ""
FunctionEnd

Function RegisterFreshLifecycle
  StrCpy $LifecycleRoot $INSTDIR
  StrCpy $LifecycleRegHandle ""
  StrCpy $LifecycleMenuOwned "no"
  Call LifecycleFree
  Pop $0
  StrCmp $0 "yes" 0 failed
  ClearErrors
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors failed
  System::Call 'kernel32::CreateDirectoryW(w "${PANDIAN_MENU}", p 0) i.r0'
  IntCmp $0 0 failed
  StrCpy $LifecycleMenuOwned "yes"
  ClearErrors
  SetOutPath "$INSTDIR"
  CreateShortCut "${PANDIAN_LINK}" "$INSTDIR\lpm-desktop.exe" "" "$INSTDIR\lpm-desktop.exe"
  IfErrors failed
  Call LifecycleLinkCheck
  Pop $0
  StrCmp $0 "owned" 0 failed
  Call LifecycleClaimReg
  Pop $0
  StrCmp $0 "yes" 0 failed
  StrCpy $LifecycleCommand '"$INSTDIR\Uninstall.exe"'
  !insertmacro LifecycleValue "PandianOwner" "${PANDIAN_OWNER}"
  !insertmacro LifecycleValue "InstallLocation" "$INSTDIR"
  !insertmacro LifecycleValue "UninstallString" "$LifecycleCommand"
  !insertmacro LifecycleValue "DisplayVersion" "${PANDIAN_VERSION}"
  !insertmacro LifecycleValue "Publisher" "${PANDIAN_PUBLISHER}"
  StrCmp $CreatedDataPath "" no_created_data
  !insertmacro LifecycleValue "CreatedDataPath" "$CreatedDataPath"
  !insertmacro LifecycleValue "CreatedDataSource" "auto-sibling-v1"
  !insertmacro LifecycleValue "CreatedDataIdentity" "$CreatedDataIdentity"
  !insertmacro LifecycleValue "CreatedConfigIdentity" "$CreatedConfigIdentity"
no_created_data:
  ; Write DisplayName last, so incomplete registration isn't an ARP item.
  !insertmacro LifecycleValue "DisplayName" "${PANDIAN_NAME}"
  System::Call 'advapi32::RegCloseKey(p $LifecycleRegHandle)'
  StrCpy $LifecycleRegHandle ""
  Push "yes"
  Return
failed:
  Call LifecycleRollbackReg
  StrCmp $LifecycleMenuOwned "yes" 0 no
  Call LifecycleLinkCheck
  Pop $0
  StrCmp $0 "owned" 0 prune
  Delete "${PANDIAN_LINK}"
prune:
  RMDir "${PANDIAN_MENU}"
no:
  ; Do not erase the program directory or the new/existing data binding.
  ; No fake success: the user can retry at a new empty program location.
  Push "no"
FunctionEnd

; The registration, exact marker and shortcut bind actions to this installed root.
!macro ValidateOwnedLifecycle Prefix AllowMissingLink
Function ${Prefix}ValidateLifecycle
  Push $INSTDIR
  Call ${Prefix}GuardCanonical
  Pop $LifecycleRoot
  StrCmp $LifecycleRoot "" invalid
  StrLen $0 $LifecycleRoot
  IntCmp $0 3 invalid invalid 0
  StrCmp $LifecycleRoot $INSTDIR 0 invalid
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "PandianOwner"
  StrCmp $0 "${PANDIAN_OWNER}" 0 invalid
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "InstallLocation"
  StrCmp $0 $LifecycleRoot 0 invalid
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "UninstallString"
  StrCmp $0 '"$LifecycleRoot\Uninstall.exe"' 0 invalid
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "DisplayVersion"
!if "${Prefix}" == ""
  StrCmp $0 $MaintenanceVersion 0 invalid
!else
  StrCmp $0 "${PANDIAN_VERSION}" 0 invalid
!endif
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "DisplayName"
  StrCmp $0 "${PANDIAN_NAME}" 0 invalid
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "Publisher"
  StrCmp $0 "${PANDIAN_PUBLISHER}" 0 invalid
  System::Call 'advapi32::RegOpenKeyExW(i 0x80000001, w "${PANDIAN_REG}", i 0, i 0x20119, *p .r3) i.r0'
  IntCmp $0 0 0 invalid invalid
  System::Call 'advapi32::RegQueryInfoKeyW(p r3, p 0, p 0, p 0, *i .r1, p 0, p 0, *i .r2, p 0, p 0, p 0, p 0) i.r0'
  System::Call 'advapi32::RegCloseKey(p r3)'
  IntCmp $0 0 0 invalid invalid
  IntCmp $1 0 0 invalid invalid
  StrCmp $2 6 check_marker
  StrCmp $2 10 0 invalid
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "CreatedDataSource"
  StrCmp $0 "auto-sibling-v1" 0 invalid
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "CreatedDataPath"
  StrCmp $0 "$LifecycleRoot-data\m0-catalog" 0 invalid
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "CreatedDataIdentity"
  StrCmp $0 "" invalid
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "CreatedConfigIdentity"
  StrCmp $0 "" invalid
check_marker:
  System::Call 'kernel32::GetFileAttributesW(w "$LifecycleRoot\PANDIAN-NORMAL.marker") i.r0'
  IntCmp $0 -1 invalid
  IntOp $0 $0 & 0x410
  IntCmp $0 0 0 invalid invalid
  ClearErrors
  FileOpen $0 "$LifecycleRoot\PANDIAN-NORMAL.marker" r
  IfErrors invalid
  FileSeek $0 0 END $1
  IntCmp $1 25 0 marker_bad marker_bad
  FileSeek $0 0 SET
  FileRead $0 $1
  FileClose $0
  StrCmp $1 "PandianNormalInstalledV1$\n" 0 invalid
  Call ${Prefix}LifecycleLinkCheck
  Pop $0
  StrCmp $0 "owned" valid
  !if "${AllowMissingLink}" == "yes"
    StrCmp $0 "missing" valid
  !endif
  Goto invalid
marker_bad:
  FileClose $0
invalid:
  Push "no"
  Return
valid:
  Push "yes"
FunctionEnd
!macroend
!insertmacro ValidateOwnedLifecycle "un." "yes"
!insertmacro ValidateOwnedLifecycle "" "no"

; Exact ordinary file, canonical parent. Refuse ambiguity or locked files.
; Missing known paths are OK on a retry after partial payload removal.
!macro CheckOwnedFile Prefix
Function ${Prefix}CheckOwnedFile
  Pop $LifecyclePath
  ${GetParent} "$LifecyclePath" $LifecycleParent
  Push $LifecycleParent
  Call ${Prefix}GuardCanonical
  Pop $0
  StrCmp $0 $LifecycleParent 0 no
  System::Call 'kernel32::GetFileAttributesW(w "$LifecyclePath") i.r1 ?e'
  Pop $2
  IntCmp $1 -1 missing 0 0
  IntOp $1 $1 & 0x410
  IntCmp $1 0 0 no no
  System::Call 'kernel32::CreateFileW(w "$LifecyclePath", i 0x40010000, i 0, p 0, i 3, i 0x00200000, p 0) p.r2'
  IntCmp $2 -1 no
  System::Call 'kernel32::CloseHandle(p r2)'
  Push "present"
  Return
missing:
  IntCmp $2 2 absent
  IntCmp $2 3 absent no no
absent:
  Push "missing"
  Return
no:
  Push "no"
FunctionEnd
!macroend
!insertmacro CheckOwnedFile "un."
!insertmacro CheckOwnedFile ""

Function un.DeleteOwnedFile
  Call un.CheckOwnedFile
  Pop $0
  StrCmp $0 "missing" yes
  StrCmp $0 "present" 0 no
  ClearErrors
  Delete "$LifecyclePath"
  IfErrors no
  System::Call 'kernel32::GetFileAttributesW(w "$LifecyclePath") i.r1 ?e'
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

Function un.PruneOwnedDirectory
  Pop $LifecyclePath
  Push $LifecyclePath
  Call un.GuardCanonical
  Pop $0
  StrCmp $0 $LifecyclePath 0 done
  ; RMDir without /r only removes an ordinary empty directory.
  RMDir "$LifecyclePath"
done:
FunctionEnd

Function un.CheckLifecycleLocks
  Push "$INSTDIR\lpm-desktop.exe"
  Call un.CheckOwnedFile
  Pop $0
  StrCmp $0 "no" no
  Push "$INSTDIR\lpm.exe"
  Call un.CheckOwnedFile
  Pop $0
  StrCmp $0 "no" no
  Push "$INSTDIR\PANDIAN-NORMAL.marker"
  Call un.CheckOwnedFile
  Pop $0
  StrCmp $0 "present" 0 no
  Push "$INSTDIR\Uninstall.exe"
  Call un.CheckOwnedFile
  Pop $0
  StrCmp $0 "present" 0 no
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

Function un.onInit
  StrCpy $DataClearWanted "no"
  SetShellVarContext current
  SetRegView 64
  Call un.ValidateLifecycle
  Pop $0
  StrCmp $0 "yes" 0 invalid
  Call un.CheckLifecycleLocks
  Pop $0
  StrCmp $0 "yes" ready
  StrCpy $FailureReason "请先关闭此安装目录中的盘点窗口和命令行程序，并关闭占用程序文件的其他应用，然后重新卸载。没有移除文件。"
  Goto reject
invalid:
  StrCpy $FailureReason "无法核对本次正常安装的登记、程序目录或快捷方式。没有移除任何文件或数据。"
reject:
  IfSilent exit
  MessageBox MB_OK|MB_ICONSTOP "$FailureReason"
exit:
  SetErrorLevel 2
  Abort
ready:
FunctionEnd

Section "Uninstall"
  Call un.ValidateLifecycle
  Pop $0
  StrCmp $0 "yes" 0 uninstall_failed
  Call un.CheckLifecycleLocks
  Pop $0
  StrCmp $0 "yes" 0 uninstall_failed
  ; A silent invocation or an unchecked choice never opens SQLite.
  IfSilent retain_data
  StrCmp $DataClearWanted "yes" 0 retain_data
  Call un.ClearOwnedData
  Pop $0
  StrCmp $0 "yes" retain_data
  StrCpy $FailureReason "无法完整核实或清除本次台账及绑定，卸载未完成。程序和卸载登记仍保留；不会将未确认清除的记录当作成功，也不会悄悄改用默认空台账。请核对数据位置和占用情况，或重新选择仅卸载程序。"
  Goto report_failure
retain_data:
  SetOutPath "$TEMP"
  !insertmacro RemoveInstalledPayload
  !insertmacro PruneInstalledDirectories
  ; Marker and the actual uninstaller remain available until known payload
  ; removal succeeds. A locked payload failure is retryable.
  Call un.ValidateLifecycle
  Pop $0
  StrCmp $0 "yes" 0 uninstall_failed
  Call un.LifecycleLinkCheck
  Pop $0
  StrCmp $0 "missing" link_done
  StrCmp $0 "owned" 0 uninstall_failed
  Push "${PANDIAN_LINK}"
  Call un.DeleteOwnedFile
  Pop $0
  StrCmp $0 "yes" 0 uninstall_failed
link_done:
  Push "${PANDIAN_MENU}"
  Call un.PruneOwnedDirectory
  Call un.ValidateLifecycle
  Pop $0
  StrCmp $0 "yes" 0 uninstall_failed
  Call un.CheckLifecycleLocks
  Pop $0
  StrCmp $0 "yes" 0 uninstall_failed
  System::Call 'advapi32::RegDeleteKeyExW(i 0x80000001, w "${PANDIAN_REG}", i 0x100, i 0) i.r0'
  IntCmp $0 0 0 uninstall_failed uninstall_failed
  Push "$INSTDIR\PANDIAN-NORMAL.marker"
  Call un.DeleteOwnedFile
  Pop $0
  StrCmp $0 "yes" 0 final_remnants
  Push "$INSTDIR\Uninstall.exe"
  Call un.DeleteOwnedFile
  Pop $0
  StrCmp $0 "yes" 0 final_remnants
  Push "$INSTDIR"
  Call un.PruneOwnedDirectory
  Goto complete
final_remnants:
  StrCpy $FailureReason "程序文件和卸载登记已移除，但有安装标记或卸载器残留，无法完全清理。此时不能从应用列表重试；请等待占用释放后核对残留。未选择清除的台账、共享缓存、日志及其他文件均保留。"
  Goto report_failure
uninstall_failed:
  StrCmp $DataClearWanted "yes" 0 retained_failure
  StrCpy $FailureReason "程序卸载未完整完成（可能有程序文件被占用，或登记/快捷方式已变化）。若本轮已确认清除本次台账，它不会恢复；其他数据、共享缓存、日志及未处理文件仍保留。请核对后重试。"
  Goto report_failure
retained_failure:
  StrCpy $FailureReason "卸载未完整完成（可能有程序文件被占用，或登记/快捷方式已变化）。已保留原台账、配置、缓存、日志及未处理文件。请关闭占用的程序再重试。"
report_failure:
  IfSilent fail_exit
  MessageBox MB_OK|MB_ICONSTOP "$FailureReason"
fail_exit:
  SetErrorLevel 2
  Abort
complete:
  SetErrorLevel 0
SectionEnd