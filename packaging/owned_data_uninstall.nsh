; Optional data removal is limited to the exact auto-created sibling and
; its exact binding. No claim is made for pre-existing/custom/env/standard.
Var CreatedDataPath
Var CreatedDataIdentity
Var CreatedConfigIdentity
Var CreatedConfigOrigin
Var DataFingerprintHandle
Var DataFingerprintMode
Var DataInfoBuffer
Var DataFingerprint
Var DataBindingText
Var DataExpectedBuffer
Var DataActualBuffer
Var DataExpectedLength
Var DataConfigHandle
Var DataDirHandle
Var DataCliHandle
Var PinnedCliRoot
Var PinnedCliSha
Var DataDbHandle
Var DataWalHandle
Var DataShmHandle
Var DataJournalHandle
Var DataSnapshot
Var DataCopyHandle
Var DataCopyName
Var DataCopyBuffer
Var DataCopyOutput
Var DataReadCount
Var DataChoiceCheckbox
Var DataClearWanted
Var DataSearchHaystack
Var DataSearchNeedle
Var DataHealthOutput
Var DataDisposition
Var DataDispositionHandle
Var DataDispositionBuffer

; BY_HANDLE_FILE_INFORMATION on Windows has 13 DWORDs. NTFS directory
; identity includes volume serial, file index and creation time; a binding
; file additionally carries its write time and length. Reject reparse
; points and multiply-linked files rather than infer ownership.
!macro OwnedFingerprint Prefix
Function ${Prefix}OwnedFingerprint
  Pop $DataFingerprintMode
  Pop $DataFingerprintHandle
  StrCpy $DataFingerprint ""
  System::Alloc 52
  Pop $DataInfoBuffer
  StrCmp $DataInfoBuffer "0" done
  System::Call 'kernel32::GetFileInformationByHandle(p $DataFingerprintHandle, p $DataInfoBuffer) i.r0'
  IntCmp $0 0 free
  System::Call '*$DataInfoBuffer(i .r1, i .r2, i .r3)'
  IntOp $0 $DataInfoBuffer + 20
  System::Call '*$0(i .r5, i .r6, i .r7, i .r8, i .r9)'
  IntOp $0 $DataInfoBuffer + 44
  System::Call '*$0(i .r0, i .r4)'
  IntCmp $0 0 0 check_type check_type
  IntCmp $4 0 free check_type check_type
check_type:
  IntOp $1 $1 & 0x410
  StrCmp $DataFingerprintMode "dir" directory
  IntCmp $1 0 0 free free
  StrCpy $DataFingerprint "$7:$0:$4:$2:$3"
  ; CREATE_NEW origin is stable identity only; write time may settle on close.
  ; The full file fingerprint is captured only after MoveFileW and reopening.
  StrCmp $DataFingerprintMode "origin" file_links
  StrCpy $DataFingerprint "$DataFingerprint:$5:$6:$8:$9"
file_links:
  IntOp $1 $DataInfoBuffer + 40
  System::Call '*$1(i .r1)'
  IntCmp $1 1 free bad bad
directory:
  IntCmp $1 0x10 0 free free
  StrCpy $DataFingerprint "$7:$0:$4:$2:$3"
  Goto free
bad:
  StrCpy $DataFingerprint ""
free:
  System::Free $DataInfoBuffer
done:
  Push $DataFingerprint
FunctionEnd

Function ${Prefix}OwnedNTFS
  Pop $0
  StrCpy $0 $0 3
  System::Call 'kernel32::GetVolumeInformationW(w r0, p 0, i 0, p 0, p 0, p 0, w .r1, i 32) i.r2'
  IntCmp $2 0 no
  StrCmp $1 "NTFS" yes no
yes:
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

; Compare the exact bytes that BindFreshData published, not a guessed path
; or a tolerant parse of a replaced user's configuration.
Function ${Prefix}OwnedBindingMatches
  StrCpy $DataBindingText '{"path":"'
  StrCpy $0 0
loop:
  StrCpy $1 $CreatedDataPath 1 $0
  StrCmp $1 "" complete
  StrCmp $1 "\" slash
  StrCpy $DataBindingText "$DataBindingText$1"
  Goto next
slash:
  StrCpy $DataBindingText "$DataBindingText\\"
next:
  IntOp $0 $0 + 1
  Goto loop
