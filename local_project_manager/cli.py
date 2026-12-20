"""Command-line entry point for Local Project Manager."""

from __future__ import annotations

import argparse
import json
import os
import sqlite3
import subprocess
import sys
from dataclasses import asdict
from pathlib import Path

from local_project_manager import __version__, operations
from local_project_manager.catalog import Catalog, KINDS, path_key, tags_from
from local_project_manager.discovery import DEFAULT_DEPTH, manual_candidate
from local_project_manager.grouping import PROFILES, discover
from local_project_manager.daily import Daily, mark_scan_reviews
from local_project_manager.library import KINDS_GROUPED, PAGE_SIZE, Library
from local_project_manager.inventory import Inventory
from local_project_manager.maintenance import Maintenance


def as_json(data) -> str:
    return json.dumps(data, ensure_ascii=False, indent=2)


def entry_data(entry, *, check=False) -> dict:
    data = asdict(entry)
    if check:
        data["available"] = entry.available
    return data


def catalog_filters(parser, *, kinds=KINDS):
    parser.add_argument("query", nargs="?", default="", help="搜索名称、路径、标签和备注")
    parser.add_argument("--kind", choices=kinds, help="按条目类型筛选")
    parser.add_argument("--location", help="按盘符筛选，如 D:（或 D:\\）")
    parser.add_argument("--favorites", action="store_true", help="仅收藏")
    parser.add_argument("--missing", action="store_true", help="仅路径不可用的记录")
    parser.add_argument("--json", action="store_true", help="输出 JSON")


def editing_flags(parser):
    parser.add_argument("--name", help="显示名称")
    parser.add_argument("--kind", choices=KINDS, help="条目类型")
    parser.add_argument("--tags", help="用逗号分隔的标签")
    parser.add_argument("--notes", help="备注")
    favorite = parser.add_mutually_exclusive_group()
    favorite.add_argument("--favorite", dest="favorite", action="store_const", const=True, help="加入收藏")
    favorite.add_argument("--no-favorite", dest="favorite", action="store_const", const=False, help="取消收藏")
    command = parser.add_mutually_exclusive_group()
    command.add_argument("--program", help="启动程序或可执行文件路径")
    command.add_argument("--clear-command", action="store_true", help="移除自定义启动命令")
    parser.add_argument("--arg", action="append", help="启动参数，可重复；带连字符的参数用 --arg=VALUE")


