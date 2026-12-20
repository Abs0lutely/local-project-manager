# D09 用途与入口验证

Windows 11 25H2，`dev/windows11-acceptance`，基线 `6e08533`。D09 已通过简审。

## 行为

- 「更新用途索引」读取各版本的本机 README 和 EXE 产品信息。项目库与 `list --library --json` 共用查询。搜索返回命中片段、证据类别和来源路径或原记录编号，支持常用用途词的中英文别名与少量常见问法。已有 `list --grouped --json` 保留数组和原编号。
- 详情分别显示本机说明、个人备注和用户确认。缺少本机说明与用户确认时显示「用途未知」。个人确认以原记录编号保存在现有用途表中，查询会带出组内原记录的确认，更新索引和清除确认各自只修改相应来源。已有备注仍独立保存。
- 查看说明、打开位置、启动和维护分别提供入口。普通窗口可拆开查看各入口的程序、参数和工作目录。工作入口未指定目录时沿用当前首选位置，手动指定的目录继续优先。旧编号的自定义命令按该记录的原目录运行。Tauri 候选提供只读的命中来源和详情。
- 旧编号命令、扫描得到的入口和工作入口在启动前执行身份复核。工作入口和旧命令会再次核对解析到的实际程序路径。即使另一条记录使用相对路径指向待复核的迁移快捷方式，也会被拦下。

## T07 实测

| 场景 | 观察结果 |
| --- | --- |
| 普通 Windows 窗口和 CLI | 独立 Edge 窗口禁用代理并拒绝外部名称解析，保留本机回环访问。测试外部页面返回 `ERR_NAME_NOT_RESOLVED`。输入“我之前用来分离人声和伴奏的软件”，普通窗口及两种 CLI 查询均命中原编号 #1。片段来自样本 README 后段的 `source separation`。 |
| 来源与未知 | 在窗口打开说明并读取首选位置的 README。保存用途确认后可按确认文本检索，撤回后该文本不再命中。个人备注命中标注为个人备注。无用途依据的样本显示「用途未知」。 |
| 位置与显式启动 | 两版样本切换首选位置后，Explorer 打开选中的样本目录。到此时三个执行标记均未生成。两个命名入口都收到 `["带 空格", "", "--literal=a=b"]`。最后一次窗口报告的 `default.json` 与 `fixed.json` 都记录了发行甲，无法单独验证固定目录优先。后续对照夹具让固定目录与切换后的首选位置分开。旧 CLI `run 1 --wait` 仍以原记录目录传入相同参数。 |
| 待复核快捷方式 | Windows 真正的 `.lnk` 迁移后保持待复核，更新目标后经确认复扫才解除。另用未解析的 `.lnk` 验证旧编号、自定义命令和工作入口均无法通过相对程序路径绕过该限制。 |
| Tauri 候选 | 依赖缓存离线构建成功。实际窗口就绪后，对 WebView2 开启离线模拟并核实 `navigator.onLine === false`。输入相同用途后仍显示 README 命中片段、来源和原编号 #1。 |

定向回归 `tests.test_daily tests.test_gui tests.test_maintenance` 共 36 项，35 项通过，1 项因本机创建符号链接所需权限跳过。最后补跑用途确认与两项快捷方式回归，3 项通过。用途回归包含重新索引、确认记录进入备份并从只读副本读取，以及模拟 EXE 产品信息检索。

D10 接续时补跑了不同目录对照。切换首选位置后，默认入口记录为发行甲，固定目录入口记录为发行乙，两个入口收到相同的三个原始参数。此前同目录实测的限制仍见上表。 [补测报告](../build/d10/d09-distinct-cwd/d09-window.json)

复现脚本和 Windows 本机产物位于以下位置。脚本使用新建的样本目录，自定义入口只运行记录参数和当前目录的临时 Python 脚本。

~~~powershell
$env:PYTHONPATH = (Get-Location).Path
$env:PYTHONUTF8 = '1'
$fixture = Join-Path 'build/d09' ('t07-' + [guid]::NewGuid().ToString('N'))
.venvScriptspython.exe prototype/desktop/d09_fixture.py $fixture
node prototype/desktop/d09_acceptance.mjs $fixture
.prototypedesktopun.ps1 -BuildOnly -Offline
node prototype/desktop/d09_acceptance.mjs $fixture native
~~~

- [普通窗口报告](../build/d09/t07/d09-window.json) · [命中片段与来源](../build/d09/t07/d09-purpose.png) · [位置与工作入口](../build/d09/t07/d09-entries.png)
- [Tauri 离线报告](../build/d09/t07/d09-native.json) · [Tauri 实际窗口](../build/d09/t07/d09-native.png)

## 后续验证

整机断网的冷启动、真实台账上的用途覆盖、真实第三方软件启动以及候选发布包仍待验证。EXE 产品信息的检索使用模拟输入。本轮只使用隔离台账和临时文件，开发包与正式台账未改动，H01、H02 仍冻结。D08 跨重启草稿、完整发现历史和真实大库分页性能继续保留为待验项。