complete:
  StrCpy $DataBindingText '$DataBindingText"}'
  StrCpy $0 $DataBindingText
  System::Call 'kernel32::WideCharToMultiByte(i 65001, i 0x80, w r0, i -1, p 0, i 0, p 0, p 0) i.r0'
  IntCmp $0 1 no no 0
  IntCmp $0 2048 0 0 no
  StrCpy $DataExpectedLength $0
  System::Alloc $0
  Pop $DataExpectedBuffer
  StrCmp $DataExpectedBuffer "0" no
  System::Alloc 2048
  Pop $DataActualBuffer
  StrCmp $DataActualBuffer "0" free_expected_no
  StrCpy $0 $DataBindingText
  System::Call 'kernel32::WideCharToMultiByte(i 65001, i 0x80, w r0, i -1, p $DataExpectedBuffer, i $DataExpectedLength, p 0, p 0) i.r0'
  IntCmp $0 $DataExpectedLength 0 free_no free_no
  IntOp $DataExpectedLength $DataExpectedLength - 1
  System::Call 'kernel32::SetFilePointer(p $DataConfigHandle, i 0, p 0, i 0) i.r0'
  IntCmp $0 0 0 free_no free_no
  System::Call 'kernel32::ReadFile(p $DataConfigHandle, p $DataActualBuffer, i 2048, *i .r1, p 0) i.r0'
  IntCmp $0 0 free_no
  IntCmp $1 $DataExpectedLength 0 free_no free_no
  System::Call 'msvcrt::memcmp(p $DataExpectedBuffer, p $DataActualBuffer, i $DataExpectedLength) i.r0 ?c'
  IntCmp $0 0 good free_no free_no
good:
  System::Free $DataActualBuffer
  System::Free $DataExpectedBuffer
  Push "yes"
  Return
free_no:
  System::Free $DataActualBuffer
free_expected_no:
  System::Free $DataExpectedBuffer
no:
  Push "no"
FunctionEnd
!macroend
!insertmacro OwnedFingerprint ""
!insertmacro OwnedFingerprint "un."

; Capture the directory identity immediately after exclusive
; CreateDirectoryW, and its exact binding-file origin while the installer
; still holds its own CREATE_NEW temporary file. Verify both after MoveFileW.
Function CaptureCreatedDataDirectory
  StrCpy $CreatedDataPath ""
  StrCpy $CreatedDataIdentity ""
  StrCpy $CreatedConfigIdentity ""
  StrCpy $CreatedConfigOrigin ""
  StrCmp $ExpectedAutoData "" done
  Push $ExpectedAutoData
  Call GuardCanonical
  Pop $0
  StrCmp $0 $ExpectedAutoData 0 done
  Push $ExpectedAutoData
  Call OwnedNTFS
  Pop $0
  StrCmp $0 "yes" 0 done
  System::Call 'kernel32::CreateFileW(w "$ExpectedAutoData", i 0x80, i 3, p 0, i 3, i 0x02200000, p 0) p.r0'
  IntCmp $0 -1 done
  StrCpy $DataDirHandle $0
  Push $DataDirHandle
  Push "dir"
  Call OwnedFingerprint
  Pop $CreatedDataIdentity
  System::Call 'kernel32::CloseHandle(p $DataDirHandle)'
  StrCmp $CreatedDataIdentity "" done
  StrCpy $CreatedDataPath $ExpectedAutoData
done:
FunctionEnd

Function CaptureCreatedData
  StrCpy $CreatedConfigIdentity ""
  StrCmp $CreatedDataPath $ExpectedAutoData 0 no
  StrCmp $CreatedDataIdentity "" no
  StrCmp $CreatedConfigOrigin "" no
  Push $CreatedDataPath
  Call GuardCanonical
  Pop $0
  StrCmp $0 $CreatedDataPath 0 no
  System::Call 'kernel32::CreateFileW(w "$CreatedDataPath", i 0x80, i 3, p 0, i 3, i 0x02200000, p 0) p.r0'
  IntCmp $0 -1 no
  StrCpy $DataDirHandle $0
  Push $DataDirHandle
  Push "dir"
  Call OwnedFingerprint
  Pop $0
  System::Call 'kernel32::CloseHandle(p $DataDirHandle)'
  StrCmp $0 $CreatedDataIdentity 0 no
  Push "$LOCALAPPDATA\Pandian"
  Call GuardCanonical
  Pop $0
  StrCmp $0 "$LOCALAPPDATA\Pandian" 0 no
  Push "$LOCALAPPDATA\Pandian"
  Call OwnedNTFS
  Pop $0
  StrCmp $0 "yes" 0 no
  System::Call 'kernel32::CreateFileW(w "$LOCALAPPDATA\Pandian\catalog-location.json", i 0x80000000, i 1, p 0, i 3, i 0x00200000, p 0) p.r0'
  IntCmp $0 -1 no
  StrCpy $DataConfigHandle $0
  Push $DataConfigHandle
  Push "origin"
  Call OwnedFingerprint
  Pop $0
  StrCmp $0 $CreatedConfigOrigin 0 close_no
  Push $DataConfigHandle
  Push "file"
  Call OwnedFingerprint
  Pop $CreatedConfigIdentity
  StrCmp $CreatedConfigIdentity "" close_no
  Call OwnedBindingMatches
  Pop $0
  StrCmp $0 "yes" 0 close_no
  System::Call 'kernel32::CloseHandle(p $DataConfigHandle)'
  Return
