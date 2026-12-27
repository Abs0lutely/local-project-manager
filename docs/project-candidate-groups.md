# R9a：同一浅查根内的名称候选分组

此处的“候选组”只供阅读和后续分析，不是已合并产品、实际归属、已确认入口或入库记录。保留 R5 原始名称候选、嵌套最近候选祖先、每条证据、未充分线索、覆盖和根身份；原 R6 四个顶层 data 字段不改名、不删除、不改变原数据。

纯 Rust `lpm_core::project_groups::group_project_candidates(&ProjectCandidateReport)` 调用 `group_candidate_paths(root_identity, &[(relative_root, nearest_candidate_ancestor)])`。只按同一报告中已实际观察的候选路径，严格验证普通相对路径、唯一性、路径组件、真正最近候选祖先（含盘根 "."），不使用字符串前缀/同名自动归并。沿已核的严格祖先链找到顶层候选，每组包含根观察及所有嵌套观察，组内按深度/路径确定次序并保每条最近候选祖先引用。不同根必须单独调用；没有所有权或版本等证明。可能是真独立子项目的名称证据并未删除或永久合并，可供后续真正判定/人工纠正。

R6 `data.project_groups` 仅新增 `state, reason, root_identity, group_count, observed_candidate_count, nested_candidate_count, groups`。组引用 `relative_root, members[{relative_root,nearest_candidate_ancestor}]`；group_count 是顶层候选组，observed_candidate_count 为原全部候选条数，nested_candidate_count 为有祖先的观察数量。无候选为0/0/0；错误祖先/重复/非最近/不安全路径使纯函数拒绝，R6 降为 unavailable、reason=invalid_candidate_ancestry、组数/嵌套数为 null、原观察数保留、groups为空，原四字段仍可读。不以坏数据伪造组。局部读取缺口不作为“不存在”结论。

R7 独立资格页显示顶层候选组/观察候选/嵌套数，打开组展示每条实际名称证据及最近候选祖先、直接读取与子树缺口。旧四字段响应只可阅读未分组的原始观察；不编造分组计数。原默认产品入口、扫描算法、旧测试、自动登记和运行均未改变。实际合成目录、既有只读报告的私有回放以及浏览器模拟原生响应可验证本切片；真实Windows新宿主运行需独立验收。
