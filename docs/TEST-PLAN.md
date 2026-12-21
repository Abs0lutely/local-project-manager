# 盘点 v0.4.0 测试与发布验收

[需求记录](PRODUCT-REQUIREMENTS.md) · [识别样本 R01–R16](RECOGNITION-RULES.md) · [任务 D01–D12](DEVELOPMENT-PLAN.md) · [Windows 环境准备](WINDOWS-11.md)

## 已有基线

[D01 自动化与实测记录](D01-BASELINE.md)提供返修后的 60 项回归结果、R01–R16 开发组、H01–H02 候选版留出组和 CLI 性能基准。下节保留最初 49 项回归与旧账复现。

[D02 验证](D02-VALIDATION.md)记录 76 项 Windows 回归、T01/T05 的本期范围、取消前后探针，以及仍未覆盖的候选验收。

[D03 验证](D03-VALIDATION.md)记录 T01/T02 的识别和兼容实测、两种布局的对照、旧判断与新判断，以及后续未验项。

核对对象为本地标签 v0.3.0、提交 `6e08533`，Windows、Python 3.10.10。下面的实测只覆盖当前 Python 代码和临时数据。新桌面、真实目录质量、性能比较及候选发行包仍待验收。

| 项目 | 本次结果 | 解释 |
| --- | --- | --- |
| 隔离环境首次运行 | 49 项中 2 项断言失败、20 项错误、2 项跳过 | 临时卷文件重命名出现 WinError 650，模拟盘符命令失败等。保留此记录，不将其中每个异常都归因于代码。 |
| Windows 本机独立临时台账重跑 | 49 项，47 通过，0 失败，2 跳过 | 临时目录位于普通本机环境，回环访问绕过代理。两个符号链接测试需在允许创建链接的环境补跑。 |
| 合成旧账对照 | 空库预览 1 组，旧库普通复扫仍 3 行，确认整理后 1 行，撤销后 3 行 | 附属程序的备注和收藏仍可读取。此例证明登记和整理的差异，不能外推真实电脑上的软件数量。 |
| 已有分组改类 | 识别从 project 变为 package，复扫候选 0 条，整理变化 0 条，原分组仍为 project | 入口与成员相同。已复现识别结果未传到台账审阅的情况，详见下方第二个示例。 |

跳过的用例为 `test_does_not_follow_directory_links` 和 `test_relocation_rejects_link_that_leaves_the_target_tree`。同次运行中，与联接越界、跨盘符及 Windows 快捷方式相关的其他测试通过。历史 CI 或此前的测试数不替代候选版本的本次结果。

## 复现当前基线

在仓库根目录的 PowerShell 中使用现有虚拟环境。缺少环境时先按 Windows 教程安装。下列命令只给子进程指定临时台账，退出后清除该临时目录。测试会在 Windows 上短时映射空闲盘符并创建测试用快捷方式。