close_no:
  System::Call 'kernel32::CloseHandle(p $DataConfigHandle)'
no:
  StrCpy $CreatedDataPath ""
  StrCpy $CreatedDataIdentity ""
  StrCpy $CreatedConfigIdentity ""
FunctionEnd

; This eligibility check reads only metadata and the exact own binding.
; It does not open SQLite, copy files or launch the CLI. Default/Cancel
; consequently have no catalog operation.
Function un.OwnedDataEligibility
  ReadRegStr $CreatedDataPath HKCU "${PANDIAN_REG}" "CreatedDataPath"
  ReadRegStr $CreatedDataIdentity HKCU "${PANDIAN_REG}" "CreatedDataIdentity"
  ReadRegStr $CreatedConfigIdentity HKCU "${PANDIAN_REG}" "CreatedConfigIdentity"
  ReadRegStr $0 HKCU "${PANDIAN_REG}" "CreatedDataSource"
  StrCmp $0 "auto-sibling-v1" 0 no
  StrCmp $CreatedDataPath "$INSTDIR-data\m0-catalog" 0 no
  StrCmp $CreatedDataIdentity "" no
  StrCmp $CreatedConfigIdentity "" no
  System::Call 'kernel32::SetLastError(i 0)'
  System::Call 'kernel32::GetEnvironmentVariableW(w "LPM_DATA_DIR", w .r0, i 1024) i.r1 ?e'
  Pop $2
  IntCmp $1 0 0 no no
  IntCmp $2 203 0 no no
  Push $CreatedDataPath
  Call un.GuardCanonical
  Pop $0
  StrCmp $0 $CreatedDataPath 0 no
  Push $CreatedDataPath
  Call un.OwnedNTFS
  Pop $0
  StrCmp $0 "yes" 0 no
  Push "$LOCALAPPDATA\Pandian"
  Call un.GuardCanonical
  Pop $0
  StrCmp $0 "$LOCALAPPDATA\Pandian" 0 no
  Push "$LOCALAPPDATA\Pandian"
  Call un.OwnedNTFS
  Pop $0
  StrCmp $0 "yes" 0 no
  System::Call 'kernel32::CreateFileW(w "$CreatedDataPath", i 0x80, i 3, p 0, i 3, i 0x02200000, p 0) p.r0'
  IntCmp $0 -1 no
  StrCpy $DataDirHandle $0
  Push $DataDirHandle
  Push "dir"
  Call un.OwnedFingerprint
  Pop $0
  System::Call 'kernel32::CloseHandle(p $DataDirHandle)'
  StrCmp $0 $CreatedDataIdentity 0 no
  System::Call 'kernel32::CreateFileW(w "$LOCALAPPDATA\Pandian\catalog-location.json", i 0x80000000, i 1, p 0, i 3, i 0x00200000, p 0) p.r0'
  IntCmp $0 -1 no
  StrCpy $DataConfigHandle $0
  Push $DataConfigHandle
  Push "file"
  Call un.OwnedFingerprint
  Pop $0
  StrCmp $0 $CreatedConfigIdentity 0 close_no
  Call un.OwnedBindingMatches
  Pop $0
  System::Call 'kernel32::CloseHandle(p $DataConfigHandle)'
  StrCmp $0 "yes" 0 no
  System::Call 'kernel32::GetFileAttributesW(w "$CreatedDataPath\catalog.sqlite3") i.r0'
  IntCmp $0 -1 no
  IntOp $0 $0 & 0x411
  IntCmp $0 0 yes no no
