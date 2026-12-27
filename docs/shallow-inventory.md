# R4：浅层事实采集 primitive（非扫描任务或分类）
- Rust API `pandian_scanner::shallow_inventory::enumerate(root: &Path, emit: impl FnMut(InventoryEvent)) -> io::Result<InventorySummary>`。一根显式本地绝对目录，返回真实根 identity 和本轮汇总；根非法、离线或不能建立物理 pin 返回 I/O 错误，不产生假成功，调用者后续可以分别处理其他根。本切片不提供多根RPC、调度/停止、UI或入库/归类。
- 固定默认 `DEFAULT_DEPTH = 3`，根为 "." 和 path depth 0。读取根和 layer 1–3 的目录直接子项；层3的直接文件名仍记录（其路径深度4），层4目录名称记录但绝不入内，标记 ConfiguredDepth。不是整盘覆盖。
- 每个可表示观察名流式发 `InventoryEvent::Entry`（relative_path，depth，kind Directory/File/LinkOrReparse/Other/Unknown，只有普通文件的 metadata size_bytes）；同名不同路径不去重。使用现有 pinned::Dir、目录枚举及 metadata（不调用文件内容 read/regular/read_relative，不解析清单或README，不执行、不写台账）。不接旧20k/15秒/110k/分片等待、不在内存保整根列表，顺序为平台枚举顺序。
- 恰当且保守的计划边界：精确目录名 .git/node_modules/.pnpm/.venv/__pycache__（Windows ASCII 大小写无关）；保边界名称，不读其中内容、不判断项目归属。build/dist/target 不按通用名称剪枝。Windows 实际选择卷根时才排除根直子 $Recycle.Bin/System Volume Information 及 Windows/WinSxS，其他位置同名不因此剪。显式指定某依赖/系统目录为根可独立补扫，仍遵循深度与物理安全边界。
- 不进入链接/重解析点或特殊条目、跨物理卷或祖先循环；保可观察名称、planned boundary 原因，不将其叶子当缺失。目录 pin/元数据/枚举失败、不可表示名字、权限或期间变化记录 Gap，其他兄弟继续。单一目录 Complete 是本次直接枚举及其稳定性检查完成，不是全部后代或严格原子快照。
- `InventoryEvent::Coverage` 提供 path、状态 Complete / PlannedBoundary / Gap 及明确 enum 原因；汇总 entries_enumerated 为迭代项（含错误），entry_records 含根，directories_completed 为直接枚举完成数，planned_boundaries/gaps 为事件数。scope_complete 仅表示既定策略浅范围内没有 Gap；排除/深层/链接仍未进入，不等于全盘完整、识别准确或可以标记旧对象失效。
- Linux 真实合成与 Windows GNU 交叉检查可验证实现；真实 Windows 默认多盘一键扫描、性能、原生文件身份与最终分类/台账仍待独立切片/真机，不继承旧测试结果。
