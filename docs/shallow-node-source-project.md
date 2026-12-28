# S6b — narrow Node / JavaScript / TypeScript source-project evidence

This slice only qualifies ordinary project roots already seen by the same
R4 shallow inventory. It does not infer workspace membership, launchability,
active development or ownership. A bounded (64 KiB) pinned package.json is
parsed as strict JSON with duplicate keys rejected at every object level.
Require a conservative valid npm package name and actual project metadata
(private, version, scripts, dependencies or type). Raw manifest strings,
commands and dependency values are not retained.

A nonempty ordinary local JS/TS source file must match a statically declared
main/module/bin/simple exports target, a direct literal start/dev node,
tsx or ts-node source invocation, or a limited src/index default with
project metadata and no ambiguous declared entry. Only fixed relative paths
are checked, at most 16 targets, 4 components each. Vite dev/start without
explicit file can qualify only with a Vite dependency, simple vite command,
ordinary index.html, known Vite config filename and an ordinary src/main or
src/index source file. Config, HTML and source are metadata-only witnesses;
no command/scripts, Node, npm or scanned project are executed. No external
or unsafe path, symlink, compiled dist/build output, dependencies, caches,
complex exports/workspace or dynamic command is promoted by name. Fixed
known paths may reach past the shallow boundary without further enumeration.
Virtual/nested packages and software, installed, bundle and resource context
remain conservative or pending. Git/lock/README alone are insufficient;
adjacent distinct source/worktree roots do not merge.

Reuse the existing physical scan-root/project-name candidate and report
history. Node proof is a new bounded witness on the same candidate; verified
Python and Rust witnesses are retained and shown together on one row, with
the project total counting the union of languages. Older legacy name-only
observations retain explicitly historical evidence; fresh invalid evidence
withholds the role without deleting history, other categories or manual data.
No new schema or migration.

References: [npm package.json](https://docs.npmjs.com/cli/v11/configuring-npm/package-json/),
[Node package entries](https://nodejs.org/api/packages.html).
