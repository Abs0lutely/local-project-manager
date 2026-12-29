Var MaintenanceRoot
Var MaintenanceData
Var MaintenanceStage

; Only the interactive installer may enter the existing-product branch.
Function SelectMaintenanceMode
  ReadRegStr $MaintenanceRoot HKCU "${PANDIAN_REG}" "InstallLocation"
  StrCmp $MaintenanceRoot "" yes
  IfSilent no
  StrCmp $RequestedProgram "" registered
  StrCmp $RequestedProgram $MaintenanceRoot 0 no
registered:
  StrCpy $INSTDIR $MaintenanceRoot
  ReadRegStr $MaintenanceVersion HKCU "${PANDIAN_REG}" "DisplayVersion"
  StrCpy $MaintenanceCliSha "${APP_CLI_SHA}"
  StrCmp $MaintenanceVersion "${APP_VERSION}" yes
  StrCmp $MaintenanceVersion "${OLD_VERSION}" 0 no
  StrCpy $MaintenanceCliSha "${OLD_CLI_SHA}"
yes:
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

!macro RequireMaintenanceFile Name
  Push "$ProgramCanon\${Name}"
  Call CheckOwnedFile
  Pop $0
  StrCmp $0 "present" 0 no
!macroend

; Hash the embedded build's exact manifest before interpreting its payload.
; The caller has already checked each installed file is ordinary and unlocked.
; No catalog or program is opened for execution.
!macro VerifyPayload Build
Function VerifyMaintenancePayload${Build}
  Pop $0
  System::Call 'kernel32::SetEnvironmentVariableW(w "PANDIAN_REINSTALL_ROOT", w r0) i.r1'
  IntCmp $1 0 no
  nsExec::ExecToStack /TIMEOUT=60000 '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -Command "$$ErrorActionPreference=$\'Stop$\';function Get-PandianDigest($$p){$$f=[IO.File]::OpenRead($$p);try{$$s=[Security.Cryptography.SHA256]::Create();try{[BitConverter]::ToString($$s.ComputeHash($$f)).Replace($\'-$\',$\'$\')}finally{$$s.Dispose()}}finally{$$f.Dispose()}};$$r=$$env:PANDIAN_REINSTALL_ROOT;$$p=Join-Path $$r $\'MANIFEST-INSTALLED.json$\';$$f=[IO.File]::OpenRead($$p);try{if($$f.Length -ne ${${Build}_MANIFEST_BYTES} -or (Get-PandianDigest $$p) -ine $\'${${Build}_MANIFEST_SHA}$\'){exit 2};$$m=[IO.File]::ReadAllText($$p)|ConvertFrom-Json}finally{$$f.Dispose()};if($$m.source.commit -cne $\'${${Build}_COMMIT}$\' -or $$m.source.tree -cne $\'${${Build}_TREE}$\'){exit 2};foreach($$i in $$m.payload.psobject.Properties){if((Get-PandianDigest (Join-Path $$r $$i.Name)) -ine $$i.Value.sha256){exit 2}};exit 0"'
  Pop $0
  Pop $1
  System::Call 'kernel32::SetEnvironmentVariableW(w "PANDIAN_REINSTALL_ROOT", p 0)'
  StrCmp $0 "0" 0 no
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd
!macroend
!insertmacro VerifyPayload APP
!insertmacro VerifyPayload OLD



Var MaintenanceCatalogOK
!macro MaintenanceCopy Variable Name
  Push ${Variable}
  Push "${Name}"
  Call CopyOwnedCatalogHandle
  Pop $0
  StrCmp $0 "yes" 0 close
!macroend
!macro MaintenanceAbsent Variable Name
  Push ${Variable}
  Push "${Name}"
  Call StillAbsentCompanion
  Pop $0
  StrCmp $0 "yes" 0 close
!macroend
!macro MaintenanceClose Variable
  StrCmp ${Variable} "0" +4
  StrCmp ${Variable} "-1" +3
  System::Call 'kernel32::CloseHandle(p ${Variable})'
  StrCpy ${Variable} "0"
!macroend