close_no:
  System::Call 'kernel32::CloseHandle(p $DataConfigHandle)'
no:
  Push "no"
  Return
yes:
  Push "yes"
FunctionEnd

Function un.OwnedDataPage
  StrCpy $DataClearWanted "no"
  StrCpy $DataChoiceCheckbox ""
  nsDialogs::Create 1018
  Pop $0
  StrCmp $0 "error" 0 +2
  Abort
  ${NSD_CreateLabel} 0 0 100% 28u "默认保留盘点自己的台账、配置、缓存和日志。卸载不会移除你收藏的软件、项目、模型或其他管理对象。"
  Pop $0
  Call un.OwnedDataEligibility
  Pop $0
  StrCmp $0 "yes" offered
  ${NSD_CreateLabel} 0 38u 100% 62u "无法确认当前台账属于此安装确实新建的位置（例如已有、自定义、共享、未初始化或位置发生变化）。本次只能卸载程序并保留数据。"
  Pop $0
  Goto show
offered:
  ${NSD_CreateLabel} 0 34u 100% 40u "可选择永久清除此安装创建的数据位置的当前台账及其位置登记：$\r$\n$CreatedDataPath"
  Pop $0
  ${NSD_CreateCheckbox} 0 82u 100% 18u "同时清除此安装创建的数据位置的当前台账及绑定（不可恢复）"
  Pop $DataChoiceCheckbox
  ${NSD_SetState} $DataChoiceCheckbox ${BST_UNCHECKED}
  ${NSD_CreateLabel} 0 101u 100% 36u "仅清除核实为本版的 SQLite 台账及必要伴随文件和匹配的本次绑定；其他文件、报告、备份、共享缓存和日志仍保留。"
  Pop $0
show:
  nsDialogs::Show
FunctionEnd

Function un.OwnedDataLeave
  StrCpy $DataClearWanted "no"
  StrCmp $DataChoiceCheckbox "" done
  ${NSD_GetState} $DataChoiceCheckbox $0
  StrCmp $0 ${BST_CHECKED} 0 done
  Call un.OwnedDataEligibility
  Pop $0
  StrCmp $0 "yes" 0 changed
  MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "确定永久删除此安装创建的数据位置的当前台账和它的位置登记？$\r$\n$\r$\n$CreatedDataPath$\r$\n$\r$\n不可恢复。被管理的文件、软件、项目和其他资料不会删除。" IDYES confirmed
  Abort
changed:
  MessageBox MB_OK|MB_ICONSTOP "数据位置已变化或无法核实，不能执行数据清除。请取消勾选，仅卸载程序。"
  Abort
confirmed:
  StrCpy $DataClearWanted "yes"
done:
FunctionEnd

; The following operations are reached only by an explicitly confirmed
; non-silent uninstall. Each source file is held read+DELETE, share=0,
; and is copied from that exact handle, not reopened by guessed path.
!macro RequireHealthText Prefix Text
  Push $DataHealthOutput
  Push '${Text}'
  Call ${Prefix}DataHasText
  Pop $0
  StrCmp $0 "yes" +2
  Goto no
!macroend

; Shared snapshot helpers: uninstall requests delete access, maintenance only read.
!macro CatalogSnapshotHelpers Prefix Access Root
Function ${Prefix}OpenOwnedCatalogFile
  Pop $DataCopyName
  System::Call 'kernel32::GetFileAttributesW(w "${Root}\$DataCopyName") i.r1 ?e'
  Pop $2
  IntCmp $1 -1 missing 0 0
  IntOp $1 $1 & 0x411
  IntCmp $1 0 0 no no
  System::Call 'kernel32::CreateFileW(w "${Root}\$DataCopyName", i ${Access}, i 0, p 0, i 3, i 0x00200000, p 0) p.r0'
  IntCmp $0 -1 no
  StrCpy $DataCopyHandle $0
  Push $DataCopyHandle
  Push "file"
  Call ${Prefix}OwnedFingerprint
  Pop $0
  StrCmp $0 "" close_no
  Push $DataCopyHandle
  Return
missing:
  IntCmp $2 2 absent
  IntCmp $2 3 absent no no
absent:
  Push "0"
  Return
close_no:
  System::Call 'kernel32::CloseHandle(p $DataCopyHandle)'
no:
  Push "-1"
FunctionEnd

