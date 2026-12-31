# C3：普通项目库 · 批量改类别
父版本：`50f73c69874df8b05ffd5124df2e756a4f33de4c`。仅此一个功能切片。

## 原需求对照
- 原14份需求归档 `05-library-and-review-center.md` REQ-LIB-04/05/06（明确手选作用域、批处理及可撤销记录、部分成功和全局修订防覆盖）；`03-ipc-and-cli-contract.md` 第35行、`12-acceptance-test-matrix.md` AT-LIB-04 和部分成功语义。
- 最终计划 C3 批量纠错。普通项目库目前无分页，因此本票只支持「手选」或「勾选当前显式筛选内全部（≤500）」；切换盘符/搜索/修订清空选择，不会隐式修改其他筛选的结果。
- 高级发现原有推荐/跨页审阅未更动；批量忽略、归属、补录、其他类别列表未纳入本票。此票不是完整 C3 或全部 REQ-LIB 验收。

## 实现
普通项目库「未分类」→ 批量改类别 → 勾选 → 下拉目标 → 预览 → 确认。预览只读，可取消；确认重新核对身份和全局 revision，以**一个** SQLite 事务写人工类别决定。使用现有 schema 25：每个决定在该事务中仍具有独特连续 revision，避免与旧单项主键冲突；`review_batches` 中只生成一个专用 `ordinary_batch_category_v1` 回执，另建立已有机制的 SQLite 还原点；不生成正式资产、不改变识别算法、不写用户磁盘文件。个别对象未能核对时结构化返回 `succeeded[]/failed[]`，未成功保持原记录。硬数据库异常整批回滚。旧高级发现撤销类型无法解释该专用记录，按原有验证拒绝。

整批撤销入口：项目库顶部「撤销最近批量改类别」。重新打开程序同样可预览并整批撤销，不依赖页面临时状态。批次后有任何全局 revision 更新时拒绝旧批；单条撤销不能拆开批次。旧单项改类别和单项操作仍原样使用。

## 可复现验证（Linux 开发夹具）
所有输出路径必须是新建测试目录，禁止用真实台账或覆写既有测试目录。
```bash
cargo test --locked -p lpm-core ordinary_batch_partial_persistence_undo_and_stale_guard -- --nocapture
cargo test --locked -p lpm-desktop --lib ordinary_batch_category_boundary_rejects_malformed_without_initializing
cargo test --locked -p lpm-core manual_category
npm --prefix ui ci
npm --prefix ui run build
export PANDIAN_C3_FIXTURE=/absolute/new/batch-fixture
cargo test --locked -p lpm-core ordinary_batch_renderer_fixture -- --ignored
cargo build --locked -p lpm-desktop --example qa_batch_category_bridge
PANDIAN_CHROMIUM=/path/to/chromium python validation/c3-batch-category/browser.py target/debug/examples/qa_batch_category_bridge ui/dist "$PANDIAN_C3_FIXTURE" /absolute/new/batch-evidence
```
Rust 测例使用真实文件和 SQLite 报告数据，覆盖取消、重复/错误范围、部分成功、复开、整体撤销、复扫保留及 stale 拒绝。Chromium 测例通过**生产构建的普通项目库真实交互**连接实际 Rust `SimpleInventory::dispatch`；只模拟 Tauri 壳事件传输和 native window 状态，不模拟分类、保存、撤销或台账查询。真实交互过程故意在预览后移动一项合成目录测试部分成功，然后复开、撤销、再复开并验证旧单项改类别。

Windows/WebView2 安装版实际验收仍为单独门禁：用同一候选编译，优先 G 盘隔离合成夹具（不修改任何用户真实文件），通过原生窗口使用上述入口，确认两项成功一项因身份缺失拒绝、UI回执与 SQLite 回读匹配、重开保留、整批撤销、再次重开、后续编辑使撤销拒绝。不得将 Linux Chromium 视为 Windows 原生资格；未验证项目完整 C1/C2/C3 或安装包。

## 旧回归口径
原测试目录/断言未修改。运行同一套旧 desktop 和 schema_upgrade 测试，在精确父提交独立工作树重跑失败清单；旧 schema 期待版本 9/10 等不以修改断言冒充通过。证据中的原始日志和父/候选对比为准。
