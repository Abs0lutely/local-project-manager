"""Build and package current Windows x64 ordinary portable preview; never installs."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
import zlib
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"
FEATURES = "lpm-desktop/desktop,tauri/custom-protocol"
GUI, CLI = "lpm-desktop.exe", "lpm.exe"
MARKER = b"PandianNormalPortableV1\n"
SDK_VERSION = "1.0.3800.47"
SDK_SHA256 = "56c9f26bdd07916a2d1949fb58a5c7e434dfa1173577dca879206050c4e718db"
SDK_URL = f"https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/{SDK_VERSION}/microsoft.web.webview2.{SDK_VERSION}.nupkg"
NOTICE = "packaging/portable-notices/"
FALLBACKS = {
    ("alloc-stdlib", "0.3.0"): ("alloc-stdlib-0.3.0-LICENSE.txt", "cd496ba72eb37e83a44958358d1f89a8a28cbc15", "https://github.com/dropbox/rust-alloc-no-stdlib/blob/0a81fd6928ea3b33c8cd484aa4575d50ffb98012/LICENSE"),
    ("selectors", "0.41.0"): ("MPL-2.0.txt", "ee6256cdb62a765749a71aae3abea32884301cd1", "https://github.com/spdx/license-list-data/blob/v3.27.0/text/MPL-2.0.txt"),
    ("webview2-com", "0.39.1"): ("webview2-rs-LICENSE.txt", "de9a7e660e173136b351982a34f715af424ff812", "https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE"),
    ("webview2-com-sys", "0.39.1"): ("webview2-rs-LICENSE.txt", "de9a7e660e173136b351982a34f715af424ff812", "https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE"),
    ("webview2-com-macros", "0.8.1"): ("webview2-rs-LICENSE.txt", "de9a7e660e173136b351982a34f715af424ff812", "https://github.com/wravery/webview2-rs/blob/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE"),
}
REQUIRED_DIRS = ("portable-data/", "portable-data/m0-catalog/")
MANIFEST = "MANIFEST.json"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def filehash(path: Path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def stable_json(obj):
    return (json.dumps(obj, ensure_ascii=False, sort_keys=True, indent=2) + "\n").encode("utf-8")


def command(args, cwd=ROOT, capture=False, env=None):
    print("+", " ".join(map(str, args)), flush=True)
    result = subprocess.run([str(a) for a in args], cwd=cwd, env=env, check=True,
                            stdout=subprocess.PIPE if capture else None)
    return result.stdout if capture else None


def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args])


def gitstr(*args):
    return git(*args).decode("utf-8").strip()


def gitblob(path):
    return git("cat-file", "blob", f"HEAD:{path}")


def git_blob_id(data):
    return hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest()


def runtime_schema():
    """Bind the portable identity to the committed Rust runtime, not a second version constant."""
    runtime = gitblob("crates/lpm-core/src/migration.rs")
    matches = re.findall(rb"(?m)^[ \t]*pub\(super\)[ \t]+const[ \t]+CURRENT[ \t]*:[ \t]*i64[ \t]*=[ \t]*([1-9][0-9]*)[ \t]*;[ \t]*(?://[^\r\n]*)?\r?$", runtime)
    require(len(matches) == 1, "missing or ambiguous runtime CURRENT schema")
    schema = int(matches[0])
    migration = gitblob(f"migrations/{schema:03}.sql")
    versions = re.findall(rb"(?im)^[ \t]*PRAGMA[ \t]+user_version[ \t]*=[ \t]*([0-9]+)[ \t]*;[ \t]*(?:--[^\r\n]*)?\r?$", migration)
    require(versions == matches, "runtime CURRENT differs from migration user_version")
    return schema


def verify_cli_schema(cli, source, scratch, env=None):
    """Probe the compiled binary, using a disposable empty catalog outside the source tree."""
    with tempfile.TemporaryDirectory(prefix="portable-schema-", dir=scratch) as data:
        result = json.loads(command([cli, "--json", "--data-dir", data, "init"], capture=True, env=env))
        require(result.get("ok") is True and result["data"]["schema_version"] == source["schema"],
                "compiled CLI schema differs from portable identity")


def identity():
    require(not git("status", "--porcelain", "--untracked-files=all"), "source checkout is not clean")
    version = tomllib.loads(gitblob("Cargo.toml").decode())["workspace"]["package"]["version"]
    tauri = json.loads(gitblob("crates/lpm-desktop/tauri.conf.json"))
    require(version == tauri["version"] == json.loads(gitblob("ui/package.json"))["version"],
            "workspace, desktop and UI versions differ")
    schema = runtime_schema()
    require(b'PandianNormalPortableV1\\n' in gitblob("crates/lpm-desktop/src/normal_entry.rs"),
            "ordinary portable marker contract changed")
    return {"commit": gitstr("rev-parse", "HEAD"), "tree": gitstr("rev-parse", "HEAD^{tree}"),
            "parents": gitstr("show", "-s", "--format=%P", "HEAD").split(),
            "workspace_version": version, "tauri_config_version": tauri["version"],
            "schema": schema, "target": TARGET,
            "cargo_lock_sha256": sha(gitblob("Cargo.lock")),
            "npm_lock_sha256": sha(gitblob("ui/package-lock.json"))}


def normalize_identical_generated_schema():
    """Tauri may rewrite checked-in schemas with LF on a CRLF checkout.
    Only raw-identical HEAD bytes may be restored to checkout-normal form.
    Any other tracked/untracked modification still fails identity().
    """
    allowed = {"crates/lpm-desktop/gen/schemas/desktop-schema.json",
               "crates/lpm-desktop/gen/schemas/windows-schema.json"}
    changes = git("status", "--porcelain", "--untracked-files=all").decode().splitlines()
    for change in changes:
        name = change[3:]
        require(change.startswith(" M ") and name in allowed, "source changed during build")
        require((ROOT / name).read_bytes() == gitblob(name), f"generated schema changed: {name}")
        require(gitstr("hash-object", name) == gitstr("rev-parse", "HEAD:" + name),
                f"generated schema normalized content changed: {name}")
    if changes:
        git("restore", "--worktree", "--", *[c[3:] for c in changes])
    return [c[3:] for c in changes]


def private_path_hits(data, roots):
    found = {}
    folded = data.lower()
    for label, raw in roots.items():
        raw = str(raw)
        needles = {raw, raw.replace("\\", "/"), raw.replace("/", "\\")}
        found[label] = {encoding: sum(folded.count(n.lower().encode(encoding)) for n in needles)
                        for encoding in ("utf-8", "utf-16le")}
    return found


def fresh(path):
    path = Path(path).resolve()
    require(path != ROOT and ROOT not in path.parents, "output must be outside source checkout")
    path.mkdir(parents=True, exist_ok=False)
    return path


def add(payload, name, data):
    pp = PurePosixPath(name)
    require(name == pp.as_posix() and not pp.is_absolute() and ".." not in pp.parts and
            "\\" not in name and ":" not in name and not name.endswith("/"), "unsafe payload name")
    require(name not in payload, f"duplicate payload name {name}")
    payload[name] = data


def tree_hashes(path):
    return {f.relative_to(path).as_posix(): {"size": f.stat().st_size, "sha256": filehash(f)}
            for f in sorted(path.rglob("*")) if f.is_file()}


def license_name(name):
    return name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE",
                                    "APACHE-LICENSE", "MIT-LICENSE", "COPYRIGHT"))


def crate_zipfile(cache_root, name, version, checksum):
    files = list(cache_root.glob(f"*/{name}-{version}.crate"))
    require(len(files) == 1, f"missing/ambiguous locked crate {name}-{version}")
    require(filehash(files[0]) == checksum, f"locked crate checksum mismatch {name}-{version}")
    return files[0]


def read_crate_tar(path, package):
    # Read files, never extract executable data or follow archived links.
    notices = {}
    with tarfile.open(path, "r:gz") as tf:
        for member in tf.getmembers():
            rel = PurePosixPath(member.name)
            if not member.isfile() or not rel.parts or rel.parts[0] != package:
                continue
            relative = PurePosixPath(*rel.parts[1:])
            if not relative.parts or ".." in relative.parts or relative.is_absolute():
                continue
            if license_name(relative.name):
                require(member.size <= 8 * 1024 * 1024, f"oversize license {package}/{relative}")
                notices[relative.as_posix()] = tf.extractfile(member).read()
    return notices


def collect_notices(payload, metadata, cargo_home, rust_root):
    # Resolve only the actual Windows target closure, normal + build edges,
    # no unrelated workspace member/dev dependency. Including build licenses
    # is conservative; only MPL covered source archives are redistributed.
    packages = {x["id"]: x for x in metadata["packages"]}
    nodes = {x["id"]: x for x in metadata["resolve"]["nodes"]}
    todo = [i for i, x in packages.items()
            if x["name"] in ("lpm-desktop", "lpm-cli") and x["source"] is None]
    require(len(todo) == 2, "missing build roots")
    seen = set()
    while todo:
        current = todo.pop()
        if current in seen:
            continue
        seen.add(current)
        todo += [dep["pkg"] for dep in nodes[current]["deps"]
                 if any(d["kind"] in (None, "build") for d in dep["dep_kinds"])]
    lock = tomllib.loads(gitblob("Cargo.lock").decode())
    checks = {(x["name"], x["version"], x.get("source")): x.get("checksum") for x in lock["package"]}
    cache = cargo_home / "registry" / "cache"
    inventory = []
    for pkg in sorted((packages[i] for i in seen if packages[i]["source"]),
                      key=lambda x: (x["name"], x["version"])):
        n, v, source = pkg["name"], pkg["version"], pkg["source"]
        label = f"{n}-{v}"
        check = checks.get((n, v, source))
        require(check and source.startswith("registry+"), f"unverified package source {label}")
        archive = crate_zipfile(cache, n, v, check)
        notices = read_crate_tar(archive, label)
        origin = "locked crate archive"
        # Exact known upstream notices were missing from certain crates.
        # The tracked fallback is verified against the upstream Git blob; the
        # generic MPL text is paired with the exact locked covered source.
        if (n, v) in FALLBACKS:
            path, blob, origin = FALLBACKS[(n, v)]
            data = gitblob(NOTICE + path)
            require(git_blob_id(data) == blob, f"upstream notice mismatch {label}")
            notices["UPSTREAM-LICENSE.txt"] = data
        if (n, v) == ("tree-sitter", "0.25.10"):
            notices["UPSTREAM-LICENSE.txt"] = gitblob("licenses/rust/tree-sitter-0.25.10/LICENSE")
            origin = "locked crate archive plus existing tracked exact-version tree-sitter notice"
        require(notices and pkg.get("license"), f"missing license for {label}")
        paths = []
        for file, data in sorted(notices.items()):
            name = f"licenses/rust-crates/{label}/{file}"
            add(payload, name, data)
            paths.append(name)
        if "MPL-2.0" in pkg["license"]:
            name = f"licenses/mpl-covered-source/{label}.crate"
            add(payload, name, archive.read_bytes())
            paths.append(name)
        inventory.append({"name": n, "version": v, "source": source, "crate_sha256": check,
                          "license": pkg["license"], "notice_origin": origin, "payload": paths})
    add(payload, "licenses/RUST-DEPENDENCIES.json", stable_json(inventory))
    # Preserve all original tracked notices without claiming new product rights.
    for f in git("ls-files", "-z", "LICENSE", "licenses").decode().split("\0"):
        if f:
            add(payload, f, gitblob(f))
    npm = json.loads(gitblob("ui/package-lock.json"))
    names = {"@tauri-apps/api", "react", "react-dom", "scheduler", "loose-envify", "js-tokens", "vite"}
    inventory_js = []
    for n in sorted(names):
        key = "node_modules/" + n
        lockrow = npm["packages"].get(key)
        local = ROOT / "ui" / key
        package = json.loads((local / "package.json").read_text("utf-8"))
        require(lockrow and package["version"] == lockrow["version"] and lockrow.get("integrity"),
                f"npm lock mismatch {n}")
        files = [f for f in local.iterdir() if f.is_file() and license_name(f.name)]
        require(files, f"missing npm notices {n}")
        paths = []
        for f in sorted(files):
            path = f"licenses/npm-runtime/{n.replace('/', '_')}/{f.name}"
            add(payload, path, f.read_bytes()); paths.append(path)
        inventory_js.append({"name": n, "version": lockrow["version"], "integrity": lockrow["integrity"],
                             "license": package.get("license"), "payload": paths,
                             "role": "bundler runtime notice" if n == "vite" else "browser dependency closure"})
    add(payload, "licenses/NPM-DEPENDENCIES.json", stable_json(inventory_js))
    for name in ("COPYRIGHT.html", "COPYRIGHT-library.html"):
        path = rust_root / "share" / "doc" / "rust" / name
        require(path.is_file(), f"missing actual toolchain notice {name}")
        add(payload, f"licenses/rust-toolchain/{name}", path.read_bytes())
    return inventory


def sdk_notice(payload, metadata, sdk, cargo_home):
    pkg = next(x for x in metadata["packages"] if x["name"] == "webview2-com-sys" and x["version"] == "0.39.1")
    crate_checksum = next(x["checksum"] for x in tomllib.loads(gitblob("Cargo.lock").decode())["package"]
                          if x["name"] == pkg["name"] and x["version"] == pkg["version"])
    crate = crate_zipfile(cargo_home / "registry" / "cache", pkg["name"], pkg["version"], crate_checksum)
    with tarfile.open(crate, "r:gz") as tf:
        prefix = "webview2-com-sys-0.39.1/"
        actual = tf.extractfile(prefix + "x64/WebView2LoaderStatic.lib").read()
        dynamic = tf.extractfile(prefix + "x64/WebView2Loader.dll").read()
        source = tf.extractfile(prefix + "src/lib.rs").read()
        build = tf.extractfile(prefix + "build.rs").read()
    require(b'link(name = "WebView2LoaderStatic", kind = "static")' in source and
            b'WebView2LoaderStatic.lib' in build, "MSVC static loader source not proven")
    with zipfile.ZipFile(sdk) as z:
        require(z.testzip() is None, "official SDK archive CRC failure")
        names = z.namelist()
        lib = [n for n in names if n.replace("\\", "/").lower().endswith("/x64/webview2loaderstatic.lib")]
        dll = [n for n in names if n.replace("\\", "/").lower().endswith("/x64/webview2loader.dll")]
        require(len(lib) == 1 and sha(z.read(lib[0])) == sha(actual), "SDK static loader differs from locked crate")
        require(len(dll) == 1 and sha(z.read(dll[0])) == sha(dynamic), "SDK dynamic loader provenance mismatch")
        licenses = [n for n in names if not n.endswith("/") and license_name(PurePosixPath(n).name)]
        require(licenses, "official SDK lacks redistribution notice")
        for name in sorted(licenses):
            add(payload, "licenses/microsoft-webview2-sdk/" + name, z.read(name))
        nuspec = [n for n in names if n.lower().endswith(".nuspec")]
        require(len(nuspec) == 1 and SDK_VERSION.encode() in z.read(nuspec[0]), "SDK version mismatch")
    return {"mode": "static", "sdk_version": SDK_VERSION, "sdk_url": SDK_URL,
            "sdk_archive_sha256": filehash(sdk), "crate_sha256": crate_checksum,
            "locked_x64_static_sha256": sha(actual), "official_x64_static_sha256": sha(actual),
            "dynamic_loader_not_distributed": True}


def pe_info(path, gui, dumpbin):
    with path.open("rb") as f:
        require(f.read(2) == b"MZ", "not PE")
        f.seek(0x3C); offset = struct.unpack("<I", f.read(4))[0]
        f.seek(offset); require(f.read(4) == b"PE\0\0", "invalid PE signature")
        machine = struct.unpack("<H", f.read(2))[0]
        f.seek(offset + 24); magic = struct.unpack("<H", f.read(2))[0]
        f.seek(offset + 24 + 68); subsystem = struct.unpack("<H", f.read(2))[0]
    require(machine == 0x8664 and magic == 0x20B and subsystem == (2 if gui else 3), "unexpected PE architecture/subsystem")
    output = command([dumpbin, "/DEPENDENTS", path], capture=True).decode("utf-8", "replace")
    imports = sorted(set(x.lower() for x in re.findall(r"(?im)^\s*([A-Za-z0-9_.-]+\.dll)\s*$", output)))
    require(imports and not any("webview2loader" in x for x in imports), "dynamic loader required; only proven MSVC static build supported")
    require(not any(x in imports for x in ("vcruntime140d.dll", "ucrtbased.dll", "msvcp140d.dll")), "debug CRT import")
    # OS API sets and standard system DLLs are not redistributed. If a
    # separately distributed VC++ CRT is required, this preview declares it.
    crt = [x for x in imports if "crt" in x or "msvcp" in x or "vcruntime" in x]
    return {"machine": "AMD64", "subsystem": "Windows GUI" if gui else "Windows CUI",
            "imports": imports, "crt_imports": crt, "size": path.stat().st_size, "sha256": filehash(path)}


def tracked_payload_files(payload):
    add(payload, "PANDIAN-NORMAL.marker", MARKER)
    add(payload, "README-PORTABLE.md", gitblob("packaging/README-PORTABLE.md"))


def build(args):
    require(os.name == "nt", "only Windows native MSVC build is supported")
    source = identity()
    require(not any(os.environ.get(k) for k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CFLAGS", "CXXFLAGS",
                                                "CFLAGS_x86_64_pc_windows_msvc", "CXXFLAGS_x86_64_pc_windows_msvc", "CL", "_CL_", "CC_SHELL_ESCAPED_FLAGS")),
            "unexpected extra compiler flags")
    require(os.environ.get("CARGO_HOME") and os.environ.get("CARGO_TARGET_DIR"),
            "set explicit Cargo home and external target directory")
    cargo_home = Path(os.environ["CARGO_HOME"]).resolve()
    target_dir = Path(os.environ["CARGO_TARGET_DIR"]).resolve()
    require(ROOT not in target_dir.parents and target_dir != ROOT, "target directory must be outside source")
    cargo, rustc = shutil.which("cargo.exe"), shutil.which("rustc.exe")
    npm, node, dumpbin, link = (shutil.which(x) for x in ("npm.cmd", "node.exe", "dumpbin.exe", "link.exe"))
    require(all((cargo, rustc, npm, node, dumpbin, link)), "MSVC Developer shell + Rust/Node/npm required")
    sdk = args.sdk.resolve()
    require(sdk.is_file() and filehash(sdk) == SDK_SHA256, "official exact SDK archive SHA-256 required")
    out = fresh(args.output)
    # New build receipt only from this invocation. No historical PE inputs.
    env = os.environ.copy()
    # Release subsystem is important for ordinary double-click. Explicitly
    # choose reasonable preview optimization and no LTO; record the actual profile.
    env["CARGO_PROFILE_RELEASE_OPT_LEVEL"] = "1"
    env["CARGO_PROFILE_RELEASE_LTO"] = "false"
    env["CARGO_PROFILE_RELEASE_DEBUG"] = "0"
    env["CARGO_PROFILE_RELEASE_INCREMENTAL"] = "false"
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(f"--remap-path-prefix={path}={name}" for path, name in
        ((ROOT, "/pandian-source"), (cargo_home, "/cargo-home"), (target_dir, "/pandian-target"),
         (Path(os.environ.get("USERPROFILE", ROOT)), "/build-user")))
    # MSVC C/C++ assert __FILE__ uses its own path mapping, not rustc remap.
    # /pathmap requires /experimental:deterministic on the MSVC toolchain.
    cflags = "/experimental:deterministic " + " ".join(
        f'"/pathmap:{path}={name}"' for path, name in ((ROOT, r"N:\pandian-source"),
        (cargo_home, r"N:\cargo-home"), (target_dir, r"N:\pandian-target"),
        (Path(os.environ.get("USERPROFILE", ROOT)), r"N:\build-user")))
    # cc defaults to whitespace splitting, passing literal quotes to cl.
    # Enable its shell-escaped flags parser to preserve paths with spaces.
    env["CC_SHELL_ESCAPED_FLAGS"] = "1"
    env["CFLAGS_x86_64_pc_windows_msvc"] = cflags
    env["CXXFLAGS_x86_64_pc_windows_msvc"] = cflags
    command([npm, "ci", "--offline", "--ignore-scripts"], ROOT / "ui", env=env)
    command([npm, "run", "build"], ROOT / "ui", env=env)
    dist = tree_hashes(ROOT / "ui" / "dist")
    require("index.html" in dist and any(k.endswith(".js") for k in dist), "dist missing frontend")
    metadata = json.loads(command([cargo, "metadata", "--locked", "--offline", "--format-version", "1",
                                   "--filter-platform", TARGET, "--features", FEATURES], capture=True, env=env))
    payload = {}
    rust_root = Path(command([rustc, "--print", "sysroot"], capture=True, env=env).decode().strip())
    inventory = collect_notices(payload, metadata, cargo_home, rust_root)
    sdk_proof = sdk_notice(payload, metadata, sdk, cargo_home)
    command([cargo, "build", "--release", "--locked", "--offline", "--target", TARGET, "-j", str(args.jobs),
             "-p", "lpm-cli", "--bin", "lpm", "-p", "lpm-desktop", "--features", FEATURES,
             "--bin", "lpm-desktop"], env=env)
    normalized = normalize_identical_generated_schema()
    require(identity() == source, "source changed during build")
    require(tree_hashes(ROOT / "ui" / "dist") == dist, "frontend changed during build")
    binary = target_dir / TARGET / "release"
    require(command([binary / CLI, "--version"], capture=True, env=env).decode().strip()
            == f"lpm {source['workspace_version']}", "CLI version differs from workspace")
    verify_cli_schema(binary / CLI, source, target_dir, env)
    binary_info = {}
    path_hits = {}
    roots = {"source": ROOT, "cargo_cache": cargo_home, "target": target_dir, "profile": Path(os.environ.get("USERPROFILE", ROOT))}
    for name in (GUI, CLI):
        path = binary / name
        binary_info[name] = pe_info(path, name == GUI, dumpbin)
        data = path.read_bytes()
        path_hits[name] = private_path_hits(data, roots)
        require(not any(n for hit in path_hits[name].values() for n in hit.values()), f"private build path embedded in {name}")
        add(payload, name, data)
    tracked_payload_files(payload)
    receipt = {"source": source, "profile": {"name": "release", "opt_level": "1", "lto": False, "debug": 0,
                "incremental": False}, "toolchain": {"rustc": command([rustc, "-Vv"], capture=True, env=env).decode().strip(),
                "cargo": command([cargo, "-V"], capture=True, env=env).decode().strip(),
                "node": command([node, "--version"], capture=True, env=env).decode().strip(),
                "npm": command([npm, "--version"], capture=True, env=env).decode().strip(),
                "msvc_tools_version": os.environ.get("VCToolsVersion", "").strip(),
                "windows_sdk_version": os.environ.get("WindowsSDKVersion", "").strip("\\/")},
               "frontend_dist": dist, "pe": binary_info, "webview2": sdk_proof,
               "locked_rust_notice_count": len(inventory), "source_path_remapping": {"rust": True, "msvc_c_cpp": True, "binary_actual_path_scan": path_hits},
               "production_tauri_features": FEATURES, "identical_generated_schema_restored": normalized, "reproducibility": "ZIP only, not binary compilation"}
    add(payload, "BUILD-RECEIPT.json", stable_json(receipt))
    for name, data in sorted(payload.items()):
        dst = out / "payload" / name
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes(data)
    manifest = {"format": "pandian-normal-portable-v1", "source": source,
                "empty_directories": list(REQUIRED_DIRS), "manifest_excludes_itself": True,
                "payload": {name: {"size": len(data), "sha256": sha(data)} for name, data in sorted(payload.items())}}
    (out / "MANIFEST.json").write_bytes(stable_json(manifest))
    print(f"Built {source['commit']} with {len(inventory)} locked Rust notices: {out}", flush=True)


def safe_payload(build_dir):
    manifest_file = build_dir / MANIFEST
    manifest = json.loads(manifest_file.read_bytes())
    source = identity()
    require(manifest["source"] == source and manifest["format"] == "pandian-normal-portable-v1", "wrong source/manifest")
    require(manifest["empty_directories"] == list(REQUIRED_DIRS), "wrong portable layout")
    content = {}
    root = build_dir / "payload"
    require(root.is_dir(), "missing payload")
    for path in root.rglob("*"):
        require(not path.is_symlink(), "linked build payload")
        if path.is_file():
            name = path.relative_to(root).as_posix()
            require(name not in content and (name in (GUI, CLI, "PANDIAN-NORMAL.marker", "README-PORTABLE.md", "BUILD-RECEIPT.json", "LICENSE") or name.startswith("licenses/")), "unexpected build payload")
            add(content, name, path.read_bytes())
    require({n: {"size": len(b), "sha256": sha(b)} for n, b in content.items()} == manifest["payload"], "build receipt/payload hash mismatch")
    require(content.get("PANDIAN-NORMAL.marker") == MARKER and GUI in content and CLI in content, "required payload missing")
    receipt = json.loads(content["BUILD-RECEIPT.json"])
    require(receipt["source"] == source and receipt["webview2"]["mode"] == "static", "wrong build provenance")
    require(all(receipt["pe"][n]["sha256"] == sha(content[n]) for n in (GUI, CLI)), "PE receipt mismatch")
    require(all(n in content for n in ("LICENSE", "licenses/legacy-MIT.txt", "README-PORTABLE.md", "licenses/RUST-DEPENDENCIES.json",
                                     "licenses/NPM-DEPENDENCIES.json")), "required notices missing")
    return source, content, manifest_file.read_bytes()


def zipinfo(name, directory=False):
    info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
    info.create_system = 3
    info.external_attr = ((0o40755 if directory else 0o100644) << 16) | (0x10 if directory else 0)
    info.compress_type = zipfile.ZIP_STORED if directory else zipfile.ZIP_DEFLATED
    return info


def pack(args):
    build_dir = args.build.resolve()
    source, payload, manifest = safe_payload(build_dir)
    output = fresh(args.output)
    name = f"Pandian-preview-{source['workspace_version']}-{source['commit'][:12]}-schema{source['schema']}-win-x64-portable.zip"
    archive = output / name
    payload[MANIFEST] = manifest
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for path in sorted(set(payload) | set(REQUIRED_DIRS)):
            z.writestr(zipinfo(path, path in REQUIRED_DIRS), b"" if path in REQUIRED_DIRS else payload[path],
                       compress_type=zipfile.ZIP_STORED if path in REQUIRED_DIRS else zipfile.ZIP_DEFLATED, compresslevel=6)
    with zipfile.ZipFile(archive) as z:
        require(z.testzip() is None, "CRC failure")
        require(z.namelist() == sorted(set(payload) | set(REQUIRED_DIRS)), "ZIP order/layout mismatch")
        for path, data in payload.items():
            require(sha(z.read(path)) == sha(data), f"ZIP content mismatch {path}")
        require(all(z.getinfo(d).is_dir() and z.getinfo(d).file_size == 0 for d in REQUIRED_DIRS), "data directory missing")
    checksum = filehash(archive)
    (output / (name + ".sha256")).write_text(f"{checksum}  {name}\n", encoding="ascii", newline="\n")
    (output / MANIFEST).write_bytes(manifest)
    print(f"{checksum}  {archive} ({archive.stat().st_size} bytes; {len(payload)+len(REQUIRED_DIRS)} members; Python {platform.python_version()}, zlib {zlib.ZLIB_RUNTIME_VERSION})")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(required=True)
    b = sub.add_parser("build"); b.set_defaults(func=build)
    b.add_argument("--output", required=True, type=Path)
    b.add_argument("--sdk", required=True, type=Path, help="official Microsoft.Web.WebView2 1.0.3800.47 nupkg; verification only")
    b.add_argument("--jobs", type=int, choices=range(1, 17), default=4)
    z = sub.add_parser("pack"); z.set_defaults(func=pack)
    z.add_argument("--build", required=True, type=Path)
    z.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    try:
        args.func(args)
    except (ValueError, OSError, subprocess.CalledProcessError, KeyError) as e:
        parser.exit(1, f"Packaging refused: {e}\n")


if __name__ == "__main__":
    main()