; Minimal documented SQLite companion signatures. Do not delete any
; unfamiliar file merely because its name resembles a SQLite companion.
; A normal checkpoint-truncated WAL may be 0 bytes alongside a verified
; SHM. Unknown nonempty, orphaned or invalid companions force retention.
Function ${Prefix}CheckOwnedCompanionHeader
  Pop $DataCopyName
  Pop $DataCopyHandle
  StrCmp $DataCopyHandle "0" yes
  System::Alloc 8
  Pop $DataCopyBuffer
  StrCmp $DataCopyBuffer "0" no
  System::Call 'kernel32::ReadFile(p $DataCopyHandle, p $DataCopyBuffer, i 8, *i .r1, p 0) i.r0'
  IntCmp $0 0 free_no
  IntCmp $1 0 zero_length
  IntCmp $1 8 0 free_no free_no
  System::Call '*$DataCopyBuffer(i .r1, i .r2)'
  StrCmp $DataCopyName "catalog.sqlite3-wal" wal
  StrCmp $DataCopyName "catalog.sqlite3-shm" shm
  StrCmp $DataCopyName "catalog.sqlite3-journal" journal free_no
wal:
  IntCmp $1 0x82067f37 valid
  IntCmp $1 0x83067f37 valid free_no free_no
shm:
  StrCmp $DataWalHandle "0" free_no
  ; SQLite wal-index header is native little endian on Windows x86/x64.
  IntCmp $1 3007000 valid free_no free_no
journal:
  ; SQLite rollback journal 8-byte magic in native little-endian DWORDs.
  IntCmp $1 0xf905d5d9 0 free_no free_no
  IntCmp $2 0xd763a120 valid free_no free_no
zero_length:
  ; SQLite TRUNCATE checkpoint can leave a 0-byte WAL with its ordinary
  ; live wal-index. SHM must exist and independently pass its header check.
  StrCmp $DataCopyName "catalog.sqlite3-wal" 0 free_no
  StrCmp $DataShmHandle "0" free_no valid
valid:
  System::Free $DataCopyBuffer
  System::Call 'kernel32::SetFilePointer(p $DataCopyHandle, i 0, p 0, i 0) i.r0'
  IntCmp $0 0 yes no no
free_no:
  System::Free $DataCopyBuffer
no:
  Push "no"
  Return
yes:
  Push "yes"
FunctionEnd

Function ${Prefix}StillAbsentCompanion
  Pop $DataCopyName
  Pop $DataCopyHandle
  StrCmp $DataCopyHandle "0" 0 yes
  System::Call 'kernel32::GetFileAttributesW(w "${Root}\$DataCopyName") i.r1 ?e'
  Pop $2
  IntCmp $1 -1 0 no no
  IntCmp $2 2 yes
  IntCmp $2 3 yes no no
no:
  Push "no"
  Return
yes:
  Push "yes"
FunctionEnd

Function ${Prefix}CopyOwnedCatalogHandle
  Pop $DataCopyName
  Pop $DataCopyHandle
  StrCmp $DataCopyHandle "0" yes
  System::Call 'kernel32::CreateFileW(w "$DataSnapshot\$DataCopyName", i 0x40000000, i 0, p 0, i 1, i 0x80, p 0) p.r0'
  IntCmp $0 -1 no
  StrCpy $DataCopyOutput $0
  System::Alloc 65536
  Pop $DataCopyBuffer
  StrCmp $DataCopyBuffer "0" close_no
read:
  System::Call 'kernel32::ReadFile(p $DataCopyHandle, p $DataCopyBuffer, i 65536, *i .r1, p 0) i.r0'
  IntCmp $0 0 free_no
  IntCmp $1 0 flushed
  StrCpy $DataReadCount $1
  System::Call 'kernel32::WriteFile(p $DataCopyOutput, p $DataCopyBuffer, i $DataReadCount, *i .r1, p 0) i.r0'
  IntCmp $0 0 free_no
  IntCmp $1 $DataReadCount read free_no free_no
flushed:
  System::Call 'kernel32::FlushFileBuffers(p $DataCopyOutput) i.r0'
  IntCmp $0 0 free_no
  System::Free $DataCopyBuffer
  System::Call 'kernel32::CloseHandle(p $DataCopyOutput)'
  Goto yes
free_no:
  System::Free $DataCopyBuffer
close_no:
  System::Call 'kernel32::CloseHandle(p $DataCopyOutput)'
no:
  Push "no"
  Return