def build_parser():
    parser = argparse.ArgumentParser(prog="lpm", description="本地软件与项目管理器")
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    commands = parser.add_subparsers(dest="action", required=True, metavar="命令")
    commands.add_parser("gui", help="打开图形界面")
    commands.add_parser("data-dir", help="显示本地数据库目录")
    listing = commands.add_parser("list", help="列出或搜索已登记的记录")
    catalog_filters(listing, kinds=KINDS_GROUPED)
    views = listing.add_mutually_exclusive_group()
    views.add_argument("--grouped", action="store_true", help="按软件、整合包和项目分组")
    views.add_argument("--library", action="store_true", help="显示项目库、独立主项计数和当前页")
    listing.add_argument("--page", type=int, default=1, help="项目库页码")
    listing.add_argument("--page-size", type=int, default=PAGE_SIZE, help="项目库每页行数")
    listing.add_argument("--cleanup", action="store_true", help="项目库仅显示标记待清理的条目")
    scanning = commands.add_parser("scan", help="扫描指定目录，或扫描已保存的位置")
    scanning.add_argument("paths", metavar="目录", nargs="*")
    scanning.add_argument("--depth", type=int, help=f"目录层数，0 为当前层，临时扫描默认 {DEFAULT_DEPTH}")
    scanning.add_argument("--include-uncertain", action="store_true", help="同时登记用途待确认的候选")
    scanning.add_argument("--preview", action="store_true", help="只查看分组候选与识别依据")
    scanning.add_argument("--profile", choices=PROFILES, default="all", help="选择扫描目标")
    scanning.add_argument("--changes", action="store_true", help="显示与上次确认扫描的差异")
    scanning.add_argument("--json", action="store_true", help="输出扫描摘要和错误的 JSON")
    scanning.add_argument("--coverage", action="store_true", help="列出未覆盖的位置及原因")
    scanning.add_argument("--recognition", action="store_true", help="与 --preview --json 一起输出识别详情")
    roots = commands.add_parser("roots", help="管理扫描位置").add_subparsers(dest="root_action", required=True)
    roots.add_parser("list", help="列出已保存的位置")
    root_add = roots.add_parser("add", help="添加扫描目录或更新深度")
    root_add.add_argument("path", metavar="目录")
    root_add.add_argument("--depth", type=int, default=DEFAULT_DEPTH)
    roots.add_parser("remove", help="移除扫描位置").add_argument("path", metavar="目录")
    adding = commands.add_parser("add", help="手动登记文件或目录")
    adding.add_argument("path", metavar="路径")
    editing_flags(adding)
    editing = commands.add_parser("edit", help="编辑记录")
    editing.add_argument("id", type=int)
    editing_flags(editing)
    editing.add_argument("--path", help="更新项目或启动文件的路径")
    showing = commands.add_parser("show", help="查看记录详情")
    showing.add_argument("id", type=int)
    showing.add_argument("--json", action="store_true")
    commands.add_parser("remove", help="从台账移除记录").add_argument("id", type=int)
    commands.add_parser("open", help="打开所在目录").add_argument("id", type=int)
    status = commands.add_parser("status", help="查看 Git 仓库状态")
    status.add_argument("id", type=int)
    status.add_argument("--details", action="store_true", help="显示分支、变动统计和最近提交")
    status.add_argument("--json", action="store_true")
    running = commands.add_parser("run", help="启动软件或运行项目的自定义命令")
    running.add_argument("id", type=int)
    running.add_argument("--wait", action="store_true", help="等待并返回进程退出码")
    cleanup = commands.add_parser("cleanup", aliases=["space"], help="查看空间统计与清理影响")
    cleanup.add_argument("id", type=int)
    backup = commands.add_parser("backup", help="新建完整台账备份")
    backup.add_argument("file", metavar="备份文件")
    restore = commands.add_parser("restore", help="预览或确认恢复台账")
    restore.add_argument("file", metavar="备份文件")
    relocate = commands.add_parser("relocate", help="预览或确认批量更新台账路径")
    relocate.add_argument("old", metavar="原目录")
    relocate.add_argument("new", metavar="新目录")
    for command in (cleanup, backup, restore, relocate):
        command.add_argument("--json", action="store_true")
    for command in (restore, relocate):
        command.add_argument("--apply", metavar="确认码", help="使用确认码应用刚才的预览")
    return parser


def edit_fields(args) -> dict:
    fields = {
        key: getattr(args, key)
        for key in ("name", "kind", "notes", "favorite")
        if getattr(args, key) is not None
    }
    if getattr(args, "path", None) is not None:
        fields["path"] = args.path
    if "name" in fields and not fields["name"].strip():
        raise ValueError("名称不能为空。")
    if args.tags is not None:
        fields["tags"] = tags_from(args.tags)
    if args.clear_command:
        fields["command"] = ()
    elif args.program is not None:
        if not args.program.strip():
            raise ValueError("启动程序不能为空。")
        fields["command"] = (args.program.strip(), *(args.arg or ()))
    if args.arg and args.program is None:
        raise ValueError("使用 --arg 时请同时提供 --program。")
    return fields


def show(entry, json_format=False) -> None:
    data = entry_data(entry, check=True)
    if json_format:
        print(as_json(data))
        return
    print(f"{entry.id} | {entry.name} [{entry.kind}]")
    print(f"路径：{entry.path}")
    print(f"状态：{'可用' if data['available'] else '不可用'}")
    print(f"收藏：{'是' if entry.favorite else '否'}")
    print(f"标签：{', '.join(entry.tags) or '—'}")
    print(f"启动命令：{json.dumps(entry.command, ensure_ascii=False) if entry.command else '—'}")
    if entry.notes:
        print(f"备注：{entry.notes}")