; This is only a transient verification copy, never a recovery point.
; The original DB and existing SQLite companions are held read-only.
Function VerifyMaintenanceCatalog
  StrCpy $DataDbHandle "0"
  StrCpy $DataWalHandle "0"
  StrCpy $DataShmHandle "0"
  StrCpy $DataJournalHandle "0"
  StrCpy $DataCliHandle "0"
  StrCpy $DataSnapshot ""
  StrCpy $MaintenanceCatalogOK "no"
  StrCmp $CatalogEmpty "yes" empty
  Push "catalog.sqlite3"
  Call OpenOwnedCatalogFile
  Pop $DataDbHandle
  StrCmp $DataDbHandle "-1" close
  StrCmp $DataDbHandle "0" close
  Push "catalog.sqlite3-wal"
  Call OpenOwnedCatalogFile
  Pop $DataWalHandle
  StrCmp $DataWalHandle "-1" close
  Push "catalog.sqlite3-shm"
  Call OpenOwnedCatalogFile
  Pop $DataShmHandle
  StrCmp $DataShmHandle "-1" close
  Push "catalog.sqlite3-journal"
  Call OpenOwnedCatalogFile
  Pop $DataJournalHandle
  StrCmp $DataJournalHandle "-1" close
  Push $DataWalHandle
  Push "catalog.sqlite3-wal"
  Call CheckOwnedCompanionHeader
  Pop $0
  StrCmp $0 "yes" 0 close
  Push $DataShmHandle
  Push "catalog.sqlite3-shm"
  Call CheckOwnedCompanionHeader
  Pop $0
  StrCmp $0 "yes" 0 close
  Push $DataJournalHandle
  Push "catalog.sqlite3-journal"
  Call CheckOwnedCompanionHeader
  Pop $0
  StrCmp $0 "yes" 0 close
  InitPluginsDir
  ClearErrors
  GetTempFileName $DataSnapshot "$PLUGINSDIR"
  IfErrors no_snapshot
  Delete "$DataSnapshot"
  IfErrors no_snapshot
  System::Call 'kernel32::CreateDirectoryW(w "$DataSnapshot", p 0) i.r0'
  IntCmp $0 0 no_snapshot
  !insertmacro MaintenanceCopy $DataDbHandle "catalog.sqlite3"
  !insertmacro MaintenanceCopy $DataWalHandle "catalog.sqlite3-wal"
  !insertmacro MaintenanceCopy $DataShmHandle "catalog.sqlite3-shm"
  !insertmacro MaintenanceCopy $DataJournalHandle "catalog.sqlite3-journal"
  Call VerifySnapshotNative
  Pop $0
  StrCmp $0 "yes" 0 close
  !insertmacro MaintenanceAbsent $DataWalHandle "catalog.sqlite3-wal"
  !insertmacro MaintenanceAbsent $DataShmHandle "catalog.sqlite3-shm"
  !insertmacro MaintenanceAbsent $DataJournalHandle "catalog.sqlite3-journal"
  StrCpy $MaintenanceCatalogOK "yes"
  Goto close
no_snapshot:
  StrCpy $DataSnapshot ""
close:
  !insertmacro MaintenanceClose $DataDbHandle
  !insertmacro MaintenanceClose $DataWalHandle
  !insertmacro MaintenanceClose $DataShmHandle
  !insertmacro MaintenanceClose $DataJournalHandle
  !insertmacro MaintenanceClose $DataCliHandle
  StrCmp $DataSnapshot "" done
  Delete "$DataSnapshot\catalog.sqlite3"
  Delete "$DataSnapshot\catalog.sqlite3-wal"
  Delete "$DataSnapshot\catalog.sqlite3-shm"
  Delete "$DataSnapshot\catalog.sqlite3-journal"
  RMDir "$DataSnapshot"
done:
  Push $MaintenanceCatalogOK
  Return
empty:
  ; An actually empty directory stays uninitialized; do not create a DB.
  Push "yes"
FunctionEnd

Function ValidateMaintenance
  Call ValidateProgramDirectory
  Pop $0
  StrCmp $0 "yes" 0 no
  StrCpy $FailureReason "无法核实此盘点安装的登记、安装标志或启动快捷方式。"
  StrCmp $ProgramCanon $MaintenanceRoot 0 no
  Call ValidateLifecycle
  Pop $0
  StrCmp $0 "yes" 0 no

  StrCpy $FailureReason "盘点程序文件缺失、正被占用或无法安全访问。请关闭当前安装的盘点窗口和命令行后重试。"
  !insertmacro RequireMaintenanceFile "Uninstall.exe"
  !insertmacro ForInstalledPayload RequireMaintenanceFile
  StrCpy $FailureReason "此安装和本安装包的构建无法精确匹配。仅支持完整的当前构建或已核准的直接前代。"
  Push $ProgramCanon
  StrCmp $MaintenanceVersion "${OLD_VERSION}" 0 current
  Call VerifyMaintenancePayloadOLD
  Goto verified
current:
  Call VerifyMaintenancePayloadAPP
verified:
  Pop $0
  StrCmp $0 "yes" 0 no

  StrCpy $FailureReason "原台账目录缺失、不可写或无法核实。请检查原数据位置后重试。"
  Call ReadSelectedData
  Pop $0
  StrCmp $0 "yes" 0 no
  StrCmp $SelectedCustom "" 0 selected
  StrCpy $SelectedCustom "$LOCALAPPDATA\Pandian\m0-catalog"
selected:
  Push $SelectedCustom
  Call CheckDisjoint
  Pop $0
  StrCmp $0 "yes" 0 no
  Push $DataCanon
  Call ExistingCatalogUsable
  Pop $0
  StrCmp $0 "yes" 0 no
  StrCmp $MaintenanceVersion "${OLD_VERSION}" 0 check_catalog
  StrCpy $FailureReason "升级需要原位置已有可备份的健康台账。未创建台账或替换程序。"
  StrCmp $CatalogEmpty "yes" no
