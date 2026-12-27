# R6：单根只读项目名称预览 CLI

`lpm --json discovery preview-projects --root "C:\\示例目录"`（Linux 使用本机绝对路径）。仅一个显式根，不默认当前目录、全盘或已保存范围；重复根、相对路径、缺参数及不能无损表示的参数均拒绝。可省略全局 `--data-dir`；若提供亦完全忽略，不打开/创建/检查台账。其他旧命令仍保持原有参数和台账契约。此命令直接调用新的 core 薄函数，不增加 JSON-RPC、Tauri 或 GUI 的入口。

沿用 CLI 1.0 JSON envelope：`command="discovery preview-projects"`；成功的 `data` 包含输入 `root_path`、R4 `inventory` 计数与身份、`coverage` 计划未进入边界及局部 gap（按相对路径、状态、原因排序，保每个事件，不列已完成目录）、原 R5 `projects` 报告（同根身份、候选和延迟证据）。`scope_complete=false` 明确表示浅范围有缺口，仍可查看已见正证；`true` 不代表整个盘或所有深层完整。根无法建立安全观察范围时退出非零、无 data；缺失为 ERR_NOT_FOUND，非法/非普通路径为 ERR_VALIDATION，权限为 ERR_IO_PERMISSION，其他无法完成根建立为 ERR_IO；不返回假成功空库。

只用 R4 三层事实和 R5 未验证名称条件，不读项目文件内容、不执行项目、不跟随链接、不写/打开台账，不建立审批门槛，也不自动归类、登记、删除或推断独立项目/归属/真实入口。输出位置和身份供本机核对，请勿未经许可外发实际路径。实际 Windows 目录、识别准确性和自动入库仍需后续独立验收；交叉编译不是运行验收。