def run_scan(catalog, args) -> int:
    if args.paths:
        roots = [(path, DEFAULT_DEPTH if args.depth is None else args.depth) for path in args.paths]
    else:
        roots = catalog.roots()
        if args.depth is not None:
            roots = [(path, args.depth) for path, _ in roots]
    if not roots:
        raise ValueError("请提供扫描目录，或用 lpm roots add 保存扫描位置。")
    grouped = discover(roots, profile=args.profile)
    report = grouped.scan
    inventory = Inventory(catalog, readonly=args.preview)
    daily = Daily(catalog)
    comparison = daily.compare(roots, args.profile, grouped.groups, scan=report)
    choices, version = inventory.preview(grouped)
    pending = mark_scan_reviews(choices, comparison)
    uncertain = [item for item in pending if item["uncertain"] or item.get("update")]
    if not args.preview and not report.canceled:
        report.added = inventory.accept([item for item in pending
                                         if not item.get("update") and not item.get("blocked")
                                         and (args.include_uncertain or not item["uncertain"])],
                                        expected_revision=version,
                                        on_accept=lambda db: daily.save_scan(db, comparison))
    if args.json:
        result = {
            "directories": report.directories, "found": len(grouped.groups), "added": report.added,
            "inaccessible": report.inaccessible, "errors": report.errors,
            "uncertain": [{"path": item["root"], "evidence": item["reason"]} for item in uncertain],
        }
        if args.preview:
            public_groups = [{key: value if key != "update" else True for key, value in item.items()
                              if key not in ("catalog_revision", "source_stamps")} for item in pending]
            result.update(groups=public_groups,
                          excluded=[asdict(item) for item in grouped.excluded])
        if args.preview or args.changes:
            result["changes"] = comparison["changes"]
        if args.coverage:
            result["coverage"] = [asdict(issue) for issue in report.coverage.values()]
            result["sourcesIncomplete"] = bool(report.source_errors)
            result["canceled"] = report.canceled
        if args.recognition:
            result["recognition"] = grouped.recognition()
        print(as_json(result))
    elif args.preview:
        for item in pending:
            print(f'{item["name"]} · {item["root"]} · {item["reason"]}')
            if item.get("blocked"):
                print(f'待核对 · {item["blocked"]}')
            for row in item.get("review", ()):
                print(f'#{row["id"]} · {row["path"]} · {row["outcome"]} · {row["destination"]}')
        for item in grouped.excluded:
            print(f"排除 · {item.path} · {item.reason}")
    else:
        print(f"检查 {report.directories} 个目录，识别 {len(grouped.groups)} 项，新增 {report.added} 项。")
        if uncertain and not args.include_uncertain:
            print(f"{len(uncertain)} 条用途待确认。使用 --json 查看路径和识别线索。")
        if report.inaccessible:
            print(f"跳过 {report.inaccessible} 个不可读取的位置。", file=sys.stderr)
            for error in report.errors:
                print(error, file=sys.stderr)
    if not args.json and (args.preview or args.changes):
        labels = {"first": "首次扫描", "new": "新发现", "updated": "程序或入口变更", "moved": "可能移动",
                  "missing": "路径失效", "offline": "盘符离线", "unreadable": "无法读取",
                  "incomplete": "范围未扫完整，未更新基线", "reused": "路径复用待核对",
                  "ambiguous": "多个可能对应位置", "rule_review": "识别规则版本已变化"}
        for change in comparison["changes"]:
            previous = f'（原位置 {change["before"]}）' if "before" in change else ""
            print(f'{labels[change["kind"]]} · {change["path"]}{previous}')
    if args.coverage and not args.json:
        for issue in report.coverage.values():
            print(f"{issue.path} · {issue.status} · {issue.reason}")
    elif not args.json:
        for root, _ in roots:
            issue = report.coverage.get(path_key(root))
            if issue is not None and issue.status == "link":
                print(f"跳过扫描位置 · {issue.path} · {issue.reason}", file=sys.stderr)
    if report.canceled:
        return 130
    return int(report.directories == 0 and report.inaccessible > 0)


