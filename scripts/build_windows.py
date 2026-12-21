"""Create one Windows package from a frozen, explicitly selected source tree."""

import argparse
import ast
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import struct
import subprocess
import sys
from zipfile import ZIP_DEFLATED, ZipFile


PACKAGE = "LocalProjectManager-windows-x64.zip"
SETUP = "LocalProjectManager-Setup.exe"
ROOT = Path(__file__).resolve().parents[1]
ASSETS = ("app.css", "app.js", "index.html")
PACKAGE_FILES = ("LocalProjectManager.exe", "lpm.exe", "README.md", "LICENSE", "RELEASE-NOTES.md", "build-info.json")
NATIVE_FILES = ("LpmWindow.exe", "THIRD-PARTY-NOTICES.txt")


def sha256(path):
    with path.open("rb") as stream:
        digest = hashlib.sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT).decode("utf-8").strip()


def build(output, local, desktop=True, compiler=None):
    if os.name != "nt" or struct.calcsize("P") != 8:
        raise ValueError("Use 64-bit Windows Python.")
    if compiler and not desktop:
        raise ValueError("Setup requires --desktop.")
    source = output / "source"
    payload = output / "payload"
    source.mkdir(parents=True)
    payload.mkdir()
    runtime = ROOT / "local_project_manager"
    paths = {path.relative_to(ROOT).as_posix() for path in runtime.glob("*.py")}
    paths.update(f"local_project_manager/web/{name}" for name in ASSETS)
    paths.update({"local_project_manager/desktop.pyw", "LICENSE", "README.md", "pyproject.toml",
                  "requirements-build.txt", "docs/RELEASE-NOTES.md", "scripts/build_windows.py"})
    if desktop:
        paths.update("desktop/" + name for name in ("Cargo.lock", "Cargo.toml", "build.rs",
                     "icons/icon.ico", "src/main.rs", "tauri.conf.json"))
        paths.add("scripts/build_notices.py")
    if compiler:
        paths.update("scripts/installer/" + name for name in ("build.ps1", "explorer-preview.ps1",
                     "local-project-manager.iss"))
    flags = ["status", "--porcelain", "--untracked-files=all", "--", "local_project_manager", *sorted(paths)]
    dirty = bool(git(*flags))
    if dirty and not local:
        raise ValueError("CI packaging requires all runtime files to be checked in.")
    names = git("ls-files", "-z", "--", *sorted(paths)).strip("\0").split("\0")
    if not local and set(names) != paths:
        raise ValueError("One or more packaging inputs are absent from Git.")
    hashes = {}
    for name in sorted(paths):
        original = ROOT / name
        if original.resolve() != original.absolute() or not original.is_file():
            raise ValueError(f"Missing or redirected source file: {name}")
        destination = source / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(original, destination)
        hashes[name] = sha256(destination)
    if any(sha256(ROOT / name) != digest for name, digest in hashes.items()):
        raise ValueError("A build input changed during capture.")
    version_node = ast.parse((source / "local_project_manager/__init__.py").read_text(encoding="utf-8")).body[0]
    version = ast.literal_eval(version_node.value)
    from importlib.metadata import version as distribution_version

    manifest = {"version": version, "commit": git("rev-parse", "HEAD"), "local_worktree": local,
                "python": platform.python_version(), "pyinstaller": distribution_version("pyinstaller"),
                "platform": "windows-x64", "desktop": "tauri-webview2" if desktop else "browser",
                "source_sha256": hashes}
    (payload / "build-info.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    if desktop:
        target = Path(os.environ.get("CARGO_TARGET_DIR", output / "target")).resolve()
        triple = "x86_64-pc-windows-msvc"
        subprocess.run(["cargo", "build", "--locked", "--release", "--target", triple, "--target-dir", str(target)],
                       cwd=source / "desktop", check=True)
        shutil.copyfile(target / triple / "release/lpm-window.exe", payload / "LpmWindow.exe")
        subprocess.run([sys.executable, str(source / "scripts/build_notices.py"), triple,
                        str(payload / "THIRD-PARTY-NOTICES.txt")], cwd=source / "desktop", check=True)
    for name, mode, entry in (("LocalProjectManager", "--windowed", "desktop.pyw"),
                               ("lpm", "--console", "__main__.py")):
        subprocess.run([sys.executable, "-m", "PyInstaller", "--noconfirm", "--onefile", mode,
                        *(["--icon", str(source / "desktop/icons/icon.ico")] if desktop else []),
                        "--paths", str(source), "--add-data",
                        f"{source / 'local_project_manager/web'}:local_project_manager/web",
                        "--distpath", str(payload), "--workpath", str(output / "work"),
                        "--specpath", str(output / "spec"), "--name", name,
                        str(source / "local_project_manager" / entry)],
                       cwd=source, env={**os.environ, "PYTHONPATH": str(source)}, check=True)
    for name in ("README.md", "LICENSE", "docs/RELEASE-NOTES.md"):
        shutil.copyfile(source / name, payload / Path(name).name)
    archive = output / PACKAGE
    with ZipFile(archive, "x", compression=ZIP_DEFLATED) as bundle:
        for name in PACKAGE_FILES + (NATIVE_FILES if desktop else ()):
            bundle.write(payload / name, arcname=name)
    release_files = [archive]
    if compiler:
        subprocess.run(["pwsh", "-NoProfile", "-File", str(source / "scripts/installer/build.ps1"),
                        "-Payload", str(payload), "-Output", str(output), "-Compiler", str(compiler)], check=True)
        release_files.append(output / SETUP)
    (output / "SHA256SUMS.txt").write_text(
        "".join(f"{sha256(path)}  {path.name}\n" for path in release_files), encoding="ascii")
    return archive


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--local-worktree", action="store_true", help="Freeze local changes for an isolated candidate.")
    parser.add_argument("--desktop", action=argparse.BooleanOptionalAction, default=True,
                        help="Include the Rust/Tauri WebView2 window.")
    parser.add_argument("--setup-compiler", type=Path, help="Build Setup from the same Windows payload with ISCC.exe.")
    args = parser.parse_args()
    print(build(args.output.resolve(), args.local_worktree, args.desktop,
                args.setup_compiler.resolve(strict=True) if args.setup_compiler else None))