yes:
  Push "yes"
FunctionEnd

Function ${Prefix}DataHasText
  Pop $DataSearchNeedle
  Pop $DataSearchHaystack
  StrLen $1 $DataSearchNeedle
  StrLen $2 $DataSearchHaystack
  StrCpy $0 0
loop:
  IntCmp $0 $2 absent 0 absent
  StrCpy $3 $DataSearchHaystack $1 $0
  StrCmpS $3 $DataSearchNeedle present
  IntOp $0 $0 + 1
  Goto loop
absent:
  Push "no"
  Return
present:
  Push "yes"
FunctionEnd

Function ${Prefix}PinCatalogCli
  Pop $PinnedCliSha
  Pop $PinnedCliRoot
  ; Hold the exact CLI read-only against replacement while hashing
  ; and invoking it. It is a known build-specific binary, not user input.
  System::Call 'kernel32::CreateFileW(w "$PinnedCliRoot\lpm.exe", i 0x80000000, i 1, p 0, i 3, i 0x00200000, p 0) p.r0'
  IntCmp $0 -1 no
  StrCpy $DataCliHandle $0
  Push $DataCliHandle
  Push "file"
  Call ${Prefix}OwnedFingerprint
  Pop $0
  StrCmp $0 "" no
  System::Call 'kernel32::SetEnvironmentVariableW(w "PANDIAN_VERIFY_CLI", w "$PinnedCliRoot\lpm.exe") i.r0'
  IntCmp $0 0 no
  nsExec::ExecToStack /TIMEOUT=10000 '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -Command "$$ErrorActionPreference=$\'Stop$\';$$f=[IO.File]::OpenRead($$env:PANDIAN_VERIFY_CLI);try{$$h=[Security.Cryptography.SHA256]::Create();try{[Console]::Write([BitConverter]::ToString($$h.ComputeHash($$f)).Replace($\'-$\',$\'$\'))}finally{$$h.Dispose()}}finally{$$f.Dispose()}"'
  Pop $0
  Pop $1
  System::Call 'kernel32::SetEnvironmentVariableW(w "PANDIAN_VERIFY_CLI", p 0)'
  StrCmp $0 "0" 0 no
  StrCmp $1 $PinnedCliSha 0 no
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

Function ${Prefix}VerifySnapshotNative
  Push $INSTDIR
!if "${Prefix}" == ""
  Push $MaintenanceCliSha
!else
  Push "${APP_CLI_SHA}"
!endif
  Call ${Prefix}PinCatalogCli
  Pop $0
  StrCmp $0 "yes" 0 no
  ; Only the isolated byte-for-byte snapshot is opened by SQLite.
  nsExec::ExecToStack /TIMEOUT=60000 '"$INSTDIR\lpm.exe" --json --data-dir "$DataSnapshot" health'
  Pop $0
  Pop $DataHealthOutput
  StrCmp $0 "0" 0 no
  !insertmacro RequireHealthText "${Prefix}" '"ok":true'
  !insertmacro RequireHealthText "${Prefix}" '"native":true'
  !insertmacro RequireHealthText "${Prefix}" '"migration_pending":false'
  !insertmacro RequireHealthText "${Prefix}" '"quick_check":"ok"'
  Push $DataHealthOutput
  Push '"schema_version":${APP_SCHEMA},'
  Call ${Prefix}DataHasText
  Pop $0
  StrCmp $0 "yes" schema_ok
  !insertmacro RequireHealthText "${Prefix}" '"schema_version":${APP_SCHEMA}}'
schema_ok:
  Push $DataHealthOutput
  Push '"target_schema_version":${APP_SCHEMA},'
  Call ${Prefix}DataHasText
  Pop $0
  StrCmp $0 "yes" target_ok
  !insertmacro RequireHealthText "${Prefix}" '"target_schema_version":${APP_SCHEMA}}'
target_ok:
  System::Call 'kernel32::CloseHandle(p $DataCliHandle)'
  StrCpy $DataCliHandle "0"
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

!macroend
!insertmacro CatalogSnapshotHelpers "un." 0x80010000 "$CreatedDataPath"
!insertmacro CatalogSnapshotHelpers "" 0x80000000 "$DataCanon"

