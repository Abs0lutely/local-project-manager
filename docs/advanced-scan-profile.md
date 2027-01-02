# Optional advanced scan performance receipts

Off by default; no scan configuration, candidate, coverage or baseline
publication changes. Existing CLI commands can write bounded stage timings to
stderr for local diagnosis: count and duration only, no paths, document text,
identifiers, credentials, or raw registration data.

With a separately initialized local catalog and a previously confirmed task:

~~~powershell
$env:PANDIAN_SCAN_PROFILE="1"
lpm --json --data-dir <isolated-local-catalog> discovery run <confirmed-task-id> 2> profile.txt
$env:PANDIAN_SCAN_PROFILE="0"
~~~

For a segmented task use the same switch with discovery step. Normal task
results still provide progress, coverage and revalidation receipts. The switch
does not change the task or permit additional scans. A first observed run is
not an OS cold-cache test. When comparing timings avoid competing scans/builds.

Each line is:

~~~text
PANDIAN_SCAN_PROFILE_V1 stage=<fixed stage> elapsed_us=<monotonic microseconds> count=<stage-specific count>
~~~

Counts are not interchangeable:

| Stage | Count |
|---|---|
| observe_root_inclusive, filesystem_snapshot_inclusive | Reported enumerated entries, possibly partial |
| filesystem_scope_setup | One setup reaching the walker |
| filesystem_control_connection, filesystem_control_sql | Actual control-poll operations, summed per root |
| evidence_input_preparation, registry_session | Requested scopes |
| start_menu_session | Reported menu items |
| native_capture | Native facts |
| evidence_merge_and_nested_proof | Input observations |
| recognition_roles_encoding, native_receipt_projection, publication_projection, atomic_staging_bridge | Candidate rows at that boundary, not necessarily published |
| publication_witness_checks | Verified distribution/record witness pairs, not all file reads |
| evidence_session_inclusive, batch_fusion_inclusive | Returned scope results |
| root_publish_inclusive | One if publication returned successfully, else zero |
| batch_run_inclusive | Batch-enumerated entries |
| segmented_enumeration | Attempted entries for the step |
| segmented_checkpoint_persist | Bytes serialized, not RAM |
| segmented_preview_recognition | Verified objects examined, not persisted candidates |

Inclusive spans contain sub-spans: do not sum all of them into a total.
Filesystem snapshot includes scanner I/O, in-memory work, and control polling.
Connection timing includes opening and validation; SQL timing covers the
control update/read. The residual is not pure disk speed. The staging bridge
includes atomic candidate projection and commit, not a SQLite-only benchmark.
A stopped or skipped phase may have no receipt or zero count; silence is not
evidence that work ran. Stderr is best effort and cannot change the result.

Record external wall time, per-root budget/coverage, staged candidate counts,
source availability and sampled working set at fixed intervals. An incomplete
root cannot count as successful recognition. These diagnostics do not register
or execute resources, and are not UI frame-latency measurements.
