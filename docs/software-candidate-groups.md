# 运行软件候选的路径分组

`discovery preview-projects --root ABS_LOCAL_PATH` 与 `scope.preview_volume_projects` 的只读浅扫报告新增 `software_groups`。它从同一次 R4 遍历产生的 `software_candidates.candidates` 投影，同根按路径组件校验真实的最近已观察候选祖先。原报告、候选、暂缓行、证据及覆盖字段保留。每组包含顶层 `relative_root` 及 `members[{relative_root,nearest_candidate_ancestor}]`，可用路径回查原始证据。不同根单独分组；同名、兄弟和仅有共同字符串前缀的路径不会合并。

`root_identity` 与原软件报告相同。`group_count` 数顶层路径组，`observed_candidate_count` 数原候选，`nested_candidate_count` 数有祖先的候选。各计数不包含 `deferred`。空候选给 0/0/0。重复路径、缺失或非最近祖先、无效路径或无效根身份使投影为 `state: "unavailable"`、`reason: "invalid_candidate_ancestry"`，保留原观察数，组数和嵌套数为 null，`groups` 为空。读取缺口和计划边界以原覆盖字段为准。

例如 `Product-v1/Product-v1.exe` 与 `Product-v1/data/bin/runtime-v2.exe` 可提供两条候选观察和一个路径组。组表达已观察的目录关系，无法确定上级程序的所有权、子程序是否是独立产品、主入口或产品数量。原始证据可供后续复核。资格页同时校验旧报告和带新字段的报告，仍显示既有项目内容。

普通 Windows 盘符根的 `software_groups` 带有 `boundary_policy: "windows_drive_root_isolated"`。先按原规则核验全部最近祖先关系，再仅在计算路径组时断开指向盘根 `.` 的关系。盘根候选单独成组，原来直接指向盘根的候选各自成为顶层组，更深的层级保留。组成员和原候选的最近祖先仍记录原观察，例如晋升的顶层成员仍可引用 `.`。普通目录及没有此字段的旧报告沿用原分组规则；无法核验的分组仍为 unavailable。
