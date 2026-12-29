"""Create the normal Setup.exe using exactly a current portable-build receipt."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import struct
import subprocess
import zipfile
from pathlib import Path, PurePosixPath

import package_portable as p

NSIS_VERSION = "3.11"
NSIS_ARCHIVE_SHA = "c7d27f780ddb6cffb4730138cd1591e841f4b7edb155856901cdf5f214394fa1"
NSIS_COMPILER_SHA = "42850802704ecb11163f7e0329d35ee54bd288953200d4966e226d572848cfc5"
NSIS_OFFICIAL = "https://sourceforge.net/projects/nsis/files/NSIS%203/3.11/nsis-3.11.zip/download"
INSTALLED_MARKER = b"PandianNormalInstalledV1\n"
SCRIPT = "packaging/setup_normal_fresh.nsi"
GUARD = "packaging/native_install_guard.nsh"
LIFECYCLE = "packaging/normal_lifecycle.nsh"
OWNED_DATA = "packaging/owned_data_uninstall.nsh"
MAINTENANCE = "packaging/same_build_maintenance.nsh"
README = "packaging/README-SETUP.md"


def verified_nsis(archive, out):
    p.require(archive.is_file() and p.filehash(archive) == NSIS_ARCHIVE_SHA, "exact official NSIS archive required")
    root = out / "nsis-toolchain"
    root.mkdir()
    with zipfile.ZipFile(archive) as z:
        p.require(z.testzip() is None, "NSIS archive CRC failure")
        seen = set()
        for member in z.infolist():
            name = PurePosixPath(member.filename)
            p.require(not name.is_absolute() and name.parts and name.parts[0] == "nsis-3.11"
                      and ".." not in name.parts and "\\" not in member.filename and ":" not in member.filename,
                      "unexpected NSIS member")
            key = member.filename.rstrip("/").lower()
            p.require(key not in seen, "duplicate NSIS member")
            seen.add(key)
            # Pinned official archive, no link extraction permitted.
            p.require((member.external_attr >> 16) & 0o170000 != 0o120000, "linked NSIS member")
            dst = root.joinpath(*name.parts)
            if member.is_dir():
                dst.mkdir(parents=True, exist_ok=True)
            else:
                dst.parent.mkdir(parents=True, exist_ok=True)
                dst.write_bytes(z.read(member))
        count = len(z.infolist())
    root = root / "nsis-3.11"
    compiler = root / "Bin" / "makensis.exe"
    p.require(p.filehash(compiler) == NSIS_COMPILER_SHA, "NSIS compiler differs from official binary")
    env = os.environ.copy()
    env["NSISDIR"] = str(root)  # process only, never set machine/user PATH or registry
    version = p.command([compiler, "/VERSION"], capture=True, env=env).decode("ascii").strip()
    p.require(version == "v3.11", "NSIS version mismatch")
    receipt = {"official_release": NSIS_OFFICIAL, "nsis_version": version, "archive_sha256": NSIS_ARCHIVE_SHA,
               "compiler_sha256": NSIS_COMPILER_SHA, "archive_members": count,
               "license": {"COPYING": p.filehash(root / "COPYING"),
                           "Modern-UI-2": p.filehash(root / "Docs" / "Modern UI 2" / "License.txt")},
               "scope": "official portable compiler only; no installation or system changes"}
    return root, compiler, env, receipt


def removal_include(payload_names):
    """Exact installed payload only. Never recurse-delete a directory."""
    names = sorted(payload_names)
    dirs = set()
    for name in names:
        parts = PurePosixPath(name).parts
        p.require(parts and not any(c in name for c in '$"\\\r\n\t') and
                  all(x not in {".", ".."} for x in parts), "unsafe uninstall payload name")
        dirs.update("/".join(parts[:i]) for i in range(1,len(parts)))
    files = [name for name in names if name != "PANDIAN-NORMAL.marker"]
    lines = ['!macro RemoveInstalledPayload']
    for name in files:
        win = name.replace("/", "\\")
        lines.extend([f'  Push "$INSTDIR\\{win}"', '  Call un.DeleteOwnedFile', '  Pop $0',
                      '  StrCmp $0 "yes" +2', '  Goto uninstall_failed'])
    lines.extend(['!macroend', '!macro PruneInstalledDirectories'])
    for name in sorted(dirs, key=lambda n: (n.count("/"), n), reverse=True):
        win = name.replace("/", "\\")
        lines.extend([f'  Push "$INSTDIR\\{win}"', '  Call un.PruneOwnedDirectory'])
    lines.extend(['!macroend', '!macro ForInstalledPayload Action'])
    for name in names:
        win = name.replace("/", "\\")
        lines.append(f'  !insertmacro ${{Action}} "{win}"')
    lines.extend(['!macroend', '!macro PruneMaintenanceStage'])
    for name in sorted(dirs, key=lambda n: (n.count("/"), n), reverse=True):
        win = name.replace("/", "\\")
        lines.append(f'  RMDir "$MaintenanceStage\\{win}"')
    lines.extend(['!macroend', ''])
    return "\n".join(lines).encode("utf-8"), files, sorted(dirs)

# Last qualified installed release, distinct from the Git parent of this build.
SOURCE_PARENT = "0907cc1eb04f9b5c4d59c2f24ebda771ab4552e8"
PREVIOUS_COMMIT = "4c22459af1d7efeb75504d2c5d5c371586c48708"
PREVIOUS_TREE = "5385dd8a1a8858a29081e11dc0c5f3b27f7c2edc"
PREVIOUS_VERSION = "0.1.0-m1.2"
PREVIOUS_MANIFEST_SHA = "270635289e134353465bf199b8ea64cfc48c1f534b7a42cd55520a32adf87aea"
PREVIOUS_MANIFEST_BYTES = 89531
PREVIOUS_PE = {
    p.CLI: "6c23dd1afe6b2c3e46928b8d3787b0a123941f62bae5d96872d9080b7aacad63",
    p.GUI: "386a0359ac804ba33beb0a2d9343f0d16a3062d9d152808ecb669fdadc1b8b5a",
}


def upgrade_include(raw, approved_sha, source, manifest):
    """Pin the independently qualified manifest at packaging time, never from the user's installation."""
    p.require(len(raw) == PREVIOUS_MANIFEST_BYTES and p.sha(raw) == approved_sha == PREVIOUS_MANIFEST_SHA,
              "previous manifest differs from approved receipt")
    old = json.loads(raw)
    origin = old["source"]
    p.require(old["format"] == manifest["format"] and origin["commit"] == PREVIOUS_COMMIT
              and origin["tree"] == PREVIOUS_TREE and origin["workspace_version"] == PREVIOUS_VERSION
              and source["parents"] == [SOURCE_PARENT] and source["workspace_version"] == "0.1.0-m1.3"
              and origin["schema"] == source["schema"] == 18, "unsupported upgrade pair")
    files = old["payload"]
    p.require(files.keys() == manifest["payload"].keys(), "upgrade requires identical payload layout")
    for name in (p.CLI, p.GUI):
        digest = files[name]["sha256"]
        p.require(PREVIOUS_PE[name] == digest == old["same_build_pe"][name]["sha256"],
                  "invalid predecessor binary receipt")
    # Only changed files need rollback slots. Process the GUI last.
    changed = sorted(name for name in files if files[name] != manifest["payload"][name] and name != p.GUI)
    changed.extend(["MANIFEST-INSTALLED.json", "Uninstall.exe", p.GUI])
    pins = dict(COMMIT=PREVIOUS_COMMIT, TREE=PREVIOUS_TREE, VERSION=PREVIOUS_VERSION,
                MANIFEST_SHA=approved_sha, MANIFEST_BYTES=len(raw), CLI_SHA=files[p.CLI]["sha256"],
                GUI_SHA=files[p.GUI]["sha256"])
    lines = [f'!define OLD_{k} "{v}"' for k, v in pins.items()]
    for action in ("Install", "Restore", "Discard"):
        lines.append(f"!macro {action}UpgradeFiles")
        rows = list(enumerate(changed, 1))
        if action == "Restore":
            rows.reverse()
        for number, name in rows:
            win = name.replace("/", "\\")
            lines.append(f'  !insertmacro {action}UpgradeFile "{win}" {number}')
        lines.append("!macroend")
    return ("\n".join(lines) + "\n").encode(), pins


