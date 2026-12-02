# 盘点 · Local Project Manager

把散落在 Windows 不同盘符的软件、Git 仓库和开发项目收进一份本地台账。桌面界面和 CLI 共用同一个 SQLite 数据库。

## Windows 快速开始

1. 在 [GitHub Releases](https://github.com/Abs0lutely/local-project-manager/releases) 下载 Windows x64 压缩包并解压。
2. 双击 **LocalProjectManager.exe**，点击「扫描位置」，添加任意盘符或目录。例如添加 D 盘的软件目录、E 盘的源码目录。
3. 点击「扫描全部」。用搜索框、盘符或类型筛选结果。选中条目即可打开目录、启动软件、收藏或编辑备注。
4. 同目录下的 **lpm.exe** 是命令行入口。在 PowerShell 里可以用 **.\lpm.exe --help**。

扫描会识别 Git 仓库和带有常见项目清单的目录，也会在普通目录发现 **.exe** 和 **.lnk**。可手动补登记其他启动文件或目录。扫描深度为 0 时只检查所选目录这一层。扫描跳过常见系统目录、依赖目录和目录链接。发现项目后将它登记为一项，项目内的独立仓库可以另外加入扫描位置。扫描只建立台账。启动、打开目录和查看 Git 状态由你手动触发。

同一路径会去重，重复扫描保留标签、备注、收藏和启动设置。移动文件夹或更改盘符后，可在「编辑」里修正路径。离线盘上的记录会保留，「移出台账」只操作数据库。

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

单次扫描用 **lpm scan \<目录\> [更多目录]**。用 **lpm roots add** 保存常用位置，随后直接运行 **lpm scan** 重新扫描。

## 数据与备份

Windows 数据库默认位于 **%LOCALAPPDATA%\LocalProjectManager\catalog.sqlite3**。**lpm data-dir** 可以显示实际目录，**LOCAL_PROJECT_MANAGER_DATA** 环境变量可以指定其他数据目录。关闭程序后可备份 SQLite 文件来保留扫描位置和全部条目。图形界面的「导出台账」和 **lpm list --json** 都能生成可读的记录清单。扫描、搜索和台账存储在本机完成。

## 从源码运行

Windows 11 开发安装、测试和打包步骤见 [本地开发教程](docs/WINDOWS-11.md)。模块结构和当前进度见 [项目交接](HANDOVER.md)。

需要 Python 3.10 或更新版本。桌面界面需要 Tkinter，Windows 上的标准 Python 安装通常已包含，部分 Linux 发行版需单独安装 **python3-tk**。

~~~
python -m local_project_manager --help
python -m local_project_manager gui
python -m unittest discover -s tests -v
~~~

也可执行 **python -m pip install .**，安装 **lpm** 和 **lpm-gui** 两个入口。项目使用 MIT 许可证。
