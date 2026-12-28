# 盘点 · Windows x64 安装预览（仅全新安装）

这是 Rust/Tauri 重构分支的普通安装预览。它与同源码构建产出的便携 ZIP 使用逐字相同的 Windows x64 GUI、CLI 和嵌入前端，不是 V90 资格包。Setup.exe 是官方 NSIS 3.11 的 x86 Unicode 包装器，应用本体是 AMD64。提交、源码树、原生台账版本 18、工具链、每个安装文件和完整 Setup 哈希见 MANIFEST-INSTALLED.json 及 SETUP-RECEIPT.json。

## 安装及数据

1. 双击 Setup.exe，选择一个本机固定盘上的空新目录，例如 G:\Apps\Pandian。默认程序安装目录是当前用户 LocalAppData\Programs\Pandian。无需管理员权限。
2. 安装只复制普通程序文件，不启动软件，不注册卸载项、假卸载器或自动更新。此预览不支持升级、覆盖原安装或正式卸载流程；先不要用于替换稳定版。开始菜单注册与真正卸载将在后续可验证票实现。
3. 安装完成后，在选定程序目录双击 lpm-desktop.exe。正常安装入口标志会选择独立台账，默认 LocalAppData\Pandian\m0-catalog，WebView2 缓存 LocalAppData\Pandian\webview2。第一次打开不自动建库/扫描或启动其他程序；明确创建或开始盘点才建库。
4. 系统中已有目录、默认台账、既有已确认的自定义台账配置均保留；安装不会更改 catalog-location.json 或创建数据目录。已有自定义路径须是当前可访问、可写的真实普通目录，与程序目录不重叠；大小写不符、重复键、未知格式、缺失或无法核验时拒绝而不重指。安装器验证位置与基本目录访问，不把台账原生格式/迁移冒充已核，实际程序继续按原有规则验证。现票自动选择同盘独立数据目录尚未实现；不要把默认 C 盘台账等同于已有同盘配置。
5. 程序安装目录不得选择盘符根、系统目录、链接、非空目录或台账/缓存目录。无法核实就不写；静默测试/安装必须明确最后一个不加引号的有效 /D=绝对目录，若 NSIS 忽略该参数或请求值与实际值不一致则拒绝而非回退；推荐普通 GUI 安装。部分复制意外失败时保留原文件和当前输出，请选新的空目录，不能继续覆盖重试。
6. Windows x64 需要预装 Microsoft Edge WebView2 Evergreen Runtime、UCRT 和相应 VC++ 运行时。本包不下载、不安装、不分发完整系统运行时，不需 Node/Rust 工具链。实际在有运行时的 Windows 11 上验证；无干净 Win10/11 或物理断网结论。

## 构建同版两包

参照包装目录 README-PORTABLE.md，从干净精确 Git checkout 运行 portable writer 的 build，生成一个同源码 release receipt、GUI/CLI/notice staging；随后同一 build 路径打便携 ZIP 和 Setup.exe。禁止混用历史或其他提交的二进制。

Setup writer 需要官方 NSIS 3.11 ZIP，已锁定该版官方包：<https://sourceforge.net/projects/nsis/files/NSIS%203/3.11/nsis-3.11.zip/download>，SHA256 c7d27f780ddb6cffb4730138cd1591e841f4b7edb155856901cdf5f214394fa1。只解压并执行哈希核验后的官方 compiler，不安装、不改系统/用户环境变量设置或注册表；摊开其 COPYING 和 Modern UI 2 许可。

~~~powershell
python packaging/package_portable.py build --output G:\Build\Pandian\same-build --sdk G:\Downloads\microsoft.web.webview2.1.0.3800.47.nupkg
python packaging/package_portable.py pack --build G:\Build\Pandian\same-build --output G:\Build\Pandian\portable
python packaging/package_setup.py --build G:\Build\Pandian\same-build --nsis-archive G:\Downloads\nsis-3.11.zip --output G:\Build\Pandian\fresh-setup
~~~

所有输出目录必须全新。安装 payload 与便携 payload 的差异严格仅普通安装 marker、安装说明、NSIS 来源与许可证，另有非自引用的安装 manifest。安装 payload 不含 portable-data、真实台账、缓存、旧资格标志。Setup 文件有独立 SHA256；便携 ZIP 同输入复现规则不变。两者是内部候选工件，并非签名、公开 Release、正式升级或卸载承诺。