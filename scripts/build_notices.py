"""Collect upstream notices for the locked Windows desktop build."""

import json
from pathlib import Path
import platform
import subprocess
import sys


def is_notice(path):
    name = path.name.upper()
    return path.is_file() and name.startswith(("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE"))


def write_notices(triple, output):
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", triple]
    ))
    parts = ["盘点 Windows desktop third-party notices\n",
             "The desktop uses the Microsoft WebView2 Runtime installed on Windows.\n",
             "Setup is built with Inno Setup by Jordan Russell and Martijn Laan. https://jrsoftware.org/\n",
             f"CPython {platform.python_version()} https://www.python.org/\n"]
    python_home = Path(sys.base_prefix)
    python_license = next((path for path in (python_home / "LICENSE.txt", python_home / "LICENSE") if path.is_file()), None)
    if python_license is None:
        raise ValueError("Build Python must include its distribution license.")
    parts.append(python_license.read_text(encoding="utf-8-sig", errors="replace"))
    for package in sorted(metadata["packages"], key=lambda row: (row["name"], row["version"])):
        if not package["source"]:
            continue
        directory = Path(package["manifest_path"]).parent
        licenses = {path for path in directory.iterdir() if is_notice(path)}
        if package["license_file"]:
            licenses.add(directory / package["license_file"])
        parts.append(f"\n=== {package['name']} {package['version']} | {package['license'] or 'See upstream license'} ===")
        parts.append(package["repository"] or f"https://crates.io/crates/{package['name']}")
        for path in sorted(licenses):
            parts.append(f"\n--- {path.name} ---\n{path.read_text(encoding='utf-8-sig', errors='replace')}")
    output.write_text("\n".join(parts), encoding="utf-8")


if __name__ == "__main__":
    write_notices(sys.argv[1], Path(sys.argv[2]))
