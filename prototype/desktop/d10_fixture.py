"""Create and measure the isolated Windows cleanup fixture."""

import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

from local_project_manager.catalog import Candidate, Catalog
from local_project_manager.daily import Daily
from local_project_manager.inventory import Inventory


def isolated_profile(session):
    profile = session / "profile"
    return {"USERPROFILE": str(profile), "APPDATA": str(profile / "AppData/Roaming"),
            "LOCALAPPDATA": str(profile / "AppData/Local"), "XDG_CONFIG_HOME": str(profile / "xdg-config"),
            "XDG_DATA_HOME": str(profile / "xdg-data")}


def seed(session):
    session.mkdir()
    root = session / "samples" / "清理实验"
    unreadable = root / "未读范围"
    unreadable.mkdir(parents=True)
    (unreadable / "secret.txt").write_bytes(b"unreadable sample")
    output = root / "output"
    output.mkdir()
    (output / "训练成果.txt").write_bytes(b"personal")
    shared = root / "runtime"
    shared.mkdir()
    (shared / "common.safetensors").write_bytes(b"shared model")
    loose = root / "cache.bin"
    loose.write_bytes(b"same physical file")
    os.link(loose, root / "alias.bin")
    os.link(loose, session / "samples" / "external-alias.bin")
    spare = root / "spare.bin"
    spare.write_bytes(loose.read_bytes())
    personal = session / "profile" / "AppData" / "Roaming" / root.name
    personal.mkdir(parents=True)
    (personal / "preferences.ini").write_text("theme=dark", encoding="utf-8")

    def git(directory, *args):
        return subprocess.run(
            ["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "-c",
             "commit.gpgsign=false", "-c", "core.hooksPath=" + str(session / "no-hooks"), "-C", str(directory), *args],
            env={**os.environ, "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": str(session / "no-global")},
            check=True, capture_output=True)

    repo = root / "独立仓库"
    repo.mkdir()
    git(repo, "init", "-q", "-b", "main")
    (repo / "source.txt").write_bytes(b"original")
    git(repo, "add", "source.txt")
    git(repo, "commit", "-qm", "Seed")
    worktree = root / "关联工作树"
    git(repo, "worktree", "add", "-qb", "lab", str(worktree))
    (worktree / "lab-notes.txt").write_bytes(b"worktree notes")
    clone = root / "独立克隆"
    git(root, "clone", "-q", "--no-hardlinks", str(repo), str(clone))
    (repo / "source.txt").write_bytes(b"local change")
    (clone / "staged.txt").write_bytes(b"staged change")
    git(clone, "add", "staged.txt")

    media = root / "media"
    media.mkdir()
    for index in range(3200):
        (media / f"clip-{index:04}.dat").touch()
    other = session / "samples" / "消费者"
    other.mkdir()
    catalog = Catalog(session / "catalog.sqlite3")
    Inventory(catalog)
    daily = Daily(catalog)
    entry = catalog.add(Candidate(str(root), "project", root.name))
    consumer = catalog.add(Candidate(str(other), "project", other.name))
    daily.save_action(consumer.id, {"name": "Use fixture model", "program": "tool", "cwd": str(shared)})
    catalog.add_root(str(root), 5)

    worker = session / "independent-work.py"
    worker.write_text(
        "import json, os, sys, time\nfrom pathlib import Path\n"
        "root = Path(sys.argv[1])\n"
        "(root / 'standalone-working.json').write_text(json.dumps({'pid': os.getpid(), 'parent': os.getppid()}))\n"
        "deadline = time.monotonic() + 120\n"
        "while time.monotonic() < deadline and not (root / 'stop-standalone').exists():\n"
        "    time.sleep(0.05)\n", encoding="utf-8")
    desktop_python = Path(sys.executable).with_name("pythonw.exe")
    daily.save_action(entry.id, {"name": "独立任务夹具", "program": str(desktop_python), "cwd": str(session),
                                 "arguments": [str(worker), str(session)]})
    (session / ".d06-fixture").touch()
    (session / ".d10-fixture").touch()
    (session / "fixture.json").write_text(json.dumps({"id": entry.id, "name": root.name}), encoding="utf-8")


def snapshot(session):
    return {path.relative_to(session).as_posix(): [path.stat().st_size, path.stat().st_nlink,
                                                  hashlib.sha256(path.read_bytes()).hexdigest()]
            for path in [session / "catalog.sqlite3",
                         *(path for folder in ("samples", "profile") for path in (session / folder).rglob("*")
                           if path.is_file())]}


def acl(session, deny):
    sid = re.search(rb"S-1-(?:[0-9]+-)+[0-9]+", subprocess.check_output(["whoami.exe", "/user"])).group().decode()
    path = session / "samples" / "清理实验" / "未读范围"
    if deny:
        arguments = ["/deny", f"*{sid}:(RD)"]
    else:
        arguments = ["/remove:d", f"*{sid}"]
    subprocess.run(["icacls.exe", str(path), *arguments], check=True, capture_output=True)
    if deny:
        try:
            list(path.iterdir())
        except PermissionError:
            return
        raise ValueError("未能建立真实的读取拒绝样本。")


if __name__ == "__main__":
    action, value = sys.argv[1:]
    session = Path(value).absolute()
    if action == "seed":
        seed(session)
    elif (session / ".d10-fixture").is_file():
        if action == "snapshot":
            print(json.dumps(snapshot(session), ensure_ascii=False))
        elif action in ("deny", "allow"):
            acl(session, deny=action == "deny")
    else:
        raise ValueError("请选择 D10 隔离样本。")
