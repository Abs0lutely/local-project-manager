# R3：独立 Tauri 只读盘符资格宿主

这是 opt-in 资格 binary，不是正式产品默认入口、安装器或真实扫描。

1. 使用原 Node 锁在 `ui/` 执行 `npm ci --ignore-scripts`、`npm run build`，生成原主页及 R2 独立 `volume-preview.html`。
2. 通过同源码锁定工具链执行 `cargo build --locked -p lpm-desktop --no-default-features --features volume-preview-host --bin lpm-volume-preview`；Windows 原生编译/运行先以独立已授权环境进行。如跨目标构建，另显式传 `--target`，跨编译成功不是 Windows 运行成功。
3. 启动必须明确指定已创建的**全新、空、普通、本机固定盘专属测试目录**作 WebView profile，形式为 `lpm-volume-preview --profile-dir ABSOLUTE_DIRECTORY`。未指定、目录不存在、相对路径/盘根、链接或非空目录均拒绝；不创建或清空目录，不使用任何默认台账或旧 WebView profile。再次启动使用另一新的空测试目录。WebView 运行时可在该授权profile生成自己的文件。
4. 新窗口仅加载独立本地预览页，withGlobalTauri=false，没有插件能力或新窗口，导航限制为该实际预览资源。不运行旧产品初始化/迁移、目录唤醒、扫描或登记。仅注册 `rpc`，使用 R1 精确只读 `scope.preview_volumes` 严格参数/信封；其他方法及参数一律拒绝。
5. 真实 Windows 上需另测：从新窗口点击“读取本机盘符（只读）”，核实际卷列表与 Win32 对照、建议、容量未知、权限异常；确认仅 WebView 专用目录可能有变化，原台账、真实文件无写，退出关闭自身窗口。本切片不接正式首页，不声称真实盘符、扫描、自动入库或用户旅程已通过。
