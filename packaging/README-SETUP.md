# 盘点 · Windows x64 安装预览

这是 Rust/Tauri 重构分支的普通安装预览。它与同源码构建产出的便携 ZIP 使用逐字相同的 Windows x64 GUI、CLI 和嵌入前端，不是 V90 资格包。Setup.exe 是官方 NSIS 3.11 的 x86 Unicode 包装器，应用本体是 AMD64。提交、源码树、原生台账版本 18、工具链、每个安装文件和完整 Setup 哈希见 MANIFEST-INSTALLED.json 及 SETUP-RECEIPT.json。

## 全新安装及数据

1. 双击 Setup.exe，选择一个本机固定盘上的空新目录，例如 G:\Apps\Pandian。默认程序安装目录是当前用户 LocalAppData\Programs\Pandian。无需管理员权限。
2. 完成程序复制及必要的数据位置登记后，安装器创建当前用户的“盘点（Abs0lutely） / 盘点”开始菜单快捷方式，生成本次安装根的 Uninstall.exe，并在 Windows 当前用户应用列表登记真实卸载入口。正常卸载时先退出同一安装位置运行的盘点窗口和 CLI，再从 Windows 应用列表选卸载或双击该 Uninstall.exe；确认页明确保留数据。仅移除本版实际安装文件、属于本版的快捷方式/登记和空程序目录，未知额外文件、全部台账、配置、缓存、日志默认保留。若文件被占用或归属核对失败，提示未完成；不会结束用户程序、递归删除程序根或清理数据。不覆盖既有登记或开始菜单项。
   若此次确实自动创建了不同盘上的专用台账目录与位置登记，且二者当前物理身份、配置内容、原生台账格式及版本均可核实，可在真实卸载页面明确勾选“同时清除此安装创建的数据位置的当前台账及绑定”，再确认不可恢复的实际路径。默认不勾、取消或静默卸载均保留数据。归属证据证明安装创建的位置与绑定，不证明后来替换的每个数据库的历史来源。仅清除该位置当前核实的 catalog.sqlite3 与它明确的 WAL/SHM/journal 文件及本次匹配绑定；其他文件、项目、备份、报告、共享缓存和日志仍保留。旧自定义、环境变量、默认 C 位置（本安装器未创建）、便携或无法确实归属的目录不提供清除。确认后先锁定源文件，按原句柄复制为独立临时副本，通过本版可验证 CLI 只读 health 核对，匹配当前版本才清除；孤立或无法确认格式的伴随文件会导致全部保留；正常 checkpoint 截断为零字节、且有可核实 SHM 的 WAL 仍须经副本验证；核对或清除失败不报成功，程序/登记仍可重试。
3. 安装完成后，在程序目录双击 lpm-desktop.exe。若没有已指定或旧有台账、且默认台账位置不存在或是可核对的空普通目录，选用不同物理盘安装时，安装器自动建立旁边新目录（如 G:\Apps\Pandian-data\m0-catalog），并登记为当前用户的数据位置；同盘默认安装仍使用 LocalAppData\Pandian\m0-catalog。WebView2 缓存始终与台账分开，使用 LocalAppData\Pandian\webview2。首次打开不会自动初始化/扫描，用户明确点击“开始盘点”相关初始化操作才创建台账。
4. 现有 LPM_DATA_DIR、自定义台账和有原台账的默认位置保持不变，不搬迁旧数据。即使旧自定义目录为空，也保留已选位置；默认空目录不删除。旧位置不明、不可访问或含未识别内容时拒绝自动定位。拟建的同盘旁边目录若已存在（即使为空）请改选安装目录，不自动借用。数据位置只在程序文件复制成功后以本机配置目录内的完整 UTF-8 临时文件进行不覆盖原子登记，失败明确提示安装未完成，不静默回到 C 盘。可能保留本次复制的程序与新空目录，请核对后选择其他空安装位置；不会删除用户既有内容。程序和数据、缓存目录必须互不重叠。
5. 程序安装目录不得选择盘符根、系统目录、链接、非空目录或台账/缓存目录。无法核实就不写；静默测试/安装必须明确最后一个不加引号的有效 /D=绝对目录，若 NSIS 忽略该参数或请求值与实际值不一致则拒绝而非回退；推荐普通 GUI 安装。部分复制意外失败时保留原文件和当前输出，请选新的空目录，不能继续覆盖重试。
6. Windows x64 需要预装 Microsoft Edge WebView2 Evergreen Runtime、UCRT 和相应 VC++ 运行时。本包不下载、不安装、不分发完整系统运行时，不需 Node/Rust 工具链。实际在有运行时的 Windows 11 上验证；无干净 Win10/11 或物理断网结论。

