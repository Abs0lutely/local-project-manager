!include "FileFunc.nsh"
Var GuardCanonicalDevice
!macro PandianCanonicalFunction Prefix
Function ${Prefix}GuardCanonical
  Pop $0
  StrCpy $GuardCanonicalDevice ""
  StrCmp $0 "" reject
  ; Only absolute local Win32 drive paths. Reject UNC, device namespaces and drive-relative paths.
  StrCpy $1 $0 2 1
  StrCmp $1 ":\" 0 reject
  StrLen $2 $0
  IntCmp $2 ${NSIS_MAX_STRLEN} reject 0 reject
  ; Win32 normalization works on paths that do not yet exist.
  System::Call 'kernel32::GetFullPathNameW(w r0, i ${NSIS_MAX_STRLEN}, w .r1, p 0) i.r2'
  IntCmp $2 0 reject
  IntCmp $2 ${NSIS_MAX_STRLEN} reject 0 reject
  StrCmp $1 "" reject
  StrCpy $0 $1
  ; Drive must be fixed local disk, not UNC, mapped/remote or unavailable.
  StrCpy $1 $0 3
  System::Call 'kernel32::GetDriveTypeW(w r1) i.r2'
  IntCmp $2 3 0 reject reject
  StrCpy $1 $0 2
  System::Call 'kernel32::QueryDosDeviceW(w r1, w .r2, i ${NSIS_MAX_STRLEN}) i.r3'
  IntCmp $3 0 reject
  StrCpy $GuardCanonicalDevice $2
  StrCpy $2 $2 8
  ; Standard local drive mounts resolve to NT device names. SUBST aliases use \??\.
  StrCmp $2 "\Device\" 0 reject
trim:
  StrLen $1 $0
  IntCmp $1 3 components reject
  StrCpy $2 $0 1 -1
  StrCmp $2 "\" 0 components
  StrCpy $0 $0 -1
  Goto trim
components:
  ; Validate each canonical component before filesystem queries. Do not accept
  ; Win32 stream syntax, shell wildcard syntax or ambiguous trailing dots/spaces.
  StrCpy $1 3
  StrCpy $2 ""
component_char:
  StrCpy $3 $0 1 $1
  StrCmp $3 "" component_end
  StrCmp $3 "\" component_check
  StrCmp $3 ":" reject
  StrCmp $3 "/" reject
  StrCmp $3 "*" reject
  StrCmp $3 "?" reject
  StrCmp $3 "<" reject
  StrCmp $3 ">" reject
  StrCmp $3 "|" reject
  StrCmp $3 '$\"' reject
  StrCpy $2 "$2$3"
  IntOp $1 $1 + 1
  Goto component_char
component_end:
  StrCmp $2 "" validate_begin
component_check:
  StrCmp $2 "" reject
  StrCpy $3 $2 1 -1
  StrCmp $3 "." reject
  StrCmp $3 " " reject
  StrCpy $6 0
device_base:
  StrCpy $7 $2 1 $6
  StrCmp $7 "." device_check
  StrCmp $7 "" device_check
  IntOp $6 $6 + 1
  Goto device_base
device_check:
  StrCpy $7 $2 $6
  StrCmp $7 "CON" reject
  StrCmp $7 "PRN" reject
  StrCmp $7 "AUX" reject
  StrCmp $7 "NUL" reject
  StrCmp $7 "CLOCK$$" reject
  StrCmp $7 "CONIN$$" reject
  StrCmp $7 "CONOUT$$" reject
  StrLen $6 $7
  IntCmp $6 4 0 device_done device_done
  StrCpy $6 $7 3
  StrCmp $6 "COM" device_digit
  StrCmp $6 "LPT" 0 device_done
device_digit:
  StrCpy $6 $7 1 3
  StrCmp $6 "1" reject
  StrCmp $6 "2" reject
  StrCmp $6 "3" reject
  StrCmp $6 "4" reject
  StrCmp $6 "5" reject
  StrCmp $6 "6" reject
  StrCmp $6 "7" reject
  StrCmp $6 "8" reject
  StrCmp $6 "9" reject
  StrCmp $6 "¹" reject
  StrCmp $6 "²" reject
  StrCmp $6 "³" reject
device_done:
  StrCpy $3 $0 1 $1
  StrCmp $3 "" validate_begin
  StrCpy $2 ""
  IntOp $1 $1 + 1
  Goto component_char
validate_begin:
  ; Walk toward the existing drive root. Missing suffix components are valid.
  ; Fail closed for inaccessible components, files in the directory chain,
  ; or any reparse point (junction, mount point, symlink).
  StrCpy $4 $0
  StrCpy $5 ""
  StrCpy $8 ""
walk:
  System::Call 'kernel32::GetFileAttributesW(w r4) i.r6 ?e'
  Pop $7
  IntCmp $6 -1 missing existing existing
missing:
  StrCmp $8 "" 0 reject
  IntCmp $7 2 descend
  IntCmp $7 3 descend reject reject
existing:
  IntOp $7 $6 & 0x400
  IntCmp $7 0 0 reject reject
  IntOp $7 $6 & 0x10
  IntCmp $7 0 reject
  StrCmp $8 "" 0 descend
  ; Expand any 8.3 aliases of the deepest existing ancestor. This is performed
  ; only for an existing path; missing suffix is appended below.
  System::Call 'kernel32::GetLongPathNameW(w r4, w .r8, i ${NSIS_MAX_STRLEN}) i.r7'
  IntCmp $7 0 reject
  IntCmp $7 ${NSIS_MAX_STRLEN} reject 0 reject
  StrCmp $8 "" reject
  StrCpy $9 $8 1 -1
  StrCmp $9 "\" 0 +2
  StrCpy $8 $8 -1
  StrCpy $8 "$8$5"
  ; Drive root normalizes to X: here, add final separator if no suffix.
  StrLen $7 $8
  IntCmp $7 2 0 descend descend
  StrCpy $8 "$8\"
descend:
  StrLen $7 $4
  IntCmp $7 3 complete reject
  ; FileFunc GetParent is valid for textual absolute paths; unlike the NSIS
  ; GetFullPathName opcode it does not require the directory to exist.
  ${GetParent} "$4" $6
  StrCmp $6 "" reject
  StrCmp $6 $4 reject
  StrCmp $8 "" 0 next_parent
  StrLen $7 $6
  StrCpy $9 $4 "" $7
  StrCpy $7 $9 1
  StrCmp $7 "\" +2
  StrCpy $9 "\$9"
  StrCpy $5 "$9$5"
next_parent:
  StrCpy $4 $6
  StrLen $7 $4
  IntCmp $7 2 0 walk walk
  StrCpy $4 "$4\"
  Goto walk
complete:
  StrCmp $8 "" reject
  Push $8
  Return
reject:
  StrCpy $GuardCanonicalDevice ""
  Push ""
FunctionEnd
!macroend
!insertmacro PandianCanonicalFunction ""
!insertmacro PandianCanonicalFunction "un."
