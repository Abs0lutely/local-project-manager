"""Create a fresh scratch catalog using the Python version on PYTHONPATH."""

import argparse
from pathlib import Path

from local_project_manager.catalog import Candidate, Catalog
from local_project_manager.daily import Daily
from local_project_manager.inventory import Inventory


def create(directory, count):
    directory.mkdir()
    samples = directory / "samples"
    project = samples / "字幕工作室"
    project.mkdir(parents=True)
    (project / "pyproject.toml").write_text('[project]\nname="subtitle-studio"\n', encoding="utf-8")
    (project / "README.md").write_text("自动调整时间轴，生成字幕和切分访谈音频。", encoding="utf-8")
    (project / "main.py").touch()
    media = project / "sample-media"
    media.mkdir()
    for index in range(count):
        (media / f"clip-{index:05}.txt").touch()
    utility = samples / "音频归档"
    utility.mkdir()
    (utility / "package.json").write_text('{"name":"audio-archive"}', encoding="utf-8")
    catalog = Catalog(directory / "catalog.sqlite3")
    inventory = Inventory(catalog)
    daily = Daily(catalog)
    catalog.add(Candidate(str(project), "project", "字幕工作室"), notes="保留旧台账备注", favorite=True)
    catalog.add(Candidate(str(utility), "project", "音频归档"), notes="整理录音样本")
    catalog.add_root(str(samples), 6)
    daily.index(inventory.list(), lambda path: {})
    (directory / ".d06-fixture").touch()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument("--files", type=int, default=256)
    opts = parser.parse_args()
    create(opts.directory.absolute(), opts.files)
