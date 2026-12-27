# R8：已安装软件的只读注册证据候选

新增 Rust `lpm_os_win::read_installed_software_candidates()`，直接调用现有 `read_uninstall_registry()` 的本机只读四个 HKCU/HKLM × WOW32/64 Uninstall 注册表视图。现有 source/decoder/Win32 读取权限与六字段固定 allowlist 均未改变。纯函数 `project_installed_software_candidates(UninstallInventory)` 对其 typed 数据投影，可用于合成测试。不读取卸载命令、启动命令、任意其他注册值、文件内容或安装目录，不访问远程位置，不写注册表/台账、不启动程序。不接 GUI/RPC/CLI 或自动入库。

每个候选保原 `UninstallRecord` 的 hive/view、DisplayName、Publisher、DisplayVersion、InstallLocation、SystemComponent、WindowsInstaller。报告位置 `observation_ordinal` 仅本报告的一基序号，不能跨次作为项目 ID。旧源不保具体子键身份，故报告明确 `KeyIdentityUnavailable`，保每条观察（包括所有字段完全相同的记录），**不**凭同名、同目录、同版本、同字段或不同视图自动合并。不将候选条数当成独立安装产品数。

`ComponentHint` 只反映 SystemComponent 真/显式假/未知；真仅注册声明为系统组件，假/未知不是独立产品判据。WindowsInstaller 是原 MSI 标志，不表示补丁。旧源未读取专用补丁/父组件标志，`PatchHint::NotDetermined` 始终保未知；不凭 KB、Update、产品名称等词猜测关系。InstallLocation 保源文本及 DeclaredUnverified / MissingOrUnreadable，不展开环境变量、不认定仍存在或为主入口。所有 `independent_product_verified=false`；归属、入口、版本去重/依赖与最终分类待其他证据。

`SourceCoverage` 区分四视图无已报告问题、仅明确缺视图、其他局部读取/枚举/字段问题（Partial）；原 RegistryIssue hive/view/phase/status 逐项保留，不能把 partial 空记录称为没有安装软件。无观察也可能有无有效 DisplayName 的项或未覆盖安装方式，不表示全电脑已判定。非 Windows 的真实调用返回 UnsupportedPlatform，不伪造空成功。实际 Linux 来源解码与候选投影 fake 测试、Windows GNU 相关 crate check 可验证合同；真实 Windows 注册表和正式产品识别/合并仍待验。