; FILE_DISPOSITION_INFO is one BOOLEAN. Marking an already-pinned file
; never follows a new pathname; undo marks on failure before closing.
Function un.MarkOwnedDataHandle
  Pop $DataDispositionHandle
  StrCmp $DataDispositionHandle "0" yes
  System::Alloc 1
  Pop $DataDispositionBuffer
  StrCmp $DataDispositionBuffer "0" no
  System::Call '*$DataDispositionBuffer(&i1 $DataDisposition)'
  System::Call 'kernel32::SetFileInformationByHandle(p $DataDispositionHandle, i 4, p $DataDispositionBuffer, i 1) i.r0'
  System::Free $DataDispositionBuffer
  IntCmp $0 0 no
yes:
  Push "yes"
  Return
no:
  Push "no"
FunctionEnd

!macro OwnedClose Variable
  StrCmp ${Variable} "0" +3
  System::Call 'kernel32::CloseHandle(p ${Variable})'
  StrCpy ${Variable} "0"
!macroend
!macro OwnedOpen Variable Name Optional
  Push "${Name}"
  Call un.OpenOwnedCatalogFile
  Pop ${Variable}
  StrCmp ${Variable} "-1" failed
  !if "${Optional}" == "no"
    StrCmp ${Variable} "0" failed
  !endif
!macroend
!macro OwnedCopy Variable Name
  Push ${Variable}
  Push "${Name}"
  Call un.CopyOwnedCatalogHandle
  Pop $0
  StrCmp $0 "yes" 0 failed
!macroend
!macro OwnedMark Variable
  Push ${Variable}
  Call un.MarkOwnedDataHandle
  Pop $0
  StrCmp $0 "yes" 0 rollback_marks
!macroend
!macro OwnedAbsent Path
  System::Call 'kernel32::GetFileAttributesW(w "${Path}") i.r1 ?e'
  Pop $2
  IntCmp $1 -1 +2
  Goto post_failed
  IntCmp $2 2 +3
  IntCmp $2 3 +2
  Goto post_failed
!macroend

