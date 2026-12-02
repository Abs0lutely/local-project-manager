# 项目交接

「盘点」用于统一查看散落在多个盘符的软件和开发项目。面向 Windows 11 的本地开发、测试、打包步骤见 [Windows 11 本地开发教程](docs/WINDOWS-11.md)。

## 当前进度

- [v0.1.0](https://github.com/Abs0lutely/local-project-manager/releases/tag/v0.1.0) 已发布 Windows x64 便携包，包含 `LocalProjectManager.exe` 和 `lpm.exe`。
- 迁移分支 `windows-11-handover` 从该版本的应用代码出发，整理了开发依赖、CI 安装过程、忽略规则和交接文档。
- Windows 构建验证覆盖两个盘符、图形界面的扫描和编辑、命令行与 SQLite 的读写，以及已打包程序的启动。 [v0.1.0 构建记录](https://github.com/Abs0lutely/local-project-manager/actions/runs/46842653693)

## 架构

| 路径 | 职责 |
| --- | --- |
| `local_project_manager/cli.py`、`__main__.py` | 解析和执行 CLI 命令，输出文本或 JSON。 |
| `local_project_manager/gui.py`、`desktop.pyw` | Tkinter 界面、目录扫描对话框、条目编辑和结果展示。扫描及 Git 状态读取在后台线程中运行，通过队列向界面返回结果。 |
| `local_project_manager/discovery.py` | 按扫描位置和深度识别 Git 仓库、项目清单和启动文件，返回候选项及读取错误。 |
| `local_project_manager/catalog.py` | SQLite 数据层。`entries` 记录条目元数据和隐藏状态，`roots` 记录扫描位置及深度。CLI 和 GUI 使用同一个数据目录。 |
| `local_project_manager/operations.py` | 用户触发的打开目录、进程启动和 Git 状态读取。 |
| `tests/`、`.github/workflows/build.yml` | 标准库 `unittest` 用例，以及 Windows 打包、冒烟测试和 GitHub Release 流程。 |

扫描先生成候选项，再由数据层按规范化路径写入台账。重复扫描保留已登记条目的标签、备注和启动设置。「移出台账」隐藏记录，因此后续扫描不会恢复它，手动登记同一路径可恢复。

## 已完成

- 保存多盘符扫描位置，设置深度，扫描并去重。支持手动登记、搜索、筛选、标签、收藏、备注和单条路径修正。
- 从条目打开目录、执行配置的启动命令和读取 Git 状态。台账可导出为 JSON。
- 提供可编辑安装、独立打包依赖清单，以及 Linux 和 Windows 的自动化验证。

## 未完成

- 在迁入的那台 Windows 11 电脑上，用实际盘符、便携应用和项目做一轮端到端验收。
- JSON 导入、批量路径迁移和扫描规则配置目前待实现。已有 SQLite 台账可以在程序退出后备份和复制。

## 已知限制

- 扫描依赖文件名和项目清单。项目中的嵌套仓库需要单独登记扫描位置。Windows 注册表中的应用以及特殊启动器可能需要手动添加。
- 台账用绝对路径标识条目，盘符变化后需修正条目和扫描位置。无法读取的目录会在扫描结果中列出。
- Git 状态依赖本机 Git，项目的自定义启动命令依赖本机实际安装的工具。Windows x64 是当前发布的便携包平台。
