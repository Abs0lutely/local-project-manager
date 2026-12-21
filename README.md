# 盘点 · Local Project Manager

> **社区预览分支（源码，非发行版）**：这里包含独立桌面候选、安装构建源码和脱敏验收资料，尚未完成正式发布验收。GitHub Releases 当前公开的 v0.4.0 RC1 是旧浏览器窗口版，并不包含这份候选的桌面安装版。从源码开始请看下文，实验和需求入口见[社区协作索引](docs/COMMUNITY-PREVIEW.md)。这份源码快照在 Windows 回归仍有未通过用例，不是可直接正式使用的构建。

把散落在 Windows 不同盘符的软件、Git 仓库和开发项目收进一份本地台账。桌面界面和 CLI 共用同一个 SQLite 数据库。

## Windows 快速开始

本地桌面修订版可运行 `LocalProjectManager-Setup.exe` 安装，或解压同版 ZIP。请保留同目录的 `LpmWindow.exe`，由主程序启动独立窗口。卸载默认保留台账。公开 RC1 仅提供浏览器窗口版 ZIP。

1. 在 [GitHub Releases](https://github.com/Abs0lutely/local-project-manager/releases) 下载 Windows x64 压缩包并解压。
2. 双击 **LocalProjectManager.exe**，点击「扫描位置」。可以添加指定目录，也可以一次加入本机盘符，每个位置可单独设置扫描深度。
3. 点击「扫描全部」，进入发现中心。先按名称、路径、类型、盘符或核对状态缩小范围，可一次勾选筛选内跨页的推荐结果。点候选名查看完整路径与识别依据，核对所选范围后再登记。返回项目库后可按分类、搜索框和盘符筛选。
4. 同目录下的 **lpm.exe** 是命令行入口。在 PowerShell 里可以用 **.\lpm.exe --help**。

扫描结合磁盘、Windows 安装记录和快捷方式，按软件、项目或整合包显示候选。可展开组内的安装位置、入口、子项目和识别依据。依赖、插件和虚拟环境会尽量归到所属条目，当前 PATH 使用的已识别副本有单独标注。深度为 0 时只检查所选目录这一层。用途或归属不明确的候选默认留待确认。

已有台账可用「整理旧台账」预览归组、合并位置及移出建议。确认后可以撤销最近一次整理，也可在「恢复移出记录」恢复单条记录。整合包默认折叠，子项目可搜索和置顶。

日常可以只扫软件、源码，或归档与模型资源。确认扫描后，下次在相同范围和目标下复扫，会显示新发现、程序或入口变更、可能移动、失效路径和离线盘。整合包的各个安装位置可以设置首选或备用。ZIP、7z 等归档只读取文件名和路径。

「更新用途索引」读取台账内的本机 README 和 Windows EXE 产品信息，可搜索「压字幕」「音频分离」等用途。条目详情可以查看资料来源、Git 分支和最近提交，也能为一个项目保存多个命名的工作入口。

同一路径会去重，重复扫描保留标签、备注、收藏和启动设置。移动文件夹或更改盘符后，可在「编辑」里修正路径。「查看用途」读取本机 README 和 Windows EXE 的产品信息。「待清理」是一个可筛选的标记，「移出台账」只操作数据库。

## CLI 示例

在解压目录启动 PowerShell。源码安装后也可以直接使用 **lpm**。

~~~
.\lpm.exe roots add 'D:\软件' --depth 4
.\lpm.exe roots add 'E:\开源项目'
.\lpm.exe scan
.\lpm.exe list --location E: --kind git
.\lpm.exe list '博客' --favorites
.\lpm.exe list --missing
.\lpm.exe show 3
.\lpm.exe status 3
.\lpm.exe open 3
.\lpm.exe edit 3 --tags '工作,前端' --favorite
.\lpm.exe edit 3 --path 'F:\开源项目\my-app'
.\lpm.exe run 3
.\lpm.exe list --json
~~~

为项目配置启动命令的例子。

~~~
.\lpm.exe edit 3 --program cmd.exe --arg=/c --arg=npm --arg=run --arg=dev
.\lpm.exe run 3 --wait
~~~

GUI 中对应的「启动程序」是 **cmd.exe**，参数依次填 **/c**、**npm**、**run**、**dev**，每行一个。启动命令以条目所在目录作为工作目录。Git 状态需要已安装并可从 PATH 找到的 Git。

单次扫描用 **lpm scan \<目录\> [更多目录]**。用 **lpm roots add** 保存常用位置，随后直接运行 **lpm scan** 重新扫描。CLI 默认登记线索明确的候选。加 **--json** 可查看待确认的路径和线索，加 **--include-uncertain** 可一并登记。

使用 **lpm scan --preview --json** 查看分组候选及识别依据。**lpm list --grouped --json** 输出带安装位置和入口的分组列表。默认列表和按编号操作沿用原有格式。

可以给扫描加 **--profile apps**、**--profile projects** 或 **--profile archives**，并用 **--changes** 查看复扫差异。软件预设最多遍历三层，归档预设最多五层，其他预设按所选深度遍历。**lpm status ID --details --json** 输出本地 Git 详情。

## 空间、备份与迁移

条目详情中的「空间与清理预览」会显示文件逻辑大小、模型和环境文件，以及需要核对的共享路径和可能的个人数据。关闭预览窗口会停止后台统计。预览可帮助你在系统设置中核对已安装的软件。

「备份与迁移」可新建完整 SQLite 备份、预览恢复和批量更新目录路径。备份包含隐藏记录、分组、扫描位置和工作入口。恢复会替换当前台账。文件移到新位置后，可先预览路径迁移，再确认更新台账。两项操作在写入前都会新建恢复点。

~~~powershell
.\.venv\Scripts\lpm.exe cleanup 3
.\.venv\Scripts\lpm.exe backup 'D:\Backups\inventory.sqlite3'
.\.venv\Scripts\lpm.exe restore 'D:\Backups\inventory.sqlite3'
.\.venv\Scripts\lpm.exe relocate 'D:\old-projects' 'E:\projects'
~~~

`restore` 和 `relocate` 默认预览。核对结果后，使用原参数并加 `--apply <确认码>`。台账、备份内容或目标状态变化后，重新生成预览。加 `--json` 可查看适合脚本读取的结果。

## 数据与备份

Windows 数据库默认位于 **%LOCALAPPDATA%\LocalProjectManager\catalog.sqlite3**。**lpm data-dir** 可以显示实际目录，**LOCAL_PROJECT_MANAGER_DATA** 环境变量可以指定其他数据目录。可以从桌面界面或 CLI 创建完整备份。也可以在程序退出后复制 SQLite 台账。图形界面的「导出台账」和 **lpm list --json** 都能生成可读的记录清单。扫描、搜索和台账存储在本机完成。

## 从源码运行

Windows 11 开发安装、测试和打包步骤见 [本地开发教程](docs/WINDOWS-11.md)。模块结构和当前进度见 [项目交接](HANDOVER.md)。

需要 Python 3.10 或更新版本。桌面界面使用已安装的 Edge 或 Chrome 在独立窗口中打开，也可以使用系统默认浏览器。界面和数据服务都运行在本机，离线可用。

~~~
python -m local_project_manager --help
python -m local_project_manager gui
python -m unittest discover -s tests -v
~~~

也可执行 **python -m pip install .**，安装 **lpm** 和 **lpm-gui** 两个入口。项目使用 MIT 许可证。