def setup(args):
    p.require(os.name == "nt", "native Windows NSIS compile required")
    source, payload, portable_manifest = p.safe_payload(args.build.resolve())
    p.require(source["schema"] == 18, "schema 19+ development snapshots are portable-only; a separately qualified installer migration is required")
    p.require(p.gitblob("crates/lpm-desktop/src/normal_entry.rs").find(b"PandianNormalInstalledV1\\n") >= 0,
              "installed marker contract changed")
    output = p.fresh(args.output)
    root, compiler, env, nsis_receipt = verified_nsis(args.nsis_archive.resolve(), output)
    portable_info = json.loads(portable_manifest)
    pe = json.loads(payload["BUILD-RECEIPT.json"])["pe"]
    for name in (p.GUI, p.CLI):
        p.require(p.sha(payload[name]) == pe[name]["sha256"] == portable_info["payload"][name]["sha256"],
                  "not same current-build GUI/CLI as portable")
    p.require(not any(k.startswith("portable-data/") or "V90-" in k for k in payload), "qualification/data contamination")
    payload["PANDIAN-NORMAL.marker"] = INSTALLED_MARKER
    del payload["README-PORTABLE.md"]
    p.add(payload, "README-SETUP.md", p.gitblob(README))
    p.add(payload, "licenses/nsis/COPYING", (root / "COPYING").read_bytes())
    p.add(payload, "licenses/nsis/Modern-UI-2-LICENSE.txt", (root / "Docs" / "Modern UI 2" / "License.txt").read_bytes())
    p.add(payload, "NSIS-RECEIPT.json", p.stable_json(nsis_receipt))
    base_files = portable_info["payload"]
    changed = sorted(k for k in base_files if k not in payload or p.sha(payload[k]) != base_files[k]["sha256"])
    added = sorted(k for k in payload if k not in base_files)
    p.require(changed == ["PANDIAN-NORMAL.marker", "README-PORTABLE.md"] and added ==
              ["NSIS-RECEIPT.json", "README-SETUP.md", "licenses/nsis/COPYING", "licenses/nsis/Modern-UI-2-LICENSE.txt"],
              "installed staging must differ only in marker, instructions and NSIS notice")
    manifest = {"format": "pandian-normal-fresh-installed-v1", "source": source,
                "portable_manifest_sha256": p.sha(portable_manifest), "same_build_pe": pe,
                "changed_from_portable": changed, "added_from_portable": added,
                "no_user_data_or_cache": True, "manifest_excludes_itself": True,
                "generated_installed_files": {"Uninstall.exe": "NSIS WriteUninstaller at install time; not embedded payload or a self-hash"},
                "lifecycle": {"scope": "per-user", "registry_key": r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Abs0lutely.Pandian.Rebuild",
                              "start_menu": "盘点（Abs0lutely）/盘点.lnk", "uninstall_retains_data": True,
                              "optional_owned_data_clear": "explicit interactive confirmation; auto-created sibling and exact binding only",
                              "maintenance": "same-build reinstall or verified direct predecessor upgrade with managed backup"},
                "payload": {name: {"size": len(data), "sha256": p.sha(data)} for name, data in sorted(payload.items())}}
    installed_manifest = p.stable_json(manifest)
    p.add(payload, "MANIFEST-INSTALLED.json", installed_manifest)
    static_bytes = sum(map(len, payload.values()))  # Includes the manifest itself.
    p.require(0 < static_bytes < 2**30, "payload exceeds NSIS size arithmetic budget")
    stage = output / "installed-payload"
    stage.mkdir()
    for name, data in sorted(payload.items()):
        dst = stage.joinpath(*PurePosixPath(name).parts)
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes(data)
    p.require(all(p.filehash(stage / name) == p.sha(data) for name, data in payload.items()),
              "installed staging payload changed")
    delete_include, removal_files, removal_dirs = removal_include(payload)
    upgrade, pins = upgrade_include(args.previous_manifest.read_bytes(), args.previous_manifest_sha256,
                                    source, manifest)
    delete_include += upgrade
    delete_list = output / "REMOVE-PAYLOAD.nsh"
    delete_list.write_bytes(delete_include)
    p.require(p.identity() == source, "source changed before installer compile")
    name = f"Pandian-preview-{source['workspace_version']}-{source['commit'][:12]}-schema{source['schema']}-win-x64-Setup.exe"
    exe = output / name
    # Build exact script and guard from current clean source, using official
    # compiler only; no historical package binaries or auto-run operations.
    p.command([compiler, "/INPUTCHARSET", "UTF8", "/V3", f"/DOUT={exe}", f"/DPAYLOAD={stage}", f"/DDELETE_LIST={delete_list}",
               f"/DAPP_STATIC_BYTES={static_bytes}", f"/DAPP_VERSION={source['workspace_version']}", f"/DAPP_SCHEMA={source['schema']}",
               f"/DAPP_CLI_SHA={pe[p.CLI]['sha256']}", f"/DAPP_COMMIT={source['commit']}", f"/DAPP_TREE={source['tree']}",
               f"/DAPP_MANIFEST_SHA={p.sha(installed_manifest)}", f"/DAPP_MANIFEST_BYTES={len(installed_manifest)}",
               p.ROOT / SCRIPT], cwd=p.ROOT / "packaging", env=env)
    p.require(p.identity() == source, "source changed during installer compile")
    data = exe.read_bytes()
    off = struct.unpack_from("<I", data, 0x3c)[0]
    p.require(data[:2] == b"MZ" and data[off:off+4] == b"PE\0\0", "not setup PE")
    machine = struct.unpack_from("<H", data, off+4)[0]
    p.require(machine == 0x14c, "unexpected NSIS setup stub architecture")
    roots = {"source": p.ROOT, "output": output, "user_profile": Path(os.environ["USERPROFILE"])}
    hits = p.private_path_hits(data, roots)
    p.require(not any(n for h in hits.values() for n in h.values()), "private path embedded in setup binary")
    for entry, info in manifest["payload"].items():
        p.require(p.filehash(stage / entry) == info["sha256"], f"stage changed: {entry}")
    receipt = {"upgrade_from": pins, "upgrade_script_sha256": p.sha(p.gitblob("packaging/upgrade.nsh")),
               "source": source, "same_build_pe": pe, "portable_manifest_sha256": p.sha(portable_manifest),
               "installed_static_bytes": static_bytes,
               "estimated_size_kib": "ceil((installed_static_bytes + generated Uninstall.exe bytes) / 1024)",
               "installed_manifest_sha256": p.sha(installed_manifest),
               "script_sha256": p.sha(p.gitblob(SCRIPT)), "guard_sha256": p.sha(p.gitblob(GUARD)),
               "lifecycle_script_sha256": p.sha(p.gitblob(LIFECYCLE)), "owned_data_script_sha256": p.sha(p.gitblob(OWNED_DATA)), "removal_include_sha256": p.sha(delete_include),
               "removal_payload_files": removal_files, "empty_directory_prune_order": removal_dirs,
               "uninstaller_source": "NSIS WriteUninstaller, generated at installation",
               "nsis": nsis_receipt, "setup_stub": "x86 Unicode NSIS on Windows x64; app GUI and CLI AMD64",
               "setup_sha256": p.sha(data), "setup_size": len(data), "setup_filename": name,
               "setup_private_path_scan": hits, "request_execution_level": "user", "fresh_only": False,
               "maintenance_script_sha256": p.sha(p.gitblob(MAINTENANCE)),
               "maintenance": "same-build reinstall or verified direct predecessor upgrade with managed backup; binding retained",
               "uninstaller_or_arp": True, "uninstall_retains_data_config_cache_logs_by_default": True,
               "optional_owned_data_clear": "confirmed auto-created sibling + exact binding; native current-schema copied snapshot via exact CLI hash", "no_data_relocation_or_runtime_install": True,
               "fresh_data_binding": "different physical drive, fresh-only sibling, atomic no-replace custom configuration"}
    (output / "MANIFEST-INSTALLED.json").write_bytes(installed_manifest)
    (output / "SETUP-RECEIPT.json").write_bytes(p.stable_json(receipt))
    (output / (name + ".sha256")).write_text(f"{p.sha(data)}  {name}\n", encoding="ascii", newline="\n")
    print(f"Setup SHA256 {p.sha(data)}; same-build GUI {pe[p.GUI]['sha256']}; CLI {pe[p.CLI]['sha256']}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", required=True, type=Path)
    parser.add_argument("--nsis-archive", required=True, type=Path)
    parser.add_argument("--previous-manifest", required=True, type=Path)
    parser.add_argument("--previous-manifest-sha256", required=True,
                        help="installed_manifest_sha256 from the approved m1.2 SETUP-RECEIPT.json")
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    try:
        setup(args)
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError, struct.error) as exc:
        parser.exit(1, f"Setup packaging refused: {exc}\n")


if __name__ == "__main__":
    main()