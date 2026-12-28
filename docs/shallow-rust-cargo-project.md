# S6a — narrow Rust Cargo package source-root evidence
This slice uses the same shallow project-name candidate and revision history.
It does not make a second top-level row for a package already recognized as
Python, merge adjacent Git worktrees, assert ownership or active development,
or recognize JavaScript/Node yet.

- A directly observed ordinary `Cargo.toml` marker in a non-embedded candidate
  root provides the only manifest entry for this subtype. Read at most 64 KiB
  via the pinned ordinary file; use the existing locked TOML parser, retain
  its digest/size and a bounded package name, not manifest text.
- Require a true `[package]` and conservative valid name plus a real, ordinary,
  nonempty local `.rs` target: default `src/lib.rs` or `src/main.rs` when the
  matching auto-target switch is enabled (legacy 2015 or unresolved inherited edition is not assumed to auto-discover undeclared target types after explicit ones), or a safely declared `[lib]` /
  `[[bin]]` path. No external/escaped/link/dependency/generated/cache source
  path, target guess, or recursive enumeration. Check at most 16 target
  declarations, no more than four path components per target. These are
  metadata-only fixed path witnesses; a known entry can be checked past the
  general depth boundary without scanning further directories. Never read,
  hash or parse Rust source text, invoke Cargo or execute a scanned project.
- Virtual workspace without own package, explicit external-workspace
  membership, complex/implicit declaration outside this limited rule,
  observed nested package ambiguity or incomplete root evidence remain
  unclassified. Even if a manifest declares a workspace alongside its own
  package, no workspace member ownership is asserted. Same-parent distinct
  package/worktree roots remain distinct. Git alone, Cargo.lock/README,
  dependencies, caches and target output do not provide proof. Resource and
  bundle roots take priority over an ambiguous Cargo name clue.
- A validated positive witness stays with the existing v10 project-name
  candidate and original content-addressed report; same ID, no new row or
  migration. Python proof stays first in the display if both languages
  qualify, with Rust evidence alongside in the same row; total project count is the union. History and unrelated
  classifications remain available. Old name-only scans do not silently
  fabricate proof or destroy history.
- Reference: [Cargo targets](https://doc.rust-lang.org/cargo/reference/cargo-targets.html),
  [workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html).