check_catalog:
  Call VerifyMaintenanceCatalog
  Pop $0
  StrCmp $0 "yes" 0 no
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

Function PrepareInstallPage
  StrCmp $MaintenanceRoot "" fresh
  Call ValidateMaintenance
  Pop $0
  StrCmp $0 "yes" ask
  MessageBox MB_OK|MB_ICONSTOP "$FailureReason"
  SetErrorLevel 2
  Quit
ask:
  StrCpy $MaintenanceData $DataCanon
  StrCmp $MaintenanceVersion "${OLD_VERSION}" 0 reinstall
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "升级盘点 $MaintenanceVersion 到 ${APP_VERSION}？$\r$\n程序：$ProgramCanon$\r$\n台账：$MaintenanceData$\r$\n$\r$\n将先创建并核对台账备份，再更新程序。保留数据位置和快捷方式。" IDYES confirmed
  Goto cancelled
reinstall:
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "重新安装当前构建？$\r$\n$\r$\n程序：$ProgramCanon$\r$\n台账：$MaintenanceData$\r$\n$\r$\n仅替换已核实的同构建程序文件。保留数据位置、台账和现有快捷方式。" IDYES confirmed
cancelled:
  SetErrorLevel 1
  Quit
confirmed:
  Abort ; Skip the directory picker. Existing installations stay at their registered path.
fresh:
FunctionEnd

!macro ReplaceMaintenanceFile Name
  ; Same-volume replace. An earlier successful replacement has identical
  ; bytes. A failure can leave the old target in place without rollback.
  Push "$ProgramCanon\${Name}"
  Call CheckOwnedFile
  Pop $0
  StrCmp $0 "present" 0 replace_failed
  System::Call 'kernel32::MoveFileExW(w "$MaintenanceStage\${Name}", w "$ProgramCanon\${Name}", i 9) i.r0'
  IntCmp $0 0 replace_failed
!macroend

!macro RemoveMaintenanceFile Name
  Delete "$MaintenanceStage\${Name}"
!macroend

Function CleanMaintenanceStage
  Push $MaintenanceStage
  Call GuardCanonical
  Pop $0
  StrCmp $0 $MaintenanceStage 0 done
  !insertmacro ForInstalledPayload RemoveMaintenanceFile
  !insertmacro PruneMaintenanceStage
  RMDir "$MaintenanceStage"
done:
FunctionEnd

!include "upgrade.nsh"

Function MaintainInstallation
  Call ValidateProgramDirectory
  Pop $0
  StrCmp $0 "yes" 0 no
  StrCpy $FailureReason "原安装在确认后发生变化。请重新打开安装包核对。"
  StrCmp $ProgramCanon $MaintenanceRoot 0 no
  Call ValidateLifecycle
  Pop $0
  StrCmp $0 "yes" 0 no

  ; GetTempFileName reserves a fresh ordinary file. CreateDirectory must
  ; actually create the staging directory before we write into it.
  StrCpy $FailureReason "无法在安装目录暂存程序文件，现有程序和台账保持原样。"
  ClearErrors
  GetTempFileName $MaintenanceStage "$ProgramCanon"
  IfErrors no
  Delete "$MaintenanceStage"
  IfErrors no
  System::Call 'kernel32::CreateDirectoryW(w "$MaintenanceStage", p 0) i.r0'
  IntCmp $0 0 no
  Push $MaintenanceStage
  Call GuardCanonical
  Pop $0
  StrCmp $0 $MaintenanceStage 0 no
  ClearErrors
  SetOutPath "$MaintenanceStage"
  IfErrors stage_failed
  Call ExtractInstalledPayload
  IfErrors stage_failed
  Push $MaintenanceStage
  Call VerifyMaintenancePayloadAPP
  Pop $0
  StrCmp $0 "yes" 0 stage_failed

  ; Leave staging, then check the installed build and its selected data again.
  SetOutPath "$ProgramCanon"
  Call ValidateMaintenance
  Pop $0
  StrCmp $0 "yes" 0 check_failed
  StrCpy $FailureReason "台账位置在确认后发生变化。请重新打开安装包核对。"
  StrCmp $MaintenanceData $DataCanon 0 check_failed
  StrCmp $MaintenanceVersion "${OLD_VERSION}" 0 reinstall
  Call UpgradeInstalled
  Return
reinstall:
  !insertmacro ForInstalledPayload ReplaceMaintenanceFile
  Call CleanMaintenanceStage
  DetailPrint "已重新安装当前构建。原台账位置保持不变。"
  Push "yes"
  Return
replace_failed:
  StrCpy $FailureReason "重装文件替换未完成。已替换的文件与原构建相同。请关闭占用程序后重试。原台账未改动。"
stage_failed:
  SetOutPath "$ProgramCanon"
check_failed:
  Call CleanMaintenanceStage
no:
  Push "no"
FunctionEnd
