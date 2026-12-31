# C3: ordinary-library batch ignore / restore

Requirements: original REQ-LIB-05/06 and AT-LIB-04; final-plan S8/C3 and Y13. This ticket changes only ordinary project-library visibility decisions; it does not scan, delete, move, launch, categorize, register an asset, or reassign relationships. Existing single-row decisions, schema 25, category-batch interface, original acceptance scripts and lockfiles stay intact. The isolated Codex candidate 415368a was inspected for its transaction/testing ideas, not merged; the verified parent is 0d52b003b5815cc08de24468d5c4a038a1ebd21f.

## Ordinary path

Enter any category, choose **批量忽略** (or **批量恢复显示** in 已忽略), select explicit rows, preview, and confirm. Checkbox, Ctrl, Shift, Ctrl+A and right-click preview use the same explicit selection as the category-batch UI. Search/drive/category/listing revision changes clear selection. Never silently select over 500 rows. Only individually identifiable visible rows can enter this batch; combined model versions remain individual decisions in the model detail page. The existing ordinary table is not paginated; no claim of multi-page discovery-center or all-Y13 acceptance.

The preview separates changes, unchanged entries and unbound entries. A fully idempotent operation produces no review batch, restore point, journal event or revision advance. New writes use the saved physical identity, not a live path lookup: an offline recorded object can be hidden/restored without accessing it. A different object at the same path does not inherit the historical decision after re-observation. The current saved SQLite identity/revision/plan digest is checked when applying. The before-state SQLite restore point is made only if a change is proposed; successful events and a single batch/journal are committed in one transaction. Normal legacy undo cannot split these batches. Whole undo has a durable entry from the library toolbar, works after restart, and requires exact latest revision; stale/replayed/cross-interface requests fail. It appends inverse events, preserves newer data and relationships, and does not remove original decision history.

## Reproduce on the Linux development host

From a clean checkout with locked dependencies:

    cargo test --locked -p lpm-core --lib ordinary_batch_visibility -- --nocapture
    cargo test --locked -p lpm-desktop --lib ordinary_batch_visibility_ -- --nocapture
    cargo test --locked -p lpm-core --lib manual_visibility -- --nocapture
    cargo test --locked -p lpm-core --lib ordinary_batch_partial_persistence_undo_and_stale_guard -- --nocapture
    cargo test --locked -p lpm-desktop --lib ordinary_batch_category_boundary -- --nocapture
    (cd ui && npm ci && npm run build)
    node validation/c3-batch-visibility/audit.cjs
    cargo build --locked -p lpm-desktop --example qa_batch_category_bridge
    # PANDIAN_C3_VISIBILITY_FIXTURE must be a new canonical absolute path without parent segments.
    cargo test --locked -p lpm-core --lib ordinary_batch_visibility_renderer_fixture -- --ignored --nocapture
    # PANDIAN_CHROMIUM is the path to a locally installed Chromium.
    python validation/c3-batch-visibility/browser.py target/debug/examples/qa_batch_category_bridge ui/dist "$PANDIAN_C3_VISIBILITY_FIXTURE" /absolute/new-output-directory

Re-run the untouched previous category browser test with a separately fresh PANDIAN_C3_FIXTURE (ordinary_batch_renderer_fixture) and validation/c3-batch-category/browser.py.

The Linux test uses the production bundle, Chromium and actual Rust dispatcher / SQLite; only Tauri transport is substituted. Its artificial manual ledger record deliberately has a syntactically valid Windows identity, without a claimed actual Windows file chooser. The identity-bound scanner fixture contains three actual Linux directories, including two with the same name and different paths. The test compares actual file dev/inode/mtime/size/SHA, checks 70 logical table digests, and saves phase SQLite copies with the SQLite backup API. It checks real selection, explicit scope, cancel, mixed ignore, fresh renderer launch, durable whole undo, re-open, restore and another re-open. No user data.

### Legacy audit limitations

Untouched qa/audit-native-rpc.cjs statically extracts the *advanced* lib.rs permission map. On parent it exits 1 (35 missing methods, 38 denied-literal reports), and on this ticket it exits 1 (39, 42). Exactly the four ordinary visibility RPC method declarations/calls are newly reported; they are explicitly validated and routed in simple_inventory.rs, with no entry in the advanced permit map. The additive ordinary audit and real malformed/advanced route/active-scan tests pass. We do not hide those methods in dynamic calls, add them to the advanced map, or modify/mark the legacy audit green. No full legacy Rust suite green claim is made.

## Required Windows acceptance before formal push

Use the exact candidate in an isolated approved Windows fixture; first confirm the candidate PE SHA and current DB state. Native GUI create/observe two same-name distinct-path candidates plus one actual manual picker row and an unselected control. Verify scope/keyboard/preview/cancel, apply ignore 2 entries, reopening and ignored page, single undo failure, durable whole undo, reopening, restore batch and repeating reopen. Verify SQLite ordinary batch journals, exact old/new snapshots, per-event identity/state, zero formal registration, no category/relationship/physical change. Add stale/replay/active-scan cross-RPC checks and replacement observation; physical file and volume behavior is not implied by this Linux evidence. Preserve already signed test artifacts and do not use or change the user's live source files. Independent acceptance required; no formal release claim.