## 重新安装同一构建

关闭当前安装的盘点窗口和 CLI，双击原 Setup.exe。若当前用户的安装登记、快捷方式、安装标志和程序文件均可核实，且完整提交、源码树、安装清单和文件哈希与本 Setup 一致，安装器直接显示原程序和台账位置。确认后才开始，取消即退出。显示版本号不能用来判定同一构建。

重装先在原盘暂存和核对整套程序文件，再替换字节相同的已知文件。若某个替换失败，之前已替换的文件仍属于原构建，关掉占用程序后可重试。保留原卸载器、快捷方式、登记、额外文件及既有台账绑定。始终不启动程序、不迁移、不新建台账或台账备份。原数据位置不可用时停止。同构建重装不修复缺失或被修改的程序文件。

## 从已验前代升级

安装或升级时，Windows 登记的预计大小按本版清单中的文件、清单本身与实际生成的 Uninstall.exe 合计，向上取整至 KiB。台账、缓存、备份和自行放入的文件均不计入。

仅支持已核准的 4c22459af1d7 普通安装（0.1.0-m1.2）升级到 0.1.0-m1.3。关闭盘点和 CLI，打开新版 Setup，核对程序和台账位置。取消会退出。确认后旧 CLI 在原 schema 18 台账的 restore-points 内创建受管快照，新 CLI 核验三表记录、SHA-256、SQLite 完整性、稳定 ID、人工类别和备注。空目录、旧 schema 或备份核验失败时不替换程序。失败时可能保留不完整的备份输出。

安装器只更新变化的程序文件、卸载器、登记版本及预计大小。替换失败时尝试恢复原程序，保留台账备份；恢复不完整时按提示保留恢复目录。请勿在更新中断电。完成后用原快捷方式打开。Setup 不迁移数据库，旧 v17 台账的启动确认和迁移备份仍由应用处理。

## 构建同版两包

参照包装目录 README-PORTABLE.md，从干净精确 Git checkout 运行 portable writer 的 build，生成一个同源码 release receipt、GUI/CLI/notice staging；随后同一 build 路径打便携 ZIP 和 Setup.exe。禁止混用历史或其他提交的二进制。

Setup writer 需要官方 NSIS 3.11 ZIP，已锁定该版官方包：<https://sourceforge.net/projects/nsis/files/NSIS%203/3.11/nsis-3.11.zip/download>，SHA256 c7d27f780ddb6cffb4730138cd1591e841f4b7edb155856901cdf5f214394fa1。只解压并执行哈希核验后的官方 compiler，不安装、不改系统/用户环境变量设置或注册表；摊开其 COPYING 和 Modern UI 2 许可。

~~~powershell
python packaging/package_portable.py build --output G:\Build\Pandian\same-build --sdk G:\Downloads\microsoft.web.webview2.1.0.3800.47.nupkg
python packaging/package_portable.py pack --build G:\Build\Pandian\same-build --output G:\Build\Pandian\portable
# 使用已验前代构建收据和原始清单。不要从待升级的用户机器提取信任值。
$old = Get-Content -Raw G:\Build\S11c2\SETUP-RECEIPT.json | ConvertFrom-Json
python packaging/package_setup.py --previous-manifest G:\Build\S11c2\MANIFEST-INSTALLED.json --previous-manifest-sha256 $old.installed_manifest_sha256 --build G:\Build\Pandian\same-build --nsis-archive G:\Downloads\nsis-3.11.zip --output G:\Build\Pandian\setup
~~~

所有输出目录必须全新。安装 payload 与便携 payload 的差异严格仅普通安装 marker、安装说明、NSIS 来源与许可证，另有非自引用的安装 manifest。安装 payload 不含 portable-data、真实台账、缓存、旧资格标志。Setup 文件有独立 SHA256；真实 Uninstall.exe 由本版 NSIS WriteUninstaller 安装时生成，收据记录生成来源和明确删除清单，安装 manifest 不包含伪造的自引用卸载器哈希。便携 ZIP 同输入复现规则不变，且不含安装登记或卸载器。两者是内部候选工件，无签名或公开 Release；基本卸载默认保留数据；可选清除仅适用于本次确实自动创建且可核实的台账和绑定，不是全量清理。