def list_groups(catalog, args, location):
    library = Library(Inventory(catalog), Daily(catalog))
    filters = {"query": args.query, "kind": args.kind, "location": location,
               "favorites": args.favorites, "missing": args.missing}
    if args.library:
        result = library.query(page=args.page, page_size=args.page_size, cleanup=args.cleanup, **filters)
        if args.json:
            print(as_json(result))
        else:
            counts = result["counts"]
            print(f'{counts["main"]} 个主项 · {counts["children"]} 个子项目 · {result["rowCount"]} 行')
            for item in result["rows"]:
                context = " · 所属项目" if item["context"] else ""
                print(f'#{item["id"]} {item["name"]} [{item["kind"]}]  {item["path"]}{context}')
        return
    result = list(library.matching(library.items(), **filters))
    if args.json:
        print(as_json(result))
    else:
        for item in result:
            print(f'{item["name"]} [{item["kind"]}]  {item["path"]}')


def maintain(catalog, args):
    maintenance = Maintenance(catalog)
    if args.action in ("cleanup", "space"):
        result = maintenance.cleanup(args.id)
    elif args.action == "backup":
        result = maintenance.backup(args.file)
    elif args.action == "restore":
        result = (maintenance.restore(args.file, args.apply) if args.apply is not None
                  else maintenance.restore_preview(args.file))
    elif args.apply is not None:
        result = maintenance.relocate(args.old, args.new, args.apply)
    else:
        result = maintenance.relocate_preview(args.old, args.new)
    if args.json:
        print(as_json(result))
    elif args.action in ("cleanup", "space"):
        categories = {"files": "条目内其他文件", "models": "模型", "archives": "归档", "environment": "运行环境",
                      "personal": "可能的输出与个人成果",
                      "nested": "其他已登记条目", "shared": "共享或正在使用"}
        statuses = {"counted": "已检查", "partial": "部分已检查", "offline": "盘符离线", "missing": "路径失效", "unreadable": "无法读取",
                    "link": "跳过链接", "overlap": "已计入上层位置"}
        print(f'{result["name"]} · 文件大小 {result["bytes"]:,} 字节')
        for location in result["locations"]:
            print(f'  {location["path"]} · {location["bytes"]:,} 字节 · {statuses[location["status"]]}')
        for category, size in result["categories"].items():
            print(f"  {categories[category]} · {size:,} 字节")
        print(f'跳过链接 {result["links"]} 项，读取失败 {result["errors"]} 项。')
        print(f'台账范围内仅见于该条目的逻辑大小 {result["location_only_bytes"]:,} 字节。实际可释放空间未知。')
        print(f'硬链接文件 {result["hardlink_count"]} 个，其中 {result["hardlinks_with_unseen_names"]} 个仍有名称未读到。'
              f'未计量范围 {result["coverage_count"]} 项。')
        if args.action == "cleanup":
            for detail in (*result["protected"], *result["external"], *result["user_data"], *result["coverage"]):
                print(f'  {detail["path"]} · {detail["reason"]}')
            for tree in result["git"]:
                description = (tree["reason"] if tree["status"] == "unknown" else
                               f'{tree.get("branch", "未知分支")} · 已暂存 {tree["staged"]} · 工作树修改 {tree["worktree"]} · '
                               f'未跟踪 {tree["untracked"]} · 冲突 {tree["conflicts"]}')
                print(f'  Git 工作树 {tree["path"]} · {description}')
            if result["windows_installed"]:
                print("Windows 安装记录可在系统设置的「已安装的应用」中核对。")
    elif "recovery" in result:
        print(f'操作完成。恢复点 · {result["recovery"]}')
    elif args.action == "backup":
        print(f'台账已备份到 {result["path"]}')
    else:
        print(as_json({key: value for key, value in result.items() if key != "token"}))
        if args.action == "restore" or result["counts"] and not result["conflicts"]:
            print(f'确认时加 --apply {result["token"]}')


