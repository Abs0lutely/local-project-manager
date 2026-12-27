# R1：首次使用前的只读盘符预览接口

此接口只返回本机盘符的元数据和建议，不是扫描、范围确认、自动登记或真实首页接入。

- Core/桌面 JSON-RPC 方法：`scope.preview_volumes`，参数必须是明确的空对象 `{}`。例如 `{"jsonrpc":"2.0","id":1,"method":"scope.preview_volumes","params":{}}`。无路径、身份、深度或其他调用参数。
- CLI：`lpm --json --data-dir PATH scope preview-volumes`。沿用原 CLI 全局参数语法；该新方法不尝试读取、创建、修改或声明该数据目录。PATH 可以是不存在的独立测试目录。
- 响应 `supported` 和 `state`：`ready` 为实际枚举到至少一个可用盘；`empty` 为枚举成功且没有盘符；`unavailable` 为枚举返回盘符但均不可用；`unsupported` 为平台不支持（另有 reason，不能当成零盘）。枚举失败另返回结构化错误 `ERR_IO_PERMISSION`。
- `volumes` 保留原盘符枚举字段 letter/path/kind/available/default_selected/volume_id/label/free_bytes/total_bytes/unavailable_reason。未知字段保持 null，排序/去重与原枚举一致。旧 `default_selected` 仍表示旧范围建议（符合旧 fixed 或 removable 语义），**本接口的新建议只使用每行 `suggested_selected`（fixed 且 available）和顶层 `suggested_depth:3`**。这不是已登记 scope 或实际采集深度。
- 使用既有 Platform/Win32 只读盘符与卷身份、容量接口；不遍历目录内容，不建立或修改库、范围、根、任务或注册表。只有该新方法独立于桌面 catalogue claim 和 core DB 路径，不放宽其他方法的现有校验。
- 本切片只实现合同。非 Windows 的真实执行及隔离 fake Platform 可以验证接口的成功、错误和无副作用；Windows 的真实盘符/身份/容量、GUI 首次首页、真实扫描及自动入库仍各自需要明确授权后的实际验收。