Function un.ClearOwnedData
  StrCpy $DataDirHandle "0"
  StrCpy $DataConfigHandle "0"
  StrCpy $DataCliHandle "0"
  StrCpy $DataDbHandle "0"
  StrCpy $DataWalHandle "0"
  StrCpy $DataShmHandle "0"
  StrCpy $DataJournalHandle "0"
  Call un.OwnedDataEligibility
  Pop $0
  StrCmp $0 "yes" 0 failed
  ; Pin the created directory and original binding, then repeat their proofs.
  System::Call 'kernel32::CreateFileW(w "$CreatedDataPath", i 0x80, i 3, p 0, i 3, i 0x02200000, p 0) p.r0'
  IntCmp $0 -1 failed
  StrCpy $DataDirHandle $0
  Push $DataDirHandle
  Push "dir"
  Call un.OwnedFingerprint
  Pop $0
  StrCmp $0 $CreatedDataIdentity 0 failed
  System::Call 'kernel32::CreateFileW(w "$LOCALAPPDATA\Pandian\catalog-location.json", i 0x80010000, i 0, p 0, i 3, i 0x00200000, p 0) p.r0'
  IntCmp $0 -1 failed
  StrCpy $DataConfigHandle $0
  Push $DataConfigHandle
  Push "file"
  Call un.OwnedFingerprint
  Pop $0
  StrCmp $0 $CreatedConfigIdentity 0 failed
  Call un.OwnedBindingMatches
  Pop $0
  StrCmp $0 "yes" 0 failed
  !insertmacro OwnedOpen $DataDbHandle "catalog.sqlite3" no
  !insertmacro OwnedOpen $DataWalHandle "catalog.sqlite3-wal" yes
  !insertmacro OwnedOpen $DataShmHandle "catalog.sqlite3-shm" yes
  !insertmacro OwnedOpen $DataJournalHandle "catalog.sqlite3-journal" yes
  Push $DataWalHandle
  Push "catalog.sqlite3-wal"
  Call un.CheckOwnedCompanionHeader
  Pop $0
  StrCmp $0 "yes" 0 failed
  Push $DataShmHandle
  Push "catalog.sqlite3-shm"
  Call un.CheckOwnedCompanionHeader
  Pop $0
  StrCmp $0 "yes" 0 failed
  Push $DataJournalHandle
  Push "catalog.sqlite3-journal"
  Call un.CheckOwnedCompanionHeader
  Pop $0
  StrCmp $0 "yes" 0 failed
  InitPluginsDir
  StrCpy $DataSnapshot "$PLUGINSDIR\owned-data-verification"
  System::Call 'kernel32::CreateDirectoryW(w "$DataSnapshot", p 0) i.r0'
  IntCmp $0 0 failed
  DetailPrint "正在核对本次确认清除的台账副本（不修改原台账）..."
  !insertmacro OwnedCopy $DataDbHandle "catalog.sqlite3"
  !insertmacro OwnedCopy $DataWalHandle "catalog.sqlite3-wal"
  !insertmacro OwnedCopy $DataShmHandle "catalog.sqlite3-shm"
  !insertmacro OwnedCopy $DataJournalHandle "catalog.sqlite3-journal"
  Call un.VerifySnapshotNative
  Pop $0
  StrCmp $0 "yes" 0 failed
  Push $DataWalHandle
  Push "catalog.sqlite3-wal"
  Call un.StillAbsentCompanion
  Pop $0
  StrCmp $0 "yes" 0 failed
  Push $DataShmHandle
  Push "catalog.sqlite3-shm"
  Call un.StillAbsentCompanion
  Pop $0
  StrCmp $0 "yes" 0 failed
  Push $DataJournalHandle
  Push "catalog.sqlite3-journal"
  Call un.StillAbsentCompanion
  Pop $0
  StrCmp $0 "yes" 0 failed
  ; All named objects still held exclusively. Mark all before closing any;
  ; an unavailable member cancels deletion marks and leaves registration.
  StrCpy $DataDisposition 1
  !insertmacro OwnedMark $DataWalHandle
  !insertmacro OwnedMark $DataShmHandle
  !insertmacro OwnedMark $DataJournalHandle
  !insertmacro OwnedMark $DataDbHandle
  !insertmacro OwnedMark $DataConfigHandle
  !insertmacro OwnedClose $DataWalHandle
  !insertmacro OwnedClose $DataShmHandle
  !insertmacro OwnedClose $DataJournalHandle
  !insertmacro OwnedClose $DataDbHandle
  !insertmacro OwnedAbsent "$CreatedDataPath\catalog.sqlite3-wal"
  !insertmacro OwnedAbsent "$CreatedDataPath\catalog.sqlite3-shm"
  !insertmacro OwnedAbsent "$CreatedDataPath\catalog.sqlite3-journal"
  !insertmacro OwnedAbsent "$CreatedDataPath\catalog.sqlite3"
  !insertmacro OwnedClose $DataConfigHandle
  !insertmacro OwnedAbsent "$LOCALAPPDATA\Pandian\catalog-location.json"
  !insertmacro OwnedClose $DataDirHandle
  DetailPrint "已清除经核实的本次台账及匹配绑定；其他文件、备份、缓存和日志保留。"
  Push "yes"
  Return
rollback_marks:
  StrCpy $DataDisposition 0
  Push $DataConfigHandle
  Call un.MarkOwnedDataHandle
  Pop $0
  Push $DataDbHandle
  Call un.MarkOwnedDataHandle
  Pop $0
  Push $DataJournalHandle
  Call un.MarkOwnedDataHandle
  Pop $0
  Push $DataShmHandle
  Call un.MarkOwnedDataHandle
  Pop $0
  Push $DataWalHandle
  Call un.MarkOwnedDataHandle
  Pop $0
  Goto failed
post_failed:
  ; If deletion could not be fully confirmed, unmark the still-held binding
  ; rather than silently falling back to an empty default catalog.
  StrCmp $DataConfigHandle "0" failed
  StrCpy $DataDisposition 0
  Push $DataConfigHandle
  Call un.MarkOwnedDataHandle
  Pop $0
failed:
  StrCmp $DataDbHandle "-1" 0 +2
  StrCpy $DataDbHandle "0"
  StrCmp $DataWalHandle "-1" 0 +2
  StrCpy $DataWalHandle "0"
  StrCmp $DataShmHandle "-1" 0 +2
  StrCpy $DataShmHandle "0"
  StrCmp $DataJournalHandle "-1" 0 +2
  StrCpy $DataJournalHandle "0"
  !insertmacro OwnedClose $DataWalHandle
  !insertmacro OwnedClose $DataShmHandle
  !insertmacro OwnedClose $DataJournalHandle
  !insertmacro OwnedClose $DataDbHandle
  !insertmacro OwnedClose $DataConfigHandle
  !insertmacro OwnedClose $DataCliHandle
  !insertmacro OwnedClose $DataDirHandle
  Push "no"
FunctionEnd
