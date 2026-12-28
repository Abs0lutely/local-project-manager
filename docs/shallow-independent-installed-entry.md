# S5a — narrow installed independent software evidence

Independent software is a product-category goal; this first slice only
qualifies already corroborated R23 installation-directory rows. It does not
classify every registry product, green software, CLI-only tools, or prove a
launch succeeded.

* From a verified installation group, select exactly one ordinary direct
  observed executable whose basename matches the installed product name
  without aliases, version guessing, or filename scoring. Only case and
  word-separator equivalence is accepted. Explicit component rules, runtimes,
  maintenance/setup/helpers and observed verified or unresolved bundle/vault descendants
  do not qualify. No ambiguous multiple matches are promoted.
* Verify the ordinary file identity pinned to the same verified directory and
  scan root, using the R4 observed size, then read 158 bytes of DOS/PE/COFF and
  optional header fields at bounded offsets. Require executable-image flag,
  known architecture/optional-header pair, GUI or console subsystem, bounded
  sections/header, and not a system image or DLL. This is PE header evidence,
  not complete binary validation or execution.
* Reuse the existing Windows App Paths adapter for this single observed file.
  Query literal defaults in HKCU/HKLM 32/64-bit views, no registry enumeration,
  no external file probe, no command arguments/environment expansion. A unique
  exact path and matching physical file, no cross-view disagreement or
  withheld ambiguous entry, is required. Recheck directory/file identity.
  Missing or conflicting proof leaves the original installed registration
  intact. See Microsoft's [App registration](https://learn.microsoft.com/en-us/windows/win32/shell/app-registration)
  and [PE format](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format).
* Add a bounded, versioned entry witness to the existing installed proof and
  expose a role only after matching the content-addressed original report.
  No new physical row, schema or migration; preserve candidate ID, raw
  registration, component roles, formal user data and historical reports.
  The independent software page is a subset of installation registration:
  the same candidate is accessible from both and is counted once in the
  category summary. This is not an ownership or execution assertion.
