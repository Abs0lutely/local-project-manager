# R11：同一次浅查返回项目与运行软件名称候选
- 原 `lpm --json [--data-dir PATH] discovery preview-projects --root ABS_LOCAL_PATH` 的显式单根、无台账、已有错误与身份guard保持不变。R4仅一次枚举（普通或已核固定卷入口），同一观察流交R9 collector，其已内嵌原R5投影；内部finish_with_projects直接返回原R5结果及原R9结果，不重复建项目索引或遍历目录。独立R9 finish API继续返回原软件报告。
- 原 `data.root_path/inventory/coverage/projects/project_groups` 字段保持，新增 `data.software_candidates`（原R9报告：同根identity、scope_complete、candidates、deferred）。每行同父普通EXE/脚本名称及大小、辅助名、覆盖、最近路径祖先等原证据，角色/主入口/所有权仍未验证，installed_state未评价。partial/未进入范围不表示无软件；不执行、不读PE/文件内容/注册表、不入库、不要求逐条审批。
- R7独立资格页仅兼容和严格校验该已知新增字段，仍保持原项目展示、按钮、样式、默认入口；旧4/5字段报告仍接受，不展示新增软件候选。新旧接口及原界面显示在实际合成浏览器/真实Linux CLI回归检查，Windows GNU交叉检查与真实机器验证分开。
