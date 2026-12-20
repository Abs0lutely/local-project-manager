# D12 Windows 候选文件验收

本地候选为 `0.4.0rc1`，基线为 `6e085334c4cef3911ab8d9c4a76377a2e0cf3742`，工作区为 `dev/windows11-acceptance`。Windows 11 25H2 x64，Python 3.10.10，PyInstaller 6.22.3，Node 22.20.0。构建脚本冻结选定的运行源码、三个桌面资源、依赖清单和发行说明。两个 EXE 及四个支持文件来自同一快照。压缩包为 15,986,536 字节。 [RC1 ZIP](../build/d12/verified-rc1/LocalProjectManager-windows-x64.zip) · [构建输入](../build/d12/verified-rc1/payload/build-info.json) · [实测结果](../build/d12/verified-rc1/smoke.json)

## T12 本机验收

下列操作使用同一 ZIP 解压后的程序，目录名为 `中文 验收 程序`。新版和 v0.3.0 使用独立台账目录。

| 范围 | 状态 | 观察结果 |
| --- | --- | --- |
| 版本和资源 | 通过 | 两个入口均为 `0.4.0rc1`。GUI 实际读取了包内 HTML、CSS 和 JavaScript，内容摘要与构建输入一致。原生窗口可见，独立 Chromium 渲染探针连到该包启动的本机服务。 |
| T02 发现与登记 | 通过 | 空目录的预览没有创建台账。登记后，旧列表与项目库查询保留相同编号，无修改复扫给出空变更。 |
| T03 旧账整理 | 通过 | 包内桌面预览旧式独立登记的内部工具，确认归组及撤销。原编号和备注保留。 |
| T06 项目库 | 通过 | 真实包页面呈现列表，按用途过滤后能从结果进入详情。跨页选择、分屏与 Tauri 的详细证据归档于 D11。 |
| T07 用途和入口 | 通过 | 浏览器阻断外部 DNS 时可用本机用途搜索和打开详情。显式启动无害入口，工作目录、带空格参数、空参数和等号参数均保持。整机断网冷启动待验。 |
| T08 清理影响 | 通过 | CLI 与桌面可打开清理预览，确认“实际可释放空间”为未知。D11 另存 Git 状态、共享和真实 NTFS 权限证据。 |
| T09 升级、迁移及回退 | 通过 | 用保留的 v0.3.0 实际 EXE 生成旧备份。RC1 恢复和迁移后编号、备注、收藏和标签保留，过期恢复确认被拒绝。用旧 EXE 与升级前备份在另一隔离目录还原，旧列表逐项一致。 |
| T10 取消与退出 | 通过 | 包内桌面取消 5,000 条目目录的扫描，再在下一次扫描启动后关闭可见窗口。所属进程与监听结存均为 0。物理磁盘读取量待验。 |
| 普通和扩展长路径 | 通过 | 首个本地包对普通路径漏读 1 个项目并报告覆盖失败，显式扩展路径找到项目。修复后两种写法各找到 1 个项目且覆盖错误为 0。普通路径登记、详情可用性及空间统计通过。系统 Shell 和第三方程序对长路径的支持仍待验。 |
| 安装器升级和卸载 | 不适用 | 此次产物为便携 ZIP。 |
| GitHub Actions 发行文件 | 未运行 | 工作流在本地核对，托管 Windows/Ubuntu 执行、产物下载及发布后核对留待云端验收。 |

长路径修复在文件系统读取处使用 Windows 扩展路径，观察结果和存量台账继续使用原路径表示。扫描、静态说明读取、路径可用性及清理统计共用该转换。保留重解析点跳过与明确失败范围。

源代码全量回归 **109 项，107 项通过，2 项因 Windows 符号链接权限跳过**。开发组与 H01/H02 回归的两种布局通过。H03、H04 在本轮首次执行，两种布局均符合冻结标注。发布条件测试覆盖试验版与正式标签分离、构建运行来源、ZIP 摘要及桌面证据。实际本地 ZIP 也被发布校验拒绝。 [全量日志](../build/d12/final-unittest.log) · [留出普通布局](../build/d12/holdout-plain.json) · [留出嵌套布局](../build/d12/holdout-nested.json)

冻结源码复扫 D11 的选定真实整合包目录。深度 2 读到 115 个目录、9 个主项和 1 个子项，181 处超深度边界、23 处主动排除，读取错误为 0。报告只存聚合统计。 [真实范围摘要](../build/d12/real-preview.json)

按 D11 的同规模口径在本机测量三轮。首次预览中位 1,381.92 ms，无修改复扫中位 1,392.72 ms。每轮实际读取 49 个目录并识别 24 个项目，取消后的追加枚举均为 0。两轮阶段对照均保留系统文件缓存。 [性能原值](../build/d12/performance.json)

## 复审后的隔离重建与补验

从 `6e08533` 的独立检出叠加拟交付文件，清单包含 32 个已跟踪路径和 68 个新增路径。保留的新文件包括工作流、打包与验收脚本、识别模块、标注样本和原型资源。原 v0.3.0 解压目录的 4 个文件、用户台账、构建缓存和私人数据均未进入快照。普通 CI 构建命令按预期拒绝未提交的候选源码。本地用 `--local-worktree` 构建，待提交后的 CI 构建路径仍需托管运行验证。 [候选输入清单](../build/d12/clean-rehearsal/inputs.json)