def main(argv=None) -> int:
    if os.name == "nt":
        for stream in (sys.stdout, sys.stderr):
            if not stream.isatty():
                stream.reconfigure(encoding="utf-8")
    args = build_parser().parse_args(argv)
    try:
        if args.action == "scan" and args.recognition and not (args.preview and args.json):
            raise ValueError("--recognition 需要同时指定 --preview 和 --json")
        if args.action == "gui":
            from local_project_manager.gui import main as gui_main
            return gui_main()
        preview = ((args.action == "scan" and args.preview)
                   or args.action in ("cleanup", "space")
                   or (args.action in ("restore", "relocate") and args.apply is None))
        catalog = Catalog(readonly=preview)
        if args.action == "data-dir":
            print(catalog.file.parent)
        elif args.action == "scan":
            return run_scan(catalog, args)
        elif args.action == "roots":
            if args.root_action == "add":
                catalog.add_root(args.path, args.depth)
            elif args.root_action == "remove":
                catalog.remove_root(args.path)
            else:
                for path, depth in catalog.roots():
                    print(f"{depth}\t{path}")
        elif args.action == "list":
            location = args.location
            if location and len(location) == 2 and location.endswith(":"):
                location += "\\"
            if args.grouped or args.library:
                list_groups(catalog, args, location)
                return 0
            entries = catalog.list(args.query, args.kind, args.favorites, location)
            if args.missing:
                entries = [entry for entry in entries if not entry.available]
            if args.json:
                print(as_json([entry_data(entry) for entry in entries]))
            else:
                for entry in entries:
                    star = "*" if entry.favorite else " "
                    print(f"{entry.id:>4} {star} {entry.kind:<8} {entry.name}  {entry.path}")
        elif args.action == "add":
            fields = edit_fields(args)
            candidate = manual_candidate(args.path, args.kind, args.name)
            show(catalog.add(candidate, **fields))
        elif args.action == "edit":
            fields = edit_fields(args)
            if "path" in fields:
                Inventory(catalog)
            show(catalog.update(args.id, **fields))
        elif args.action == "show":
            show(catalog.get(args.id), args.json)
        elif args.action == "remove":
            catalog.remove(args.id)
            print(f"已从台账移除 #{args.id}。")
        elif args.action == "open":
            operations.open_directory(catalog.get(args.id))
        elif args.action == "status":
            entry = catalog.get(args.id)
            if args.details or args.json:
                info = operations.git_details(entry)
                if args.json:
                    print(as_json(info))
                else:
                    print(f'{info["branch"]} · {info["upstream"] or "未设置跟踪分支"}')
                    if info["ahead"] is not None:
                        print(f'领先 {info["ahead"]} · 落后 {info["behind"]}')
                    print(f'文件变动 {info["changes"]}')
                    if info["commit"]:
                        print(f'{info["commit"]["sha"][:8]} · {info["commit"]["date"]} · {info["commit"]["subject"]}')
            else:
                print(operations.git_status(entry))
        elif args.action == "run":
            result = operations.launch(catalog.get(args.id), catalog=catalog, wait=args.wait)
            if args.wait:
                return result
            if result is not None:
                print(f"已启动，PID {result}。")
        elif args.action in ("space", "cleanup", "backup", "restore", "relocate"):
            maintain(catalog, args)
    except (OSError, ValueError, sqlite3.Error, subprocess.TimeoutExpired) as error:
        print(f"错误：{error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        print("已取消。", file=sys.stderr)
        return 130
    return 0
