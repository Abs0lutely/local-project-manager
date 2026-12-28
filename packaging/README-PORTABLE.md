# 盘点 · Windows x64 便携预览

这是 Rust/Tauri 重构分支的普通便携预览，不是历史 V90 资格包，不是正式 1.0，也不是安装程序。当前原生台账版本为 18。具体 Git 提交、源码树、锁文件以及每个文件的校验值见 MANIFEST.json 和 BUILD-RECEIPT.json。

## 使用

1. 完整解压 ZIP 到可写的本机独立目录，不要只复制 EXE。首次保持 portable-data/m0-catalog/ 为空。
2. 双击 lpm-desktop.exe。首页会出现，但不会自动创建台账、扫描、运行任何项目。用户明确创建或开始盘点后才建立本地项目库。
3. 正常随身模式下，台账是同包 portable-data/m0-catalog/catalog.sqlite3，WebView2 缓存是同包 portable-data/webview2/（运行后生成）。两者分开。完整退出后可备份整个台账目录；不要复制运行中的 SQLite 文件作为备份，不要使数据目录与其他项目混用。
4. lpm.exe 是同源码 CLI。需要时用终端明确指定本包数据目录，以 CLI 的 --help 为准；本票不改变 CLI 默认规则。
5. 如果缺少普通入口标志、指定台账目录缺失或已有台账不受支持，停止并提示，不应静默改用另一个空台账。
6. Windows x64 需要 Microsoft Edge WebView2 Evergreen Runtime 和 Windows UCRT/相应 VC++ 运行时。这个 ZIP 不安装或分发完整 Microsoft Runtime、Node、Rust 或开发工具。MSVC 构建静态链接锁定的 WebView2 loader；不携带 WebView2Loader.dll。已装运行时的机器可以离线使用本地核心；未装运行时的机器必须按微软官方方式先准备。未在干净 Win10/Win11 VM 或物理断网环境宣称验收。

官方资料：<https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution>；<https://learn.microsoft.com/en-us/microsoft-edge/webview2/how-to/static>。

## 从当前源码构建与打包

使用 Windows x64 MSVC Developer PowerShell、Python 3.11+、Rust MSVC stable、Node/npm；常规依赖按 Cargo.lock / ui/package-lock.json 预先缓存。Python writer 不联网安装依赖，仅 --locked --offline 和 npm offline。将 CARGO_HOME、CARGO_TARGET_DIR 设为已有可写目录，目标构建目录必须在源代码之外。需提供微软官方确切 SDK 归档作为本地核验材料（不安装、不执行）：

- <https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47>
- SHA256 56c9f26bdd07916a2d1949fb58a5c7e434dfa1173577dca879206050c4e718db
- 官方 x64 静态库与锁定的 webview2-com-sys 0.39.1 完整逐字核对，许可证/NOTICE 从官方包提取。

从干净精确 Git checkout：

~~~powershell
python packaging/package_portable.py build --output G:\Build\Pandian\fresh-build --sdk G:\Downloads\microsoft.web.webview2.1.0.3800.47.nupkg
python packaging/package_portable.py pack --build G:\Build\Pandian\fresh-build --output G:\Build\Pandian\zip-one
python packaging/package_portable.py pack --build G:\Build\Pandian\fresh-build --output G:\Build\Pandian\zip-two
~~~

输出必须是全新目录。构建同时生成 GUI 与 CLI 的同源码锁定 MSVC release preview（优化级 1、无 LTO/debug），正式 Tauri custom-protocol 将前端嵌入并不带开发配置父路径；Rust 及 MSVC C/C++ 独立路径重映射。实际 PE 架构、子系统、静态 loader、导入 DLL、锁值、前端 dist 与私有构建路径扫描均记录。构建后若 Tauri 重新写出与 Git HEAD 原字节完全相同的两个 schema，才恢复其 checkout 行尾形式；其它任何源码改动都拒绝打包。普通 ZIP writer 无安装、清空、迁移、旧制品复用或发布行为。MANIFEST.json 的 payload 列表不自引用，包含每个文件路径、长度、SHA-256 和规定的空目录。外部 .sha256 验证 ZIP 整体。两次同输入、同 Python/zlib 的成员排序/时间/权限/压缩参数固定，ZIP 应逐字一致；不声称重新编译二进制也逐字一致。构建收据是本地可复核来源证明，不是签名、远端构建认证或防任意本地恶意篡改。

源码原 PolyForm Noncommercial 1.0.0 与 legacy MIT、已有第三方通知保留，锁定依赖的真实 notice 附在 licenses/。缺失在官方源包中的少数许可证从固定 upstream blob 或标准 MPL 正文补齐，另附精确 MPL 覆盖源码 crate 文件。微软静态 loader 许可与 NOTICE 随包、Microsoft Runtime 本身不在 ZIP 内。有明确许可证的第三方组件仍受自己的条款约束。

下一票的 Setup.exe、安装升级/卸载，以及完整真实用户 C2 验收不在当前 writer 范围。