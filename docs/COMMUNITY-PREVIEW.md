# 盘点 · 社区预览与协作

此分支用于构建独立桌面的 RC2 预发布包，并非稳定版。它从公开的 v0.4.0 RC1 继续演进；[旧 RC1](https://github.com/Abs0lutely/local-project-manager/releases/tag/v0.4.0-rc.1) 使用浏览器应用窗口，其下载物与本分支的 Tauri/WebView2 桌面及安装器源码不是同一构建。不要把不同报告中的「通过」外推到这个分支的所有行为。

## 需求与方向

- [产品需求](PRODUCT-REQUIREMENTS.md)：15 轮讨论、Q1–Q116，包含长期设想，不等于实现清单。
- [路线图](ROADMAP.md) · [开发计划](DEVELOPMENT-PLAN.md)：当前承诺、后续方向与 D01–D12 里程碑。
- [架构](ARCHITECTURE.md) · [识别规则](RECOGNITION-RULES.md) · [测试计划](TEST-PLAN.md)：解释主项、独立子项目、附属组件、交付身份及可复现验收方法。清理、移出台账与物理删除含义不同。

## 实验和验收

| 文档 | 记录范围 |
|---|---|
| [D01](D01-BASELINE.md)、[D02](D02-VALIDATION.md)、[D03](D03-VALIDATION.md)、[D04](D04-VALIDATION.md)、[D05](D05-VALIDATION.md) | 识别、扫描、旧台账、用户判断保留的阶段基线 |
| [D06](D06-VALIDATION.md)、[D07](D07-VALIDATION.md) | Tauri 桌面原型与 Python/Rust 遍历对照，不代表最终安装包 |
| [D08](D08-VALIDATION.md)、[D09](D09-VALIDATION.md)、[D10](D10-VALIDATION.md) | 项目库、工具用途与工作入口、空间及清理预览 |
| [D11](D11-VALIDATION.md)、[D12](D12-VALIDATION.md) | 集成、留出样本和旧浏览器候选打包历史 |
| [v0.4 验收矩阵](V04-ACCEPTANCE.md) | 独立桌面候选的安装/便携、真实界面及未通过或未覆盖范围 |
| [实盘识别复验（脱敏）](REAL-WORLD-VALIDATION.md) | 同一批真实目录前后对照、旧台账兼容性及剩余误列反例；不是全盘准确率 |

历史记录保留方法、聚合统计、失败与跳过项。测试设备身份、真实路径、目录/软件清单、截图、台账、构建产物和原始日志不随本分支发布。

## 历史对照：社区实验快照 cdd3314 的 Windows 回归（非 RC2 构建结果）

此结果只针对本分支拟公开的桌面源码与这次 Windows 11 x64 / Python 3.10.10 隔离回归；不要用上面的历史包结果覆盖它。

| 检查 | 结果 |
|---|---|
| `python -m unittest discover -s tests -v` | 116 项：104 通过、10 失败、2 因 Windows 符号链接权限跳过；退出码 1 |
| `python -m tests.d01_samples --strict` | 静态扫描断言失败；退出码 1 |
| 不含本地后续变更的已提交源码基线 | 复跑 16 个相关测试全部通过；严格样本检查也通过（两项退出码均为 0）。只对比相关用例，未重跑基线全套 |

该历史快照含未纳入 RC2 的实验性识别改动。十个失败都触发同一类边界：扫描调用系统 PowerShell 子进程批量**读取** EXE 版本信息，现有测试把「扫描启动任何子进程」当作禁止行为并拦截。结果**不等于观察到待扫描的 EXE 被执行**。需要进一步决定如何保持并验证扫描的只读、取消和不运行目标程序的约束，而不是直接删除断言。

触发用例（参考 [测试计划](TEST-PLAN.md)）：

- `test_exposed_candidate_families_keep_the_original_annotations`（H01 子用例）
- `test_bundle_launchers_keep_webui_together_and_nested_service_separate`
- `test_common_distribution_groups_children_and_reuses_observed_resources`
- `test_distinguishes_delivery_and_course_exercises`
- `test_maintainers_and_diagnostics_are_separate_from_normal_shortcuts`
- `test_negated_distribution_claim_does_not_define_delivery`
- `test_nested_source_needs_evidence_beyond_a_readme_to_become_a_child_project`
- `test_repack_retains_daily_entries_and_explains_source_and_maintenance`
- `test_rescan_preserves_manual_entry_number_and_metadata`
- `test_separates_standalone_tool_from_private_copies`

在 Windows 的隔离数据目录可先复现一个用例：

```powershell
python -m unittest tests.test_inventory.GroupedInventoryTests.test_bundle_launchers_keep_webui_together_and_nested_service_separate -v
```

## 如何帮忙

欢迎提交一份最小反例：匿名目录结构、可复现命令、预期主项/子项/入口、实际结果、影响及版本。Windows 体验反馈请说明是旧 RC1 便携版还是本预览源码构建。请勿附带真实台账、可识别的本地路径、机器名、个人信息、凭据或未脱敏截图。

改进优先级：先降低错误归组和人工审阅负担，再扩大扫描范围；建议先用一个标注样本证明改动不会漏掉真正独立的对象。源码运行、隔离台账和打包说明见 [Windows 本地开发](WINDOWS-11.md)。
