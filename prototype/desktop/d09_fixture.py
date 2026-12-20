"""Create a disposable catalog and a work entry that records its arguments."""

import json
import sys
from pathlib import Path

from local_project_manager.catalog import Candidate, Catalog
from local_project_manager.daily import Daily
from local_project_manager.grouping import discover
from local_project_manager.inventory import Inventory
from local_project_manager.windows_sources import Installed, WindowsSources


def seed(session):
    session.mkdir()
    samples = session / "samples"
    catalog = Catalog(session / "catalog.sqlite3")
    inventory = Inventory(catalog)
    daily = Daily(catalog)
    folders = [samples / edition / "Orchid" for edition in ("发行甲", "发行乙")]
    for index, folder in enumerate(folders):
        folder.mkdir(parents=True)
        (folder / "Orchid.exe").touch()
        description = "Performs source separation for a recording." if index == 0 else "本机版本乙的处理指南。"
        (folder / "README.md").write_text("Setup notes. " * 70 + description, encoding="utf-8")

    sources = WindowsSources([Installed("Orchid", str(folder), "Fixture", str(folder / "Orchid.exe"))
                              for folder in folders])
    scan = discover([(str(samples), 4)], windows=lambda _: sources)
    inventory.accept(inventory.choices(scan))
    preview = inventory.organize(scan)
    inventory.apply(preview, [item["id"] for item in preview["changes"] if item["action"] == "merge"])
    item, = inventory.list()
    catalog.update(item["id"], notes="个人提醒：访谈录音拿来做素材。")
    unknown = samples / "未注明用途"
    unknown.mkdir()
    catalog.add(Candidate(str(unknown), "folder", unknown.name))
    recorder = session / "记录入口.py"
    recorder.write_text(
        "import json, os, sys\nfrom pathlib import Path\n"
        "target = Path(sys.argv[1])\n"
        "temp = target.with_suffix('.tmp')\n"
        "temp.write_text(json.dumps({'cwd': os.getcwd(), 'args': sys.argv[2:]}), encoding='utf-8')\n"
        "temp.replace(target)\n", encoding="utf-8")
    arguments = ["带 空格", "", "--literal=a=b"]
    catalog.update(item["id"], command=[sys.executable, str(recorder), str(session / "legacy.json"), *arguments])
    fixed = item["path"]
    for name, filename, cwd in (("默认目录验证", "default.json", ""), ("固定目录验证", "fixed.json", fixed)):
        daily.save_action(item["id"], {"name": name, "program": sys.executable,
                                       "arguments": [str(recorder), str(session / filename), *arguments], "cwd": cwd})
    (session / "fixture.json").write_text(json.dumps({"id": item["id"], "key": item["key"], "args": arguments,
                                                     "fixed": fixed}), encoding="utf-8")
    (session / ".d06-fixture").touch()


if __name__ == "__main__":
    seed(Path(sys.argv[1]).absolute())
