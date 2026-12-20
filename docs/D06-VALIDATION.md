# D06 独立桌面原型验证

原型在 Windows 11 25H2（26200.9974，x64）实测通过用途搜索、详情、扫描与空间预览、取消及窗口关闭。机器为 Ryzen 9 7940HX，使用同一块 E 盘。Rust 1.100.1、Tauri 2.13.1、TypeScript 5.9.3、Python 3.10.10，机器上安装了 WebView2 159.0.4402.55。已通过复审，Tauri 保持候选。首次使用新配置与复用配置的统一对照、真实冷启动、安装体积、缺少 WebView2，以及物理 I/O 仍待验证。

## 运行方式

在仓库根目录运行以下命令。首次构建需要 Rust MSVC 工具链、Windows SDK、Node.js、项目 Python 虚拟环境和 WebView2 Runtime。依赖缓存和样本均写到 `build/d06`。

~~~powershell
.\prototype\desktop\run.ps1
~~~

缓存齐全时可用 `-Offline` 离线构建，已有可执行文件时用 `-NoBuild`。每次打开生成独立样本台账及 WebView 用户目录。窗口内只提供只读查询和预览。现有 `lpm gui` 与 CLI 入口继续可用。

Rust 通过标准输入输出管道向会话自己的 Python 进程发请求。用途、详情、目录识别及空间计算使用现有核心。预览编号关联同一任务，取消触发核心的目录检查点。关闭窗口时终止核心进程组，应用退出时回收私有 WebView 进程组。独立运行的外部进程保留。实现采用 Windows Job Object 和 Tauri 窗口事件。[Microsoft Job Objects](https://learn.microsoft.com/windows/win32/procthread/job-objects) · [Tauri 窗口事件](https://v2.tauri.app/reference/javascript/api/namespacewindow/)

## T10 实机结果

| 项目 | 实测 |
| --- | --- |
| 旧库读取 | 用 `6e08533` 的 Python 源码生成隔离旧库，用「压字幕」找到「字幕工作室」，读出 README 用途及原有手工备注。预览前后台账文件一致。 |
| 独立窗口与离线 | 启动时测试进程的外网解析受限。窗口加载后，WebView 离线模式下仍可搜索、打开详情并完成预览。进程树中使用 `msedgewebview2.exe`，常规窗口启动无 TCP 监听。测试调试端口仅绑定本地回环，关窗后关闭。 |
| 缩放及半屏 | Windows 实际窗口 DPI 为 144（150%），移到屏幕右半区后窗口为 853 × 1067 像素。WebView 以 540 CSS 像素、1.5 像素比验证，无横向溢出，搜索仍可操作。 |
| 预览与取消 | 含 12,000 个临时文件的样本扫描得到 2 个主项，完成的空间预览为 95 字节、0 处读取错误。扫描取消后界面在 73 ms 内显示已取消，随后可发起下一次预览。计时含自动化轮询。 |
| 任务中退出 | 发出原生关闭消息时，扫描和临时空间统计分别已到达 833、993 个检查点。对应进程树在 300 ms、317 ms 后确认退出，监听在 435 ms、442 ms 内确认关闭。关窗后没有后续读取检查点，独立 Python 测试进程仍在运行。 |
| 反复开关 | 最终版三次带调试校验的开关中，进程树在 318、300、317 ms 后确认退出。另一次普通无调试启动，退出用时 320 ms，监听列表为空。 |

第一轮曾出现一次在 10 秒后才完成进程与监听的综合确认。最终版把私有 WebView 也纳入窗口会话的 Job Object，并独立计量进程退出及监听确认。任务中关窗的相对时刻由可控检查点确定。读盘停止的证据来自核心进程退出和检查点停止，物理磁盘 I/O 尚未用 ETW 验证。

本机截图和报告存于 `build/d06/evidence`。 [150% 半屏截图](../build/d06/evidence/split-150-percent.png) · [原型窗口](../build/d06/evidence/native-window.png) · [旧窗口](../build/d06/evidence/old-window.png) · [原型结果](../build/d06/evidence/report-new.json) · [旧窗口结果](../build/d06/evidence/report-old.json) · [普通启动结果](../build/d06/evidence/report-normal.json) · [进程检查点](../build/d06/evidence/task-trace.jsonl)

`run.ps1 -BuildOnly -Offline` 通过。旧 GUI 和大目录取消的 9 项定向回归通过，TypeScript、JavaScript 及 Rust 格式检查通过。

## 旧窗口与原型对照

| 指标 | 现有 Python + Edge 窗口 | Rust + Tauri + TypeScript 原型 |
| --- | --- | --- |
| 首次可搜索 | 1,778 / 1,722 / 1,745 ms，中位数 1,745 ms | 592 / 482 / 479 ms，中位数 482 ms |
| 可搜索后进程树工作集 | 881 / 880 / 907 MiB，中位数 881 MiB | 402 / 426 / 427 MiB，中位数 426 MiB |
| 运行时与监听 | Python 核心和 Edge，兼容 Chrome，使用回环服务 | Python 核心和 WebView2 Runtime，正常运行经管道通信 |
| 实测文件体积 | 旧便携目录共 16,298,567 字节，含桌面、CLI、说明及许可证 | 调试桌面 EXE 为 11,288,576 字节，另依赖现有 Python 和 WebView2。独立安装包体积待测 |
| 维护 | 一套 Python 逻辑和浏览器界面，实例生命周期受外部浏览器影响 | 复用 Python 逻辑，新增 Rust、TypeScript、Windows Job 对象、WebView2 兼容和运行时打包测试 |

计时从发起进程到真实窗口显示台账且能搜索。旧版每次使用新浏览器配置，原型第一次用新 WebView 配置，随后两次复用配置。两个样本都使用同一份旧库和模拟资料，所有计时包含自动化观察开销。机器未重启，操作系统文件缓存处于自然使用状态。工作集为就绪附近采样的进程树合计，包含可能重复计入的共享页。

本轮结论是继续以 Tauri 为 Windows 桌面候选，业务逻辑继续使用 Python。备用入口为现有 Edge 或 Chrome 独立窗口。机器上已有 WebView2，首次安装缺少运行时、真实冷机启动、正式台账、大数据量性能和发行包均留待后续验证。桌面切换需要候选包和旧库兼容验收。D07 的遍历对照单独进行。
