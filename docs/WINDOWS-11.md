# Windows 11 本地开发教程

以下命令在 Windows 11 x64 的 PowerShell 中执行。项目使用 Python 标准库运行，图形界面依赖 Python 安装自带的 Tkinter。打包使用独立的依赖清单。

## 1. 安装开发工具

如果还没有 Git 和 Python 3.12，可用 WinGet 安装。

~~~powershell
winget install --id Git.Git --exact --source winget
winget install --id Python.Python.3.12 --exact --source winget
~~~

安装结束后，在新开的 PowerShell 中检查 Git、Python、Tkinter 和 SQLite。

~~~powershell
git --version
py -3.12 --version
py -3.12 -c "import tkinter, sqlite3; print('Tk', tkinter.TkVersion, 'SQLite', sqlite3.sqlite_version)"
~~~

如果机器无法使用 WinGet，可用 [Git for Windows](https://gitforwindows.org/) 和 [Python for Windows](https://www.python.org/downloads/windows/) 的官方安装程序。安装 Python 3.12 x64 时保留 Python Launcher 和 Tcl/Tk 组件。

## 2. 克隆迁移分支并安装

首次迁移时，先在 PowerShell 中进入准备存放源码的文件夹。

~~~powershell
git clone --branch windows-11-handover https://github.com/Abs0lutely/local-project-manager.git
Set-Location .\local-project-manager
py -3.12 -m venv .venv
.\.venv\Scripts\python.exe -m pip install -e .
git status --short --branch
~~~

直接用虚拟环境里的解释器和命令，PowerShell 无需运行激活脚本。可编辑安装会让 CLI 和 GUI 使用当前工作区的源码。如果仓库已经克隆，进入仓库后运行 `git fetch origin`，再运行 `git switch windows-11-handover` 并继续创建虚拟环境。PR 合并后，新克隆可从默认分支 `main` 开始。

## 3. 启动和运行测试

~~~powershell
.\.venv\Scripts\lpm.exe --help
.\.venv\Scripts\lpm.exe list
.\.venv\Scripts\lpm-gui.exe
~~~

也可用 `.\.venv\Scripts\python.exe -m local_project_manager gui` 从当前终端启动界面，便于查看启动异常。打开「扫描位置」添加实际存在的目录，例如 `D:\software` 或 `E:\projects`，再用 CLI 的 `list` 命令查看相同的数据。下列命令演示如何登记并扫描 D 盘的软件目录。

~~~powershell
.\.venv\Scripts\lpm.exe roots add 'D:\software' --depth 4
.\.venv\Scripts\lpm.exe scan
.\.venv\Scripts\lpm.exe list --location D:
~~~

在已登录的 Windows 桌面运行以下测试。用例会创建临时目录和测试台账，并用 `subst` 模拟两个盘符。

~~~powershell
$env:LPM_RUN_GUI_TESTS = '1'
.\.venv\Scripts\python.exe -m unittest discover -s tests -v
Remove-Item Env:LPM_RUN_GUI_TESTS
~~~

## 4. 重新打包 Windows 程序

以下是 CI 使用的同一份依赖清单和打包命令。完成后，可在 `dist` 中找到两个独立的 EXE。

~~~powershell
$python = '.\.venv\Scripts\python.exe'
& $python -m pip install -r requirements-build.txt
& $python -m pip check
& $python -m PyInstaller --noconfirm --onefile --windowed --paths . --name LocalProjectManager local_project_manager/desktop.pyw
& $python -m PyInstaller --noconfirm --onefile --console --paths . --name lpm local_project_manager/__main__.py
.\dist\lpm.exe --version
.\dist\LocalProjectManager.exe
~~~

分发便携版时，可用 PowerShell 生成 ZIP 和 SHA-256 校验值。

~~~powershell
Compress-Archive -Path @('.\dist\LocalProjectManager.exe', '.\dist\lpm.exe', '.\README.md', '.\LICENSE') -DestinationPath .\LocalProjectManager-windows-x64.zip -Force
Get-FileHash .\LocalProjectManager-windows-x64.zip -Algorithm SHA256
~~~

## 5. 本机台账和故障排查

- CLI 和 GUI 默认共用 `%LOCALAPPDATA%\LocalProjectManager\catalog.sqlite3`。用 `.\.venv\Scripts\lpm.exe data-dir` 查看实际目录。
- 开发时若要使用独立台账，在启动 CLI 或 GUI 前执行 `$env:LOCAL_PROJECT_MANAGER_DATA = Join-Path $PWD.Path '.lpm-data'`。从同一终端启动的程序会使用该目录。
- 搬迁已有台账时，先退出两边的程序并备份原数据库和目标数据库，再复制 `catalog.sqlite3`。台账保存绝对路径，磁盘位置变化后可编辑条目路径、更新扫描位置，再重新扫描。
- 如果提示找不到 Tkinter，重新安装或修改 Python 安装，勾选 Tcl/Tk，并重新创建虚拟环境。如果 Git 状态按钮报找不到 Git，用 `git --version` 检查当前 PowerShell 能否找到 Git。
