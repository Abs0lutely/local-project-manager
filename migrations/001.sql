-- 1. 元数据、架构版本与全局乐观锁
CREATE TABLE schema_migrations (
    version     INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    applied_at  TEXT NOT NULL
);

CREATE TABLE catalog_meta (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    global_revision INTEGER NOT NULL DEFAULT 1,
    updated_at      TEXT NOT NULL
);
-- 种子行：建库事务内、执行全部 DDL 后立即插入，且仅此一行；
-- 打开已有台账时若缺失视为台账损坏，报错阻塞，禁止静默补插（防 global_revision 回退）。
INSERT INTO catalog_meta (id, global_revision, updated_at) VALUES (1, 1, strftime('%Y-%m-%dT%H:%M:%fZ','now'));

-- 1.1 通用配置与计划任务
CREATE TABLE app_settings (
    key         TEXT PRIMARY KEY,
    value_json  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE scheduled_tasks (
    id               TEXT PRIMARY KEY,
    task_type        TEXT NOT NULL CHECK (task_type IN ('scan', 'backup', 'git_fetch', 'update_check')),
    cron_or_interval TEXT NOT NULL,
    target_json      TEXT NOT NULL DEFAULT '{}',
    run_mode         TEXT NOT NULL DEFAULT 'on_demand_remind' CHECK (run_mode IN (
                         'on_demand_remind', 'scheduled_oneshot', 'resident'
                     )),
    is_enabled       INTEGER NOT NULL DEFAULT 1,
    last_run_at      TEXT,
    next_due_at      TEXT
);

-- 1.2 受管附件表 (置于 assets 之前以满足外键依赖)
CREATE TABLE kb_attachments (
    id            TEXT PRIMARY KEY,
    sha256        TEXT NOT NULL UNIQUE,
    original_name TEXT NOT NULL,
    storage_mode  TEXT NOT NULL CHECK (storage_mode IN ('managed_copy', 'external_ref')),
    stored_path   TEXT NOT NULL,
    size_bytes    INTEGER NOT NULL,
    created_at    TEXT NOT NULL
);

-- 2. 管理主项 (第一公民计数单位)
CREATE TABLE assets (
    id                 TEXT PRIMARY KEY,             -- ULID
    slug               TEXT UNIQUE NOT NULL,
    display_name       TEXT NOT NULL,
    kind               TEXT NOT NULL CHECK (kind IN (
                           'app', 'portable', 'package', 'project',
                           'cli_tool', 'learning_collection', 'resource_pack'
                       )),
    primary_purpose    TEXT NOT NULL DEFAULT '',
    purpose_source     TEXT NOT NULL DEFAULT 'unknown' CHECK (purpose_source IN (
                           'unknown', 'local_doc', 'exe_meta', 'public_repo', 'ai_inferred', 'user_confirmed'
                       )),
    description        TEXT NOT NULL DEFAULT '',
    icon_attachment_id TEXT REFERENCES kb_attachments(id) ON DELETE SET NULL,
    is_favorite        INTEGER NOT NULL DEFAULT 0,
    is_pinned          INTEGER NOT NULL DEFAULT 0,
    archive_status     TEXT NOT NULL DEFAULT 'active' CHECK (archive_status IN ('active', 'archived')),
    tags_json          TEXT NOT NULL DEFAULT '[]',
    quick_note         TEXT NOT NULL DEFAULT '',
    revision           INTEGER NOT NULL DEFAULT 1,
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL
);

-- 3. 运行环境 (独立/随附 Python, Conda, Node, Docker 等)
CREATE TABLE environments (
    id                TEXT PRIMARY KEY,
    name              TEXT NOT NULL,
    env_type          TEXT NOT NULL CHECK (env_type IN (
                          'system_python', 'venv', 'uv', 'conda', 'embedded_python',
                          'nodejs', 'java', 'docker', 'custom'
                      )),
    root_path         TEXT NOT NULL,
    interpreter_path  TEXT,
    version           TEXT,
    managed_by        TEXT NOT NULL CHECK (managed_by IN ('bundled', 'user', 'system')),
    needs_rebuild     INTEGER NOT NULL DEFAULT 0,    -- 搬迁后 Python venv 标记需重建
    metadata_json     TEXT NOT NULL DEFAULT '{}',
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);

-- 4. 部署实例 / 版本 / 工作副本
CREATE TABLE deployments (
    id                   TEXT PRIMARY KEY,
    asset_id             TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    label                TEXT NOT NULL,
    root_path            TEXT,                       -- 逻辑保留/归档条目可为 NULL
    canonical_path       TEXT UNIQUE,                -- 规范化路径键(非 NULL 唯一)
    volume_id            TEXT,                       -- 卷序列号或硬件标识，用于换盘重关联
    root_dir_file_id     TEXT,                       -- 目录 NTFS file_id，用于改名/同盘搬移匹配
    delivery_form        TEXT NOT NULL CHECK (delivery_form IN (
                             'installed', 'portable', 'repack', 'self_deployed',
                             'source_archive', 'dev_repo', 'single_file', 'unknown'
                         )),
    version              TEXT,
    publisher            TEXT,
    repack_author        TEXT,
    source_origin_json   TEXT NOT NULL DEFAULT '{}',
    health_status        TEXT NOT NULL DEFAULT 'unknown' CHECK (health_status IN (
                             'likely_usable', 'user_verified', 'not_deployed',
                             'partial_missing', 'entry_broken', 'offline', 'suspected_remnant', 'unknown'
                         )),
    is_preferred         INTEGER NOT NULL DEFAULT 0,
    is_archived          INTEGER NOT NULL DEFAULT 0,
    last_verified_run_at TEXT,
    last_seen_scan_id    TEXT,
    revision             INTEGER NOT NULL DEFAULT 1,
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL
);

-- 5. 启动入口
CREATE TABLE entrypoints (
    id                   TEXT PRIMARY KEY,
    deployment_id        TEXT NOT NULL REFERENCES deployments(id) ON DELETE CASCADE,
    name                 TEXT NOT NULL,
    role                 TEXT NOT NULL CHECK (role IN (
                             'primary', 'secondary', 'api', 'cli', 'train',
                             'maintenance', 'uninstall', 'installer', 'doc'
                         )),
    kind                 TEXT NOT NULL CHECK (kind IN ('executable', 'script', 'command', 'uri')),
    program_path         TEXT NOT NULL,
    args_json            TEXT NOT NULL DEFAULT '[]',
    working_dir          TEXT,                       -- NULL 时继承当前首选部署目录
    env_vars_json        TEXT NOT NULL DEFAULT '{}', -- 仅存非敏感变量；敏感键通过 @cred:<key> 走凭据管理器
    env_secret_keys_json TEXT NOT NULL DEFAULT '[]', -- 引用 Windows Credential Manager 的键名列表
    env_id               TEXT REFERENCES environments(id) ON DELETE SET NULL,
    expected_port        INTEGER CHECK (expected_port IS NULL OR (expected_port BETWEEN 1 AND 65535)),
    pre_launch_hook      TEXT,                       -- 仅限用户手工创建，规则/导入生成时必须为 NULL
    post_launch_hook     TEXT,                       -- 仅限用户手工创建，规则/导入生成时必须为 NULL
    readiness_probe_json TEXT NOT NULL DEFAULT '{}', -- {type: http|tcp|regex|none, target, timeout_ms}
    exit_policy          TEXT NOT NULL DEFAULT 'detach_on_exit' CHECK (exit_policy IN (
                             'detach_on_exit', 'stop_on_exit'
                         )),
    is_preferred         INTEGER NOT NULL DEFAULT 0,
    requires_review      INTEGER NOT NULL DEFAULT 0, -- 导入规则生成或路径身份突变时锁定为 1
    target_file_id       TEXT,                       -- OS 文件身份，防路径复用误启动
    created_by           TEXT NOT NULL DEFAULT 'scan' CHECK (created_by IN ('scan', 'rule_pack', 'user')),
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL
);

-- 6. 共享资源池
CREATE TABLE shared_resources (
    id                TEXT PRIMARY KEY,
    name              TEXT NOT NULL,
    resource_type     TEXT NOT NULL CHECK (resource_type IN (
                          'model', 'dataset', 'plugin', 'runtime_tool', 'asset_library', 'archive_package'
                      )),
    canonical_path    TEXT NOT NULL,
    volume_id         TEXT,
    file_size_bytes   INTEGER,
    file_hash_blake3  TEXT,
    protection_level  TEXT NOT NULL DEFAULT 'normal' CHECK (protection_level IN (
                          'normal', 'protected', 'user_trained'
                      )),
    origin_type       TEXT NOT NULL DEFAULT 'unknown' CHECK (origin_type IN (
                          'bundled', 'redownloadable', 'shared_pool', 'user_trained', 'unknown'
                      )),
    source_url        TEXT,
    archive_status    TEXT NOT NULL DEFAULT 'active' CHECK (archive_status IN ('active', 'archived')),
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);

-- 7. 对象与资源关系图谱 (含精确单目标 CHECK、防自环及去重索引)
CREATE TABLE asset_relations (
    id                  TEXT PRIMARY KEY,
    source_asset_id     TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    target_asset_id     TEXT REFERENCES assets(id) ON DELETE CASCADE,
    target_resource_id  TEXT REFERENCES shared_resources(id) ON DELETE CASCADE,
    target_env_id       TEXT REFERENCES environments(id) ON DELETE CASCADE,
    relation_type       TEXT NOT NULL CHECK (relation_type IN (
                            'parent_child', 'bundled_component', 'shared_dependency',
                            'uses_resource', 'uses_env', 'fork_of', 'replaces'
                        )),
    link_mechanism      TEXT CHECK (link_mechanism IN ('junction', 'symlink', 'config_ref', 'hardlink', 'explicit')),
    evidence_json       TEXT NOT NULL DEFAULT '[]',
    created_by          TEXT NOT NULL CHECK (created_by IN ('engine', 'rule_pack', 'personal_rule', 'user')),
    created_at          TEXT NOT NULL,
    CHECK ((target_asset_id IS NOT NULL) + (target_resource_id IS NOT NULL) + (target_env_id IS NOT NULL) = 1),
    CHECK (target_asset_id IS NULL OR source_asset_id != target_asset_id)
);

-- 8. 统一后台任务表、扫描根与基线
CREATE TABLE tasks (
    id               TEXT PRIMARY KEY,
    task_type        TEXT NOT NULL CHECK (task_type IN (
                         'scan', 'space_analyze', 'dedup', 'cleanup', 'relocate', 'backup', 'restore', 'git_fetch', 'ai_batch'
                     )),
    status           TEXT NOT NULL CHECK (status IN (
                         'queued', 'running', 'paused', 'canceling', 'canceled', 'completed', 'failed'
                     )),
    cancel_requested INTEGER NOT NULL DEFAULT 0,
    progress_done    INTEGER NOT NULL DEFAULT 0,
    progress_total   INTEGER,                        -- 总量未知时严格为 NULL
    checkpoint_json  TEXT NOT NULL DEFAULT '{}',
    error_message    TEXT,
    started_at       TEXT NOT NULL,
    finished_at      TEXT
);

CREATE TABLE scan_roots (
    id                    TEXT PRIMARY KEY,
    path                  TEXT NOT NULL UNIQUE,
    volume_id             TEXT,
    max_depth             INTEGER NOT NULL DEFAULT 6 CHECK (max_depth BETWEEN 0 AND 32),
    profile               TEXT NOT NULL DEFAULT 'smart' CHECK (profile IN ('smart', 'apps', 'projects', 'archives', 'custom')),
    exclude_patterns_json TEXT NOT NULL DEFAULT '[]',
    is_enabled            INTEGER NOT NULL DEFAULT 1,
    last_baseline_scan_id TEXT,
    created_at            TEXT NOT NULL
);

CREATE TABLE scan_sessions (
    id               TEXT PRIMARY KEY,
    task_id          TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    status           TEXT NOT NULL CHECK (status IN ('queued', 'running', 'paused', 'canceling', 'canceled', 'completed', 'failed')),
    mode             TEXT NOT NULL CHECK (mode IN ('full', 'incremental', 'resume')),
    resource_tier    TEXT NOT NULL DEFAULT 'balanced' CHECK (resource_tier IN ('low', 'balanced', 'turbo')),
    rule_engine_hash TEXT NOT NULL,
    started_at       TEXT NOT NULL,
    finished_at      TEXT,
    summary_json     TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE scan_coverage (
    id             TEXT PRIMARY KEY,
    scan_id        TEXT NOT NULL REFERENCES scan_sessions(id) ON DELETE CASCADE,
    root_id        TEXT REFERENCES scan_roots(id) ON DELETE SET NULL,
    target_path    TEXT NOT NULL,
    status         TEXT NOT NULL CHECK (status IN (
                       'completed', 'excluded', 'depth_limited', 'failed', 'skipped', 'offline', 'canceled'
                   )),
    reason_code    TEXT NOT NULL,
    detail_message TEXT NOT NULL DEFAULT '',
    dir_count      INTEGER NOT NULL DEFAULT 0,
    file_count     INTEGER NOT NULL DEFAULT 0
);

-- 9. 发现中心候选与暂缓审阅状态
CREATE TABLE discovery_candidates (
    id                  TEXT PRIMARY KEY,
    scan_id             TEXT NOT NULL REFERENCES scan_sessions(id) ON DELETE CASCADE,
    candidate_key       TEXT NOT NULL,
    change_type         TEXT NOT NULL CHECK (change_type IN (
                            'new', 'updated', 'moved_hint', 'conflict', 'reclassified', 'missing', 'offline'
                        )),
    proposed_asset_json TEXT NOT NULL,
    target_asset_id     TEXT REFERENCES assets(id) ON DELETE SET NULL,
    confidence          REAL NOT NULL,
    tier                TEXT NOT NULL CHECK (tier IN ('auto_recommended', 'pending_review', 'excluded_log')),
    evidence_json       TEXT NOT NULL,
    review_state        TEXT NOT NULL DEFAULT 'unreviewed' CHECK (review_state IN (
                            'unreviewed', 'deferred', 'ignored_once', 'ignored_forever', 'accepted', 'rejected'
                        )),
    created_at          TEXT NOT NULL
);

-- 10. 声明式规则包与人工覆写
CREATE TABLE recognition_rule_packs (
    id            TEXT PRIMARY KEY,
    pack_id       TEXT NOT NULL,
    version       TEXT NOT NULL,
    name          TEXT NOT NULL,
    author        TEXT NOT NULL DEFAULT '',
    source_type   TEXT NOT NULL CHECK (source_type IN ('builtin', 'personal', 'imported')),
    is_enabled    INTEGER NOT NULL DEFAULT 1,
    manifest_yaml TEXT NOT NULL,
    installed_at  TEXT NOT NULL,
    UNIQUE(pack_id, version)
);

CREATE TABLE user_overrides (
    id            TEXT PRIMARY KEY,
    scope_type    TEXT NOT NULL CHECK (scope_type IN ('asset', 'canonical_path', 'file_id')),
    scope_value   TEXT NOT NULL,
    override_kind TEXT NOT NULL CHECK (override_kind IN (
                      'pin_independent', 'assign_parent', 'exclude_path', 'never_merge', 'force_kind', 'force_delivery'
                  )),
    payload_json  TEXT NOT NULL,
    created_at    TEXT NOT NULL
);

CREATE TABLE review_batches (
    id                     TEXT PRIMARY KEY,
    before_global_revision INTEGER NOT NULL,
    after_global_revision  INTEGER NOT NULL,
    undo_payload_json      TEXT NOT NULL,
    is_undone              INTEGER NOT NULL DEFAULT 0,
    created_at             TEXT NOT NULL
);

-- 11. 组合启动、运行实例与日志
CREATE TABLE launch_groups (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL
);

CREATE TABLE launch_group_steps (
    id              TEXT PRIMARY KEY,
    group_id        TEXT NOT NULL REFERENCES launch_groups(id) ON DELETE CASCADE,
    entrypoint_id   TEXT NOT NULL REFERENCES entrypoints(id) ON DELETE CASCADE,
    step_order      INTEGER NOT NULL,
    depends_on_json TEXT NOT NULL DEFAULT '[]',
    reuse_if_ready  INTEGER NOT NULL DEFAULT 1
);

-- 注: UI 展示的第 9 种状态 'not_running' 为无活跃实例时的派生状态，不落入本表
CREATE TABLE runtime_instances (
    id                  TEXT PRIMARY KEY,
    entrypoint_id       TEXT NOT NULL REFERENCES entrypoints(id) ON DELETE CASCADE,
    pid                 INTEGER NOT NULL,
    process_start_time  INTEGER NOT NULL,            -- Windows FILETIME, 防 PID 复用
    cmdline_fingerprint TEXT NOT NULL,
    status              TEXT NOT NULL CHECK (status IN (
                            'starting', 'initializing', 'ready', 'running_task',
                            'ready_unknown', 'stopping', 'exited', 'failed'
                        )),
    bound_port          INTEGER,
    resolved_url        TEXT,
    exit_code           INTEGER,
    started_at          TEXT NOT NULL,
    ended_at            TEXT
);

CREATE TABLE launch_logs (
    id                TEXT PRIMARY KEY,
    instance_id       TEXT NOT NULL REFERENCES runtime_instances(id) ON DELETE CASCADE,
    entrypoint_id     TEXT NOT NULL REFERENCES entrypoints(id) ON DELETE CASCADE,
    deployment_id     TEXT NOT NULL REFERENCES deployments(id) ON DELETE CASCADE,
    exit_code         INTEGER,
    error_summary     TEXT NOT NULL DEFAULT '',
    log_tail_redacted TEXT NOT NULL DEFAULT '',      -- 最多保留脱敏后 2,000 行 / 2 MiB
    started_at        TEXT NOT NULL,
    ended_at          TEXT
);

-- 12. Git 与版本更新生命周期
CREATE TABLE git_repos (
    id                     TEXT PRIMARY KEY,
    deployment_id          TEXT NOT NULL UNIQUE REFERENCES deployments(id) ON DELETE CASCADE,
    common_git_dir         TEXT NOT NULL,
    is_worktree            INTEGER NOT NULL DEFAULT 0,
    current_branch         TEXT,
    head_commit            TEXT,
    remote_url             TEXT,
    sync_state             TEXT NOT NULL DEFAULT 'unknown' CHECK (sync_state IN (
                               'synced', 'ahead', 'behind', 'diverged', 'no_upstream', 'unknown'
                           )),
    has_local_only_work    INTEGER NOT NULL DEFAULT 0,
    local_work_detail_json TEXT NOT NULL DEFAULT '{}',
    last_fetched_at        TEXT
);

CREATE TABLE update_channels (
    id                 TEXT PRIMARY KEY,
    deployment_id      TEXT NOT NULL REFERENCES deployments(id) ON DELETE CASCADE,
    channel_role       TEXT NOT NULL CHECK (channel_role IN ('primary', 'reference')),
    channel_type       TEXT NOT NULL CHECK (channel_type IN ('upstream_git', 'github_release', 'repack_feed', 'winget', 'scoop', 'custom_url')),
    source_url         TEXT NOT NULL,
    include_prerelease INTEGER NOT NULL DEFAULT 0,
    pinned_version     TEXT,
    skipped_version    TEXT,
    latest_version     TEXT,
    release_notes_md   TEXT,
    last_checked_at    TEXT
);

-- 13. 文件清单、哈希缓存、确认令牌、操作日志、隔离区与备份恢复点
CREATE TABLE deployment_files (
    id                TEXT PRIMARY KEY,
    deployment_id     TEXT NOT NULL REFERENCES deployments(id) ON DELETE CASCADE,
    volume_id         TEXT NOT NULL,
    file_index        TEXT NOT NULL,
    relative_path     TEXT NOT NULL,
    size_bytes        INTEGER NOT NULL,
    category          TEXT NOT NULL CHECK (category IN (
                          'binary', 'env', 'cache', 'model', 'user_output', 'config', 'doc', 'other'
                      )),
    is_user_protected INTEGER NOT NULL DEFAULT 0,
    link_count        INTEGER NOT NULL DEFAULT 1,
    last_seen_scan_id TEXT
);

CREATE TABLE file_hash_cache (
    volume_id     TEXT NOT NULL,
    file_index    TEXT NOT NULL,
    file_size     INTEGER NOT NULL,
    mtime_ns      INTEGER NOT NULL,
    prehash       TEXT,
    full_blake3   TEXT,
    updated_at    TEXT NOT NULL,
    PRIMARY KEY (volume_id, file_index)
);

CREATE TABLE restore_points (
    id             TEXT PRIMARY KEY,
    trigger_action TEXT NOT NULL,
    snapshot_path  TEXT NOT NULL,                    -- 仅 SQLite 快照，不含项目文件本体
    created_at     TEXT NOT NULL
);

CREATE TABLE confirm_tokens (
    token_hash           TEXT PRIMARY KEY,  -- 仅存 SHA-256(token) 十六进制，明文 token 只在签发响应中出现一次，禁止落库/写日志
    operation_type       TEXT NOT NULL CHECK (operation_type IN (
                             'cleanup', 'registry_cleanup', 'relocate', 'relink_offline', 'restore', 'git_fast_forward', 'quarantine_purge'
                         )),
    actor_kind           TEXT NOT NULL CHECK (actor_kind IN ('gui', 'cli')),
    actor_pid            INTEGER NOT NULL,
    payload_hash         TEXT NOT NULL,
    preview_revision     INTEGER NOT NULL,
    preview_summary_json TEXT NOT NULL,
    expires_at           TEXT NOT NULL,
    consumed_at          TEXT,
    created_at           TEXT NOT NULL
);

CREATE TABLE operation_journal (
    id               TEXT PRIMARY KEY,
    task_id          TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    operation_type   TEXT NOT NULL,
    restore_point_id TEXT REFERENCES restore_points(id) ON DELETE SET NULL,
    step_index       INTEGER NOT NULL,
    target_path      TEXT,
    dest_path        TEXT,
    status           TEXT NOT NULL CHECK (status IN ('pending', 'in_progress', 'completed', 'failed', 'rolled_back')),
    detail_json      TEXT NOT NULL DEFAULT '{}',
    error_message    TEXT,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL
);

CREATE TABLE quarantine_records (
    id              TEXT PRIMARY KEY,
    journal_id      TEXT REFERENCES operation_journal(id) ON DELETE SET NULL,
    asset_id        TEXT REFERENCES assets(id) ON DELETE SET NULL,
    original_path   TEXT NOT NULL,
    quarantine_path TEXT NOT NULL,
    volume_id       TEXT NOT NULL,
    file_size_bytes INTEGER NOT NULL,
    restored_at     TEXT,
    purged_at       TEXT,
    created_at      TEXT NOT NULL
);

CREATE TABLE backup_records (
    id               TEXT PRIMARY KEY,
    backup_scope     TEXT NOT NULL CHECK (backup_scope IN ('catalog', 'knowledge', 'project_files', 'custom')),
    target_path      TEXT NOT NULL,
    physical_disk_id TEXT,
    is_encrypted     INTEGER NOT NULL DEFAULT 0,
    size_bytes       INTEGER NOT NULL,
    manifest_json    TEXT NOT NULL,
    trial_restore_ok INTEGER NOT NULL DEFAULT 0,
    created_at       TEXT NOT NULL
);

-- 14. 个人知识库与中文 FTS5 (trigram)
CREATE TABLE kb_documents (
    id                   TEXT PRIMARY KEY,
    asset_id             TEXT REFERENCES assets(id) ON DELETE SET NULL,
    deployment_id        TEXT REFERENCES deployments(id) ON DELETE SET NULL,
    entrypoint_id        TEXT REFERENCES entrypoints(id) ON DELETE SET NULL,
    doc_type             TEXT NOT NULL CHECK (doc_type IN (
                             'quick_note', 'usage_guide', 'runbook', 'troubleshooting', 'review_eval', 'tutorial_ref'
                         )),
    title                TEXT NOT NULL,
    content_md           TEXT NOT NULL,
    verification_state   TEXT NOT NULL DEFAULT 'unverified' CHECK (verification_state IN (
                             'verified', 'unverified', 'needs_review', 'obsolete', 'superseded', 'historical'
                         )),
    origin               TEXT NOT NULL DEFAULT 'user' CHECK (origin IN ('user', 'from_run', 'ai_draft', 'mcp_draft', 'imported')),
    error_signature      TEXT,
    attempted_fixes_json TEXT NOT NULL DEFAULT '[]',
    superseded_by_id     TEXT REFERENCES kb_documents(id) ON DELETE SET NULL,
    current_revision     INTEGER NOT NULL DEFAULT 1,
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL
);

CREATE TABLE kb_revisions (
    id          TEXT PRIMARY KEY,
    doc_id      TEXT NOT NULL REFERENCES kb_documents(id) ON DELETE CASCADE,
    revision    INTEGER NOT NULL,
    content_md  TEXT NOT NULL,
    change_note TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL,
    UNIQUE(doc_id, revision)
);

CREATE TABLE kb_doc_attachments (
    doc_id        TEXT NOT NULL REFERENCES kb_documents(id) ON DELETE CASCADE,
    attachment_id TEXT NOT NULL REFERENCES kb_attachments(id) ON DELETE CASCADE,
    display_order INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (doc_id, attachment_id)
);

CREATE TABLE kb_workflows (
    id         TEXT PRIMARY KEY,
    title      TEXT NOT NULL,
    goal       TEXT NOT NULL,
    steps_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE VIRTUAL TABLE kb_fts USING fts5(
    doc_id UNINDEXED,
    title,
    content_md,
    error_signature,
    tokenize = 'trigram'
);

CREATE TRIGGER trg_kb_fts_ai AFTER INSERT ON kb_documents BEGIN
    INSERT INTO kb_fts(doc_id, title, content_md, error_signature)
    VALUES (new.id, new.title, new.content_md, COALESCE(new.error_signature, ''));
END;

CREATE TRIGGER trg_kb_fts_ad AFTER DELETE ON kb_documents BEGIN
    DELETE FROM kb_fts WHERE doc_id = old.id;
END;

CREATE TRIGGER trg_kb_fts_au AFTER UPDATE OF title, content_md, error_signature ON kb_documents BEGIN
    DELETE FROM kb_fts WHERE doc_id = old.id;
    INSERT INTO kb_fts(doc_id, title, content_md, error_signature)
    VALUES (new.id, new.title, new.content_md, COALESCE(new.error_signature, ''));
END;

-- 15. AI 配置、MCP 授权(默认全拒绝)与审计、动态集合
CREATE TABLE saved_views (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    filter_json TEXT NOT NULL,
    layout_json TEXT NOT NULL DEFAULT '{}',
    created_at  TEXT NOT NULL
);

CREATE TABLE ai_providers (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    mode         TEXT NOT NULL CHECK (mode IN ('local', 'cloud')),
    endpoint_url TEXT NOT NULL,
    model_name   TEXT NOT NULL,
    secret_ref   TEXT,                               -- 引用 Windows Credential Manager
    max_tokens   INTEGER NOT NULL DEFAULT 4096,
    is_enabled   INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE mcp_clients (
    id                     TEXT PRIMARY KEY,
    client_name            TEXT NOT NULL UNIQUE,
    token_hash             TEXT NOT NULL,
    is_enabled             INTEGER NOT NULL DEFAULT 0,
    allowed_assets_json    TEXT NOT NULL DEFAULT '[]', -- 默认全拒绝，必须显式开通
    allowed_fields_json    TEXT NOT NULL DEFAULT '[]',
    allow_draft_write      INTEGER NOT NULL DEFAULT 0,
    allow_confirmed_launch INTEGER NOT NULL DEFAULT 0,
    revoked_at             TEXT,
    created_at             TEXT NOT NULL
);

CREATE TABLE mcp_audit_logs (
    id          TEXT PRIMARY KEY,
    client_id   TEXT NOT NULL REFERENCES mcp_clients(id) ON DELETE RESTRICT,
    method      TEXT NOT NULL,
    target_id   TEXT,
    decision    TEXT NOT NULL CHECK (decision IN ('allowed', 'denied', 'user_confirmed', 'user_rejected')),
    result_code TEXT NOT NULL,
    created_at  TEXT NOT NULL
);

-- 核心高频索引与部分唯一约束
CREATE INDEX idx_deployments_asset ON deployments(asset_id);
CREATE UNIQUE INDEX idx_deployments_preferred ON deployments(asset_id) WHERE is_preferred = 1;
CREATE INDEX idx_entrypoints_deployment ON entrypoints(deployment_id);
CREATE UNIQUE INDEX idx_entrypoints_preferred ON entrypoints(deployment_id) WHERE is_preferred = 1;
CREATE INDEX idx_relations_source ON asset_relations(source_asset_id);
CREATE INDEX idx_relations_target ON asset_relations(target_asset_id, target_resource_id);
CREATE UNIQUE INDEX idx_asset_relations_unique ON asset_relations(
    source_asset_id, relation_type,
    COALESCE(target_asset_id, ''), COALESCE(target_resource_id, ''), COALESCE(target_env_id, '')
);
CREATE UNIQUE INDEX idx_update_channels_primary ON update_channels(deployment_id) WHERE channel_role = 'primary';
CREATE INDEX idx_candidates_scan_tier ON discovery_candidates(scan_id, tier, review_state);
CREATE INDEX idx_deployment_files_dep ON deployment_files(deployment_id, category);
CREATE INDEX idx_kb_asset ON kb_documents(asset_id, verification_state);

INSERT INTO schema_migrations VALUES(1,'initial',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=1;
