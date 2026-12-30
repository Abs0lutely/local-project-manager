"""Replay a complete product-named local source claim through the real CLI.
Usage: python qa/check-issue5-portable-statement.py CLI NEW_OUTPUT [--baseline]
All fixture entries are inert data. No shell, fixture execution or user DB.
The shallow CLI route is not the native Windows ordinary desktop classifier.
"""
import argparse
import hashlib
import json
import platform
import sqlite3
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("cli", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--baseline", action="store_true")
args = parser.parse_args()
binary, output = args.cli.resolve(strict=True), args.output.resolve()
output.mkdir(exist_ok=False)
root = output / "tree"
root.mkdir()
statement = "PhotoKit 官方便携版，解压后直接运行 PhotoKit.exe。"


def fixture(name, files):
    folder = root / name
    folder.mkdir(exist_ok=True)
    for file, value in files.items():
        (folder / file).write_bytes(value.encode("utf-8"))


def cli(db, *argv):
    run = subprocess.run([str(binary), "--json", "--data-dir", str(db), *map(str, argv)],
                         capture_output=True, timeout=120, check=False)
    result = json.loads(run.stdout)
    assert run.returncode == 0 and result["ok"], (argv, result.get("error"))
    return result["data"]


fixture("PhotoKit", {"PhotoKit.exe": "", "README.md": statement})
fixture("Quartz", {"Quartz.exe": "", "README.md": "Quartz 官方便携版, 解压并启动 Quartz.exe。勿使用第三方整合包。"})
fixture("星图 非凡版", {"星图 非凡版.exe": "", "README.md": "星图 非凡版 官方便携版，解压后运行 星图 非凡版.exe。"})
fixture("English", {"Main.exe": "", "README.md":
        "Official portable edition distributed directly by the publisher; unzip and run Main.exe."})
fixture("Pack", {"start.cmd": "REM inert", "Pack.exe": "", "README.md":
        "Third-party ready-to-run repack by North Studio; run start.cmd."})
fixture("Code", {"package.json": '{"name":"workshop","scripts":{"start":"node index.js"}}',
                 "index.js": "// inert source"})
fixture("SelfDeployed", {"pyproject.toml": '[project]\nname="sandbox"\n',
                         "server.py": "# inert", "README.md":
                         "本项目自行从源码部署；使用本地部署清单。"})
fixture("ScriptOnly", {"start.cmd": "REM inert"})
neutral, named = "Version information.", "Atlas 官方便携版，解压后直接运行 Atlas.exe。"
for directory, text, exe in [
    ("NoClaim", neutral, "Atlas.exe"), ("NoOfficial", "这不是 " + named, "Atlas.exe"),
    ("TrickyUnofficial", "PhotoKit 非官方便携版，解压后直接运行 PhotoKit 非.exe。", "PhotoKit 非.exe"),
    ("OrdinaryUnofficial", "PhotoKit 非官方便携版，解压后直接运行 PhotoKit.exe。", "PhotoKit.exe"),
    ("SpacedUnofficial", "PhotoKit 非 官方便携版，解压后直接运行 PhotoKit 非.exe。", "PhotoKit 非.exe"),
    ("Example", "示例：" + named, "Atlas.exe"), ("WrongName", named, "Other.exe"),
    ("WrongStem", named.replace("Atlas.exe", "Other.exe"), "Other.exe"),
    ("Missing", named, "inert.txt"), ("Contradiction", named + "这是第三方整合包。", "Atlas.exe"),
    ("OverBudget", named + "字" * 8192, "Atlas.exe"),
    ("WarningOnly", "请勿下载第三方整合包。", "Atlas.exe"),
]:
    fixture(directory, {exe: "", "README.md": text})

ids = {}
identity = (root / "PhotoKit" / "PhotoKit.exe").stat()
incremental_ids = set()
summaries = []
for stage in (1, 2, 3):
    if stage == 2:
        fixture("PhotoKit", {"start.cmd": "PhotoKit.exe --portable"})
    if stage == 3:
        fixture("PhotoKit", {"README.md": statement + "\n请勿下载第三方整合包。"})
    current = (root / "PhotoKit" / "PhotoKit.exe").stat()
    assert (current.st_dev, current.st_ino) == (identity.st_dev, identity.st_ino)
    for mode, db in (("fresh", output / f"db-{stage}"), ("incremental", output / "incremental")):
        if db not in ids:
            db.mkdir()
            cli(db, "init")
            ids[db] = cli(db, "root", "add", root, "--depth", 3)["root_id"]
        scan = cli(db, "discovery", "scan", ids[db], "--confirm")
        shallow = cli(db, "discovery", "import-shallow", "--root", root)
        shallow_rows = cli(db, "discovery", "provisional-list")["items"]
        shallow_photo = [x for x in shallow_rows if x["relative_group_path"] == "PhotoKit"]
        with sqlite3.connect((db / "catalog.sqlite3").resolve().as_uri() + "?mode=ro", uri=True) as conn:
            fetched = conn.execute("select proposed_asset_json,tier,confidence,evidence_json "
                "from discovery_candidates where scan_id=? order by candidate_key",
                (scan["session_id"],)).fetchall()
            formal = conn.execute("select count(*) from assets").fetchone()[0]
        rows = [json.loads(v) | {"tier": t, "confidence": s, "rules": json.loads(e)}
                for v, t, s, e in fetched]
        summary = {"stage": stage, "mode": mode, "platform": platform.system(),
                   "cli_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
                   "exe_identity": [current.st_dev, current.st_ino],
                   "full_scan": scan, "candidates": rows, "shallow": shallow,
                   "shallow_photo": shallow_photo, "formal_assets": formal}
        (output / f"{stage}-{mode}.json").write_text(
            json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
        by_path = {r["path"]: r for r in rows}
        assert scan["coverage_complete"] and scan["filesystem_coverage_complete"]
        assert len(by_path) == len(rows) and formal == 0
        assert len(shallow_photo) == 1 and shallow["scope_complete"]
        assert shallow["formal_assets_registered"] == 0
        if mode == "incremental":
            incremental_ids.add(shallow_photo[0]["provisional_id"])
        photo = by_path["PhotoKit"]
        assert not any(p.startswith("PhotoKit/") for p in by_path)
        assert all(e["requires_review"] for e in photo["entries"])
        for path in ("PhotoKit", "Quartz", "星图 非凡版", "English"):
            r = by_path[path]
            if args.baseline and path != "English":
                assert r["source_declaration_state_v111"] == "ambiguous"
                assert r["kind"] == r["delivery_form"] == "unknown"
                continue
            assert (r["kind"], r["delivery_form"], r["primary_purpose"]) == ("app", "portable", "application")
            claim = r["source_claim_v111"]
            assert r["source_declaration_state_v111"] == "local_statement"
            assert claim["fact"] == "portable_official" and not claim["publisher_authenticated"]
            assert not claim["execution_verified"]
            expected = "Main" if path == "English" else path
            assert [(m["role"], m["path"]) for m in claim["members"]] == [("entry", f"{path}/{expected}.exe")]
        assert (by_path["Pack"]["kind"], by_path["Pack"]["delivery_form"]) == ("package", "repack")
        assert by_path["Code"]["kind"] == "project" and by_path["Code"]["primary_purpose"] == "development"
        assert (by_path["SelfDeployed"]["kind"], by_path["SelfDeployed"]["delivery_form"]) == ("project", "self_deployed")
        for path in ("ScriptOnly", "NoClaim", "NoOfficial", "Example", "WrongName", "WrongStem",
                     "Missing", "Contradiction", "OverBudget", "WarningOnly", "TrickyUnofficial",
                     "OrdinaryUnofficial", "SpacedUnofficial"):
            r = by_path.get(path, {})
            assert "source_claim_v111" not in r and r.get("delivery_form") not in ("portable", "repack"), path
        summaries.append([stage, mode, photo["kind"], photo["delivery_form"], photo["confidence"],
                          shallow_photo[0]["category"], len(rows)])
assert len(incremental_ids) == 1
# Remove the *source statement*, not the EXE or its wrapper: on the same
# catalog, physical directory and entry, old positive evidence cannot linger.
fixture("PhotoKit", {"README.md": neutral})
scan = cli(db, "discovery", "scan", ids[db], "--confirm")
assert scan["coverage_complete"]
with sqlite3.connect((db / "catalog.sqlite3").as_uri() + "?mode=ro", uri=True) as conn:
    new = [json.loads(r[0]) for r in conn.execute(
        "select proposed_asset_json from discovery_candidates where scan_id=?", (scan["session_id"],))]
remaining = [r for r in new if r["path"] == "PhotoKit"]
current = (root / "PhotoKit" / "PhotoKit.exe").stat()
assert (current.st_dev, current.st_ino) == (identity.st_dev, identity.st_ino)
assert len(remaining) == 1 and remaining[0]["delivery_form"] == "unknown"
assert "source_claim_v111" not in remaining[0]
(output / "removed-source.json").write_text(json.dumps(
    {"full_scan": scan, "candidate": remaining[0], "exe_identity": [current.st_dev, current.st_ino]},
    ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps({"baseline": args.baseline, "runs": summaries, "fixture_launches": 0,
                  "native_windows_gui": False}, indent=2))
