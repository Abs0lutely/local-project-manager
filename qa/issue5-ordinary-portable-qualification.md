# R07 普通盘点：本地便携来源声明专项（Windows）
目的：实测普通用户路径，不用 formal discovery CLI 代替 GUI，不改原始测试目录。基线 f9607a99d1eb791e13e090c69e6bd303b6a7f939。必须安装/运行绑定待验提交的 Windows 包，启动新隔离台账。
1. 在 G:\dot-software-tests 下使用全新 R07-... 合成目录：
   `python qa/issue5-ordinary-windows-fixture.py G:\dot-software-tests\R07-<new> 1`
   记录命令回执；EXE 只有惰性 PE 结构，无运行代码。**不要启动 fixture EXE/CMD**。
2. 从普通首页选上述父目录开始盘点（与默认所有盘符普通分类共享 scan_observation）。等待自动保存并返回项目库。筛选独立软件并搜 PhotoKit，显示一组，非安装登记、开发项目、整合包；打开详情，文字为本地说明及对应入口、未验证发布方或运行，非自动安装记录/启动权限。对照英文与另一中文名称；未知/否定/入口不匹配/第三方样本不晋升为便携，NodeSource 应维持真实项目证据。原 bundle 分类维持既有结果。
3. 在同一目录同一台账顺序执行脚本 stage=2、3，每次从普通首页重新选相同目录扫描，确保同一物理 EXE、唯一 provisional_id、相同一组；加 start.cmd 和禁止第三方整合包不改变便携来源。保留实际 GUI 和 DB 报告 digest/READMe SHA 证据；确认无新正式 assets。
4. Stage=4 说明超单文 8192B，应该标“上次便携声明”或证据待核，不将未检查伪称已检查；Stage=5 README 改成版本信息，实际复查撤销自动便携来源，移入未分类。同一目录 ID、同一 EXE；重开复读。
5. 可独立挑合成正例改为人工资源，设忽略，重扫保留人工分类/隐藏状态（不破坏自动证据）。
6. 检查正常退出、没有后台 fixture 进程、未调 launch。不要为此修改 C2 或原测试目录。
未覆盖：真实全盘性能、多盘复杂同时不同类型或冲突人工决策的历史归并、实际 Windows registry 冲突优先（Linux 只核共享分类逻辑）、更复杂 README 语义、仅脚本入口、无 PE 文件头、整合包新分类、正式多入口角色问题。不得把专项通过说成 C2 或整个产品通过。

## 云端复现与验证
- 在支持真实 Linux pinned FS 的隔离目录运行：
  `PANDIAN_R07_ORDINARY_TEST_RECEIPTS=/absolute/new/receipts cargo test --locked -p lpm-core --lib r07_ordinary_source_projection_reopens_real_sqlite_without_auto_launch -- --nocapture`（预先建立独立输出目录；不设置该变量则仅输出日志）
- UI 锁依赖：`cd ui && npm ci && npm run build`。
- UI 数据映射（实际 core JSON 输入，不是 Windows GUI）：`cd ui && node ../qa/check-issue5-ordinary-renderer.mjs /absolute/new/receipts`。Node 中只模拟 CSS 能力，不伪造目录、报告、SQLite 或源识别结果。


## 必须补齐：同物理项跨扫描根（不必全盘）
另用全新的隔离父目录，不扫测试区现有其他数据：`python qa/issue5-ordinary-windows-fixture.py G:\dot-software-tests\R07-overlap-<new>\Programs 1 --start-unknown`。同台账先选择 R07-overlap-<new> 父目录，PhotoKit 未分类。阶段2（同一 fixture 命令不带 --start-unknown）生成明确来源，选择 Programs 子目录复扫，PhotoKit 应仍只有一个可见组且原可见 ID 不变，其他范围只显示一条位置观察。阶段3选父目录，仍便携；阶段4选子目录，旧声明显示历史；阶段5选父目录，确实删来源而降未分类。每轮保存报告、证据摘要、物理身份和 UI 实际行；勿运行惰性 EXE/CMD。这项与正常一键全盘后用户指定目录复扫共享逻辑。
Linux 专项：设置 PANDIAN_R07_OVERLAP_RECEIPTS 到独立空目录，`cargo test --locked -p lpm-core --lib r07_overlap_real_parent_and_selected_folder -- --nocapture`；在 ui 中 `node ../qa/check-issue5-overlap-renderer.mjs /absolute/receipts` 使用真实列表核对21轮、人工纠错和模拟安装证明优先，不冒充 Windows 实机。
安装优先的 Linux 对照只检查共享 core 在同物理夹的合成登记凭证优先于本地便携声明；实际 renderer 因 Linux 不是 Windows GUID 而拒绝显示已安装，不能当成真实 Windows 登记验收。既有 selected_parent_child_merge_physical_but_preserve_old_manual_and_different_file 测试仅在 Windows 编译，Linux 的过滤结果 0 项不算通过。