~~~powershell
@'
import os, subprocess, sys, tempfile
with tempfile.TemporaryDirectory(prefix="lpm-test-") as d:
    env = dict(os.environ, LOCAL_PROJECT_MANAGER_DATA=d, NO_PROXY="localhost,127.0.0.1", PYTHONUTF8="1")
    result = subprocess.run([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-v"], env=env)
sys.exit(result.returncode)
'@ | .\.venv\Scripts\python.exe -
~~~

### 三条旧记录的最小复现

在 v0.3.0 上执行过下列示例。所有文件均为临时占位文件，程序不运行这些文件。`scan` 不带 `--preview` 的调用只写临时库。整理用现有 Python 接口，避免虚构尚不存在的 CLI 子命令。

~~~powershell
@'
import json, os, subprocess, sys, tempfile
from pathlib import Path
from local_project_manager.catalog import Catalog, Candidate
from local_project_manager.grouping import discover
from local_project_manager.inventory import Inventory

with tempfile.TemporaryDirectory(prefix="lpm-demo-") as tmp:
    root = Path(tmp) / "sample"
    data = Path(tmp) / "data"
    os.environ["LOCAL_PROJECT_MANAGER_DATA"] = str(data)
    def cli(*args):
        cmd = [sys.executable, "-X", "utf8", "-m", "local_project_manager", *args, "--json"]
        return json.loads(subprocess.check_output(cmd, encoding="utf-8"))
    def items():
        return [(i["id"], i["name"]) for i in cli("list", "--grouped")]
    files = ["Editor/Editor.exe", "Editor/runtime/ffmpeg.exe", "Workshop/Scripts/2to3.exe"]
    for name in files + ["Workshop/pyvenv.cfg"]:
        p = root / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.touch()
    preview = cli("scan", str(root), "--depth", "5", "--preview", "--changes")
    print("preview", preview["found"], [g["name"] for g in preview["groups"]])
    assert not data.exists()
    db = Catalog()
    with db.connect() as conn:
        db.discover_in(conn, [Candidate(str(root / f), "app", Path(f).stem) for f in files])
    db.update(2, notes="keep", favorite=True)
    print("legacy", items())
    cli("scan", str(root), "--depth", "5")
    print("after scan", items())
    inv = Inventory(db)
    plan = inv.organize(discover([(str(root), 5)]))
    print("plan", [(c["action"], c["entries"]) for c in plan["changes"]])
    inv.apply(plan, [c["id"] for c in plan["changes"]])
    print("organized", items())
    assert db.get(2).notes == "keep" and db.get(2).favorite
    inv.undo()
    print("undo", items())
'@ | .\.venv\Scripts\python.exe -
~~~

| 观察点 | v0.3.0 实测 | v0.4.0 核对重点 |
| --- | --- | --- |
| 空库预览 | 只有 Editor，未创建数据目录 | 保留只读性，说明另外两个程序的去处 |
| 旧库复扫 | 仍含编号 1、2、3 | 展示旧记录的归属变化预览，不能静默覆盖 |
| 整理预览 | 1、2 分到一组，3 建议隐藏 | 明示 2 属于 Editor，3 属于环境，原编号可追溯 |
| 接受与撤销 | 分组列表由 3 行变 1 行，撤销回 3 行 | 保留所有人工资料和可见性规则，检验下一次复扫 |

输入或方法名随实现改变时，保留这份旧版复现作为历史依据，新版自动化测试通过正式调用入口比对用户结果。

### 已有分组仅改变识别类型的最小复现

该示例让同一启动脚本改用目录中的解释器，保持入口目标、成员和台账编号稳定。用空的 Windows 来源隔离本机安装记录。脚本和空 EXE 只供静态检查，不执行。这里检验的是旧版判断发生变化后能否送达审阅，单凭解释器不能证明软件一定由第三方整合。

~~~powershell
@'
from pathlib import Path
from tempfile import TemporaryDirectory
from local_project_manager.catalog import Catalog
from local_project_manager.grouping import discover
from local_project_manager.inventory import Inventory
from local_project_manager.windows_sources import WindowsSources

with TemporaryDirectory(prefix="lpm-type-") as tmp:
    root = Path(tmp) / "Kit"
    (root / "runtime").mkdir(parents=True)
    (root / "runtime" / "python.exe").touch()
    (root / "app.py").touch()
    inv = Inventory(Catalog(Path(tmp) / "old.sqlite3"))
    def observe(command):
        (root / "start.bat").write_text(command, encoding="utf-8")
        return discover([(str(root), 4)], windows=lambda roots: WindowsSources())
    before = observe("python app.py")
    inv.accept(inv.choices(before))
    after = observe(r"runtime\python.exe app.py")
    a, b = before.groups[0], after.groups[0]
    print(a.kind, b.kind, a.launchers == b.launchers, a.members == b.members)
    print(len(inv.choices(after)), len(inv.organize(after)["changes"]), inv.list()[0]["kind"])
'@ | .\.venv\Scripts\python.exe -
~~~

在 v0.3.0 实测输出如下。

~~~text
project package True True
0 0 project
~~~

第一行记录前后类型、入口是否相同和成员是否相同。第二行依次为复扫候选数、整理变更数和已登记分组的当前类型。将此例转为 R13 回归时分两步。先固定两份只有类型及证据不同的识别结果，验证旧账层能提出一次明确的变化。再为完整流程补充第三方分发说明，按新版证据要求核对预览、保留原类、接受、撤销和再次扫描。不能要求新识别器永久沿用旧版的解释器判断。

## 样本和隔离方式

1. **固定样本**。按 R01–R16 建临时目录和预期清单，每项至少包含代表性正例、反例或边界变化。文件名、内容片段、预期层级、原因和不可执行标记置于测试资料。用例结束清除临时数据。不能用当前扫描输出反向生成预期。
2. **脱敏真实结构**。保留必要的目录层级、标记、入口相对引用、共用关系和说明片段，去掉私有路径、凭据、源码及个人资料。真实盘符上只做选定范围的只读预览。对照样本时用相同范围、深度、规则版本和离线状态。禁止将真实台账、截图中的路径及导出结果直接提交仓库。
3. **旧台账副本**。用独立副本覆盖未分组原始记录、错误旧分组、隐藏记录、已确认例外、标签收藏、入口、位置偏好、备份及过期撤销。记录哪些路径已脱敏或无法访问。恢复、迁移、改名、模拟盘符和写入均用副本与临时文件。
4. **留出验证**。设计规则前按项目家族冻结未参与调试的一组样本和预期，版本候选时才运行。同一结构的改名变体须落在同一组。R07、R08 初版已跑过，归入开发回归。[H01、H02 的原样本及标注](../tests/fixtures/d01_holdout.py)在 D11 首次验收，现归入候选回归。[.NET 与 Go 留出组 H03、H04](../tests/fixtures/d11_holdout.py)在 D12 首次运行，两种布局均符合原标注。

每个样本登记样本编号、输入变体、预期主项清单、父子及共享关系、入口角色、期望待确认项、排除依据、原编号与需保留字段。未标注范围单报覆盖情况，不混入准确率。

## 验收矩阵

T01–T12 是产品验收矩阵。D11 记录阶段覆盖，D12 的公开 RC1 验证记录对应浏览器窗口版 ZIP。后续候选用同一构建的独立桌面便携 ZIP 与 Setup 重新记录两种产物实际操作。 [D11 验证](D11-VALIDATION.md) · [旧 RC1 验证](D12-VALIDATION.md) · [逐项验收](V04-ACCEPTANCE.md)

每次主要候选界面验收都在用户 Windows 本机使用授权的真实目录复测。记录盘符数、扫描深度、候选数、覆盖边界和实际操作耗时。发现中心从「扫描全部」进入，用鼠标验证路径搜索、详情、筛选内跨页推荐和直接跳页，核对未确认时台账仍无新增记录。真实目录仅做只读预览，写入和撤销用独立台账及样本验证。真实目录路径和截图只留在本机。小型标注夹具用于持续回归和安全地覆盖保存、回退等分支。 [RC2 实盘证据](V04-ACCEPTANCE.md)

| 编号 | 操作与对照 | 必须观察到的结果 | 现有测试起点 |
| --- | --- | --- | --- |
| T01 | 空数据目录跑 R01–R12 的只读预览，再更换盘符、目录名和层级 | 对象与关系符合标注，保留例外和排除理由，未运行扫描对象，未创建空台账 | [test_inventory](../tests/test_inventory.py)、[test_catalog](../tests/test_catalog.py) |
| T02 | 用同一临时样本显式登记，核对原始列表、分组、查询和旧 JSON；分别检查有无变化的复扫 | 原编号和输出兼容，已登记项目无新增候选仍可在台账中找到 | [test_inventory](../tests/test_inventory.py) |
| T03 | R03、R13 旧库备份、预览、排除个例、确认、重开、撤销，再插入并发编辑。用实际窗口勾选本页推荐、保留手选、切到无推荐页、跨页保存和撤销 | 逐编号核对归属及资料，已选范围和页外数量准确。无推荐页不改变其他选择。过期确认和撤销均拒绝，错误不留下半套关系 | [test_inventory](../tests/test_inventory.py)、[test_daily](../tests/test_daily.py) 加实际窗口操作 |
| T04 | R14 做独立、归入、忽略、恢复等修正后复扫，再复用相同路径放置另一对象 | 同一身份保留决定，身份改变进入复核，不恢复用户已隐藏的旧入口 | [test_inventory](../tests/test_inventory.py) |
| T05 | R15 加入重复根、拒绝访问、离线、移动、规则变化和取消，再复扫 | 错误范围独立可见，基线未被半次扫描覆盖，移动建议不直接改路径 | [test_daily](../tests/test_daily.py)、[test_catalog](../tests/test_catalog.py) |
| T06 | 用 R05、R06 和 R13 对比桌面及 CLI，置顶、展开、搜索、过滤和分页；长中文路径横向滚动 | 同条件下主项集合一致。主项、子项、待确认与行数可区分，详情返回保留上下文 | [test_gui](../tests/test_gui.py) 加窗口实测 |
| T07 | 断网，仅凭用途找回工具，切换位置，打开目录，检查自定义参数与快捷方式状态 | 可查本地说明来源、备注、首选位置。浏览不启动，未复核入口受限。验证启动只用无害夹具 | [test_daily](../tests/test_daily.py)、[test_maintenance](../tests/test_maintenance.py) |
| T08 | 对 R10、R16 检查空间、硬链接、共享环境、个人文件、Git 修改及不可读位置；关闭预览 | 预览说明风险与未知范围，停止读取。对照前后样本目录内容与用户文件无变更 | [test_maintenance](../tests/test_maintenance.py)、[test_gui](../tests/test_gui.py) |
| T09 | 旧库升级、备份、损坏备份、并发变化、恢复、跨盘迁移、失效快捷方式和越界链接 | 原件保留，恢复点可读。冲突、过期、越界和结构不兼容时拒绝写入。复扫确认后才解除入口限制 | [test_maintenance](../tests/test_maintenance.py) |
| T10 | 无外部浏览器窗口、断网启动，反复关闭。扫描及临时统计中退出，另留独立测试任务 | 桌面可实际搜索，退出后本次进程、监听和读盘停止，独立任务继续。窗口在缩放与分屏下可操作 | [test_gui](../tests/test_gui.py) 加进程与窗口实测 |
| T11 | 同一机器运行旧版与原型的冷启动、日常启动、大目录取消、全扫与小范围变化复扫 | 按下节报告多次测量和质量差异，记录峰值和异常，不把跳过目录当成性能提升 | 新增基准记录 |
| T12 | 取得同一构建的便携 ZIP 与 Setup，使用中文及带空格的隔离路径，核对桌面、CLI 版本并走 T02、T03、T06–T10。全新安装、原位升级、与便携共存、卸载并重开台账 | 两种实际包均默认打开独立桌面。真实窗口可点击操作，CLI 兼容。仅撤销本次安装关联并保留台账、备注、备份和另一版程序。报告注明实际冷启动及网络测试条件 | [构建工作流](../.github/workflows/build.yml)、[逐项验收](V04-ACCEPTANCE.md) 加发行包实测 |

## 识别质量与性能记录

以标注的独立对象身份做一对一匹配。错误合并时最多匹配一个，余下为漏项。错误拆分时最多匹配一个，多出的为误报。身份正确但类型错误单列错分。对已标注为明确主项却仍待确认的对象计入漏项，另报待确认原因。预期本就不确定的案例单独核对，不强行赋予类型。

| 指标 | 计算与报告 |
| --- | --- |
| 查准率 | 正确匹配的主项数 ÷ 自动列出的主项数。额外清单列出误报。 |
| 召回率 | 正确匹配的主项数 ÷ 应出现的明确主项数。列出未发现、错收为组件及待确认的漏项。 |
| 整合包 | 单独以整合包为目标按同样方法计算查准率和召回率，同时给出被错判成源码或普通软件的案例。 |
| 归属与错误合并 | 分别对照预期父子、入口和引用关系，记录正确、缺失、多余的关系及错误合并对象清单。 |
| 待确认 | 待确认候选数 ÷ 本次可判定或待判定的唯一候选数。另报预期待确认和额外待确认，不能将所有疑难项移出分母。 |
| 人工决定保留率 | 同一身份仍有效且保留的决定数 ÷ 应保留的有效人工决定数。身份变化另列复核。 |

分母为零记为不适用。给出分子、分母及样本版本。分别统计空库、旧库整理后、人工纠正复扫、改名与跨盘位置变更。关键固定案例逐项通过，不允许以平均值掩盖关键漏项或用户资料丢失。

性能实测记录 Windows 版本、机型、磁盘类型、供电、样本规模、缓存状态和是否含运行时子进程。建议同条件重复至少三次，保留原值、中位数和最慢一次。记录启动到可搜索、搜索到详情可操作、空闲 CPU 和读盘、峰值内存、全扫和复扫时长与读取量、取消反馈和实际停止读盘时间、退出耗时及遗留进程。先在 D01 固定旧版测量口径，再提出允许的变化范围。尚无实测依据的数值不能写成已达标。

## 每次候选版填写

| 构建或提交、实际包名 | 样本及环境 | 用例 | 预期与实测 | 通过、失败、跳过或未运行 | 证据位置、遗留问题及重测 |
| --- | --- | --- | --- | --- | --- |
| 待填写 | 待填写 | R 或 T 编号 | 待填写 | 未运行 | 待填写 |

发布判定遵循 Q116。运行全量回归，按适用范围逐项核对 R 与 T。关键证据缺失、未通过或只有进程存活记录时留在预发布阶段。修复后在同一最终候选包补齐受影响验证。若修改构建输入或重打包，重新确认实际交付文件。
