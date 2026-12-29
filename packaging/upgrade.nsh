Var UpgradeId
Var UpgradeCount
Var UpgradeRecovery

; The old CLI alone creates the snapshot. The new CLI independently checks
; the exact ID against all three receipts, the sealed bytes and business rows.
Function BackupForUpgrade
  StrCpy $DataCliHandle "0"
  Push $ProgramCanon
  Push $MaintenanceCliSha
  Call PinCatalogCli
  Pop $0
  StrCmp $0 "yes" 0 failed
  nsExec::ExecToStack '"$ProgramCanon\lpm.exe" --json --data-dir "$MaintenanceData" backup create --catalog'
  Pop $0
  Pop $DataHealthOutput
  StrCmp $0 "0" 0 failed
  !insertmacro MaintenanceClose $DataCliHandle
  Push $DataHealthOutput
  Push '"backup_id":"'
  Call DataHasText
  ; DataHasText leaves the matching offset in $0 and the length in $1.
  Pop $6
  StrCmp $6 "yes" 0 failed
  IntOp $1 $0 + $1
  StrCpy $UpgradeId $DataHealthOutput 32 $1
  IntOp $1 $1 + 32
  StrCpy $2 $DataHealthOutput 1 $1
  StrCmp $2 '"' 0 failed
  StrCpy $4 0
hex:
  StrCpy $5 $UpgradeId 1 $4
  Push "0123456789abcdef"
  Push $5
  Call DataHasText
  Pop $0
  StrCmp $0 "yes" 0 failed
  IntOp $4 $4 + 1
  IntCmp $4 32 verify hex failed
verify:
  Push $MaintenanceStage
  Push "${APP_CLI_SHA}"
  Call PinCatalogCli
  Pop $0
  StrCmp $0 "yes" 0 failed
  nsExec::ExecToStack '"$MaintenanceStage\lpm.exe" --json --data-dir "$MaintenanceData" backup verify-upgrade $UpgradeId'
  Pop $0
  Pop $DataHealthOutput
  StrCmp $0 "0" 0 failed
  Push $DataHealthOutput
  Push '"backup_id":"$UpgradeId"'
  Call DataHasText
  Pop $0
  StrCmp $0 "yes" 0 failed
  !insertmacro MaintenanceClose $DataCliHandle
  DetailPrint "已验证台账备份：$UpgradeId"
  Push "yes"
  Return
failed:
  !insertmacro MaintenanceClose $DataCliHandle
  Push "no"
FunctionEnd

; Save old bytes on the same volume. A failed move leaves the destination
; in place. Only reverse successful moves, preserving recovery files on error.
!macro InstallUpgradeFile Name Index
  Push "$ProgramCanon\${Name}"
  Call CheckOwnedFile
  Pop $0
  StrCmp $0 "present" 0 rollback
  System::Call 'kernel32::CopyFileW(w "$ProgramCanon\${Name}", w "$MaintenanceStage\old-${Index}", i 1) i.r0'
  IntCmp $0 0 rollback
  System::Call 'kernel32::MoveFileExW(w "$MaintenanceStage\${Name}", w "$ProgramCanon\${Name}", i 9) i.r0'
  IntCmp $0 0 rollback
  StrCpy $UpgradeCount ${Index}
!macroend

!macro RestoreUpgradeFile Name Index
  IntCmp $UpgradeCount ${Index} 0 restored_${Index} 0
  System::Call 'kernel32::MoveFileExW(w "$MaintenanceStage\old-${Index}", w "$ProgramCanon\${Name}", i 9) i.r0'
  IntCmp $0 0 0 restored_${Index} restored_${Index}
  StrCpy $UpgradeRecovery "failed"
restored_${Index}:
!macroend

!macro DiscardUpgradeFile Name Index
  Delete "$MaintenanceStage\old-${Index}"
!macroend

Function UpgradeInstalled
  StrCpy $FailureReason "未能暂存新版卸载器。原安装未替换。"
  ClearErrors
  WriteUninstaller "$MaintenanceStage\Uninstall.exe"
  IfErrors failed
  StrCpy $FailureReason "未能创建或验证升级备份。程序和数据绑定未替换。请核对台账备份记录后重试。"
  Call BackupForUpgrade
  Pop $0
  StrCmp $0 "yes" 0 failed
  Call ValidateMaintenance
  Pop $0
  StrCmp $0 "yes" 0 failed
  StrCpy $FailureReason "数据位置已改变。已保留备份，程序未替换。"
  StrCmp $DataCanon $MaintenanceData 0 failed
  StrCpy $UpgradeCount 0
  StrCpy $UpgradeRecovery "ok"
  !insertmacro InstallUpgradeFiles
  Push $ProgramCanon
  Call VerifyMaintenancePayloadAPP
  Pop $0
  StrCmp $0 "yes" 0 rollback
  Call MeasureInstalledSize
  StrCmp $InstalledKiB "" rollback
  ClearErrors
  WriteRegStr HKCU "${PANDIAN_REG}" "DisplayVersion" "${APP_VERSION}"
  IfErrors rollback
  ClearErrors
  WriteRegDWORD HKCU "${PANDIAN_REG}" "EstimatedSize" $InstalledKiB
  IfErrors restore_version
  !insertmacro DiscardUpgradeFiles
  Call CleanMaintenanceStage
  DetailPrint "已完成升级，原台账位置保持不变。"
  Push "yes"
  Return
restore_version:
  ClearErrors
  WriteRegStr HKCU "${PANDIAN_REG}" "DisplayVersion" "${OLD_VERSION}"
  IfErrors 0 rollback
  StrCpy $UpgradeRecovery "failed"
rollback:
  !insertmacro RestoreUpgradeFiles
  StrCpy $FailureReason "程序升级未完成，原程序已恢复。台账备份已保留：$UpgradeId"
  StrCmp $UpgradeRecovery "ok" 0 incomplete
  !insertmacro DiscardUpgradeFiles
failed:
  Delete "$MaintenanceStage\Uninstall.exe"
  Call CleanMaintenanceStage
  Push "no"
  Return
incomplete:
  StrCpy $FailureReason "升级失败且程序未完全恢复。请保留恢复目录 $MaintenanceStage 和台账备份 $UpgradeId。"
  Push "no"
FunctionEnd
