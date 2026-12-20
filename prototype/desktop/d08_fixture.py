"""Build an isolated catalog for the D08 desktop and CLI acceptance."""

import json
import sys
from pathlib import Path

from local_project_manager.catalog import Candidate, Catalog
from local_project_manager.daily import Daily
from local_project_manager.grouping import discover
from local_project_manager.inventory import Inventory
from local_project_manager.windows_sources import WindowsSources
from tests.d01_samples import SAMPLES, materialize


def seed(session):
    session.mkdir()
    samples = session / "samples"
    catalog = Catalog(session / "catalog.sqlite3")
    inventory = Inventory(catalog)
    daily = Daily(catalog)
    for case, shelf in (("R05", "R05"), ("R06", "R06 一组较长的中文存放位置")):
        root = samples / shelf
        sources = materialize(root, SAMPLES[case])
        result = discover([(str(root), 6)], windows=lambda _: sources)
        inventory.accept(inventory.choices(result))

    editor = samples / "R13"
    materialize(editor, SAMPLES["R13"])
    original = {}
    for label, relative in (("Editor", "Editor/Editor.exe"), ("ffmpeg", "Editor/runtime/ffmpeg.exe"),
                            ("2to3", "Workshop/Scripts/2to3.exe")):
        original[label] = catalog.add(Candidate(str(editor / relative), "app", label), notes="旧台账原编号").id
    observed = discover([(str(editor), 6)], windows=lambda _: WindowsSources())
    preview = inventory.organize(observed)
    inventory.apply(preview, [row["id"] for row in preview["changes"]])

    for index in range(64):
        folder = samples / "分页资料" / f"分页夹具 {index:02d}"
        folder.mkdir(parents=True)
        catalog.add(Candidate(str(folder), "folder", f"分页夹具 {index:02d}"), notes="用于分页验证")
    review = samples / "候选"
    for index in range(65):
        path = review / f"Batch {index:02d}"
        path.mkdir(parents=True)
        (path / f"Batch {index:02d}.exe").touch()
    for index in range(105):
        path = review / f"ExcludedFixture {index:03d}"
        path.mkdir()
        (path / "pyvenv.cfg").touch()
    catalog.add_root(str(review), 3)
    caption = next(item for item in inventory.list() if item["name"] == "Caption" and item["parent"])
    with catalog.connect() as db:
        sources = [{"text": "导出字幕校对", "path": str(samples / "R05/Suite/Caption/README.md"), "label": "README"}]
        db.execute("INSERT INTO item_purpose VALUES (?,?)", (caption["key"], json.dumps(sources, ensure_ascii=False)))
    (session / ".d06-fixture").touch()
    (session / "original.json").write_text(json.dumps(original), encoding="utf-8")


if __name__ == "__main__":
    seed(Path(sys.argv[1]).absolute())