隔离环境为 Windows 11 x64、Python 3.12.10、Node 22.20.0 和 PyInstaller 6.22.3。七个固定依赖安装和依赖检查通过。重建包为 20,449,761 字节，29 个打包输入的内容摘要均与原 RC1 一致。两份 ZIP 使用不同版本的 Python，分别保留。原 RC1 的内容摘要复核一致。 [重建 ZIP](../build/d12/clean-rehearsal/src/build/windows/LocalProjectManager-windows-x64.zip) · [构建输入](../build/d12/clean-rehearsal/src/build/windows/payload/build-info.json)

- Python 3.12.10 全量回归 109 项，107 项通过，2 项因本机 Windows 符号链接权限跳过。开发组及 H01/H02 候选回归各通过普通、嵌套两种布局。沿用 H03/H04 已冻结的首次通过记录。 [回归日志](../build/d12/clean-rehearsal/unittest.log)
- 同一份候选 ZIP 分别用 v0.3.0 固定源码与保留的旧版 EXE 验收。两次都通过旧库副本直接打开、备份恢复、迁移和旧版回退，原编号与用户资料保留，旧台账及升级前备份内容不变。普通与扩展长路径各找到 1 个项目，覆盖错误为 0。真实窗口关闭后，所属进程与监听均为 0，原端口返回拒绝连接。 [固定源码验收](../build/d12/clean-rehearsal/smoke-source.json) · [旧版 EXE 验收](../build/d12/clean-rehearsal/smoke-executable.json)
- 首次端口补验在已关闭的 Windows 回环端口上用 1 秒超时，探测先超时。用独立测试端口复现约 2 秒才返回 `WSAECONNREFUSED`，随后将超时放至 5 秒。验收继续要求收到明确拒绝，超时仍不能通过。
- 托管 Windows 首轮包内测试出现关窗超时。窗口探针按盘点窗口标题筛选。桌面启动器跟踪本次专用浏览器的盘点窗口，即使 Chromium 主进程暂时留在后台，关闭该窗口也会收尾。新增回归覆盖浏览器进程仍活着的情况。
- 本机已解析和检查两份工作流的触发方式、构建顺序及产物选取。托管 Ubuntu 和 Windows 实际作业均未运行。本机未启动 WSL 或 Docker。整机断网冷启动、物理磁盘 I/O、真实大盘性能边界和跨环境长路径行为仍待验证。

## 构建与发布流程

- `Verify and package` 对 PR、`main`、版本标签及手动运行执行测试和构建。Ubuntu 跑全量回归与开发组普通布局。Windows 在独立虚拟环境安装固定的打包依赖，避免托管镜像自带的 `pipx` 与 `packaging` 版本冲突。随后跑开发组和候选回归组的两种布局，并实际打开候选 ZIP 的 GUI、调用 CLI、取消扫描和关窗。关窗后通过 TCP 连接原本机端口确认服务已停止，同时核对进程树与监听。
- Windows CI 无需历史发布目录。用固定的 v0.3.0 源码 `6e08533` 创建真实旧格式台账及备份，验证同一 ZIP 直接读取旧库副本、恢复、迁移，以及由旧版恢复升级前备份。记录 `legacy_driver: source`。使用旧版发布 EXE 验收时记录 `legacy_driver: executable`。
- `Promote verified Windows package` 为独立手动流程，默认 `verify`。它校验已有标签对应的提交、同仓库 `main` 的成功运行和对应运行尝试产物。PR 和标签自己的构建可供测试。发布候选必须来自与标签解引用后完全相同的 `main` 提交。发布环节再次检查同一下载包的摘要、版本、升级回退和桌面退出证据。
- 选择 `prerelease` 使用 `vX.Y.Z-rc.N` 标签并生成草稿预发布。选择 `stable` 使用 `vX.Y.Z` 标签，并明确确认该产物完成 Q116 验收。两种发布通道使用各自的 GitHub 环境。

官方接口与触发规则见 [手动运行工作流](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow)、[工作流运行信息](https://docs.github.com/en/rest/actions/workflow-runs)与[下载指定运行的构建产物](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts)。

### 获准后的最小云端验证

1. 按补验输入清单准备提交。检查 PR 的 Ubuntu 和 Windows 作业均成功，核对构建日志和 `smoke.json`，普通验证无需创建标签。托管 Windows 镜像提供 Edge 与 Chrome，浏览器实际可用性和窗口会话以托管构建结果为准。 [托管 Windows 镜像](https://github.com/actions/runner-images/blob/main/images/windows/Windows2025-Readme.md)
2. 从待验运行下载该次尝试的 `windows-x64-<attempt>`。记录运行 ID、提交、尝试编号和 ZIP 摘要，核对 `build-info.json` 与 `smoke.json` 对应同一包。把这份 ZIP 解压并用保留的 v0.3.0 EXE 和隔离台账再跑一次 T12。使用下方 `--legacy` 命令，将归档路径换为下载的 ZIP。
3. 若后续获准合入 `main`，从合入后的成功运行下载实际待发行产物，在它上面完成 Q116。已有相应标签时可单独运行 `verify`。由 RC 转正式时核对包内版本，正式版的实际 ZIP 需重新验收。草稿或正式发布另行授权。

## 本地复现

以下输出目录应使用新的路径。旧包只提供 v0.3.0 旧库和回退验收。

~~~powershell
.\.venv\Scripts\python.exe scripts/build_windows.py build/d12/recheck --local-worktree
.\.venv\Scripts\python.exe -m scripts.smoke_windows build/d12/recheck/LocalProjectManager-windows-x64.zip 'build/d12/复查 台账' --legacy LocalProjectManager-windows-x64
~~~

**发布判定为继续测试。** 云端同一产物、整机断网冷启动、物理 I/O 及真实大盘的性能边界仍待验证。升级与回退流程见 [发行说明](RELEASE-NOTES.md)。
