"""Select an already verified build and bind its bytes to an existing release tag."""

import argparse
import hmac
import json
import os
from pathlib import Path
import re
import subprocess
from zipfile import ZipFile

from scripts.build_windows import NATIVE_FILES, PACKAGE, PACKAGE_FILES, SETUP, sha256


VERSION = r"(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)"
TAG = re.compile(rf"v({VERSION})(?:-rc\.([1-9]\d*))?", flags=re.ASCII)
SHA = re.compile(r"[0-9a-f]{40}")
REVIEW_CHECKS = ("pageWithoutRecommendations", "batchPreservesManualSelection", "batchPreservesExplicitKeep",
                 "crossPageSelection", "savedOnlySelected", "undoRestoredOriginal", "nonModalWorkspace",
                 "fullPathWithoutHorizontalScroll", "filterWideRecommendations", "directPageJump",
                 "manualOptOutPreserved")


def tag_version(tag, channel):
    match = TAG.fullmatch(tag)
    if not match:
        raise ValueError("Use an existing vX.Y.Z or vX.Y.Z-rc.N tag.")
    base, rc = match.groups()
    if (channel == "stable" and rc) or (channel == "prerelease" and not rc):
        raise ValueError("The selected channel requires its own version format.")
    return f"{base}rc{rc}" if rc else base


def check_run(run, workflow, repository, tag_sha):
    if (run["status"] != "completed" or run["conclusion"] != "success"
            or run["workflow_id"] != workflow["id"]
            or run["head_repository"]["full_name"] != repository
            or run["head_branch"] != "main" or run["event"] not in ("push", "workflow_dispatch")
            or run["head_sha"] != tag_sha):
        raise ValueError("Select a successful Verify and package run on this repository's main commit for the tag.")
    return f"windows-x64-{int(run['run_attempt'])}"


def check_artifact(folder, version, tag_sha):
    archive = folder / PACKAGE
    digest = sha256(archive)
    setup_digest = sha256(folder / SETUP)
    check = (folder / "SHA256SUMS.txt").read_text(encoding="ascii").splitlines()
    if check != [f"{digest}  {PACKAGE}", f"{setup_digest}  {SETUP}"]:
        raise ValueError("The Windows ZIP or Setup differs from its verified checksum.")
    with ZipFile(archive) as bundle:
        build = json.loads(bundle.read("build-info.json"))
        if sorted(bundle.namelist()) != sorted(PACKAGE_FILES + NATIVE_FILES) or build.get("desktop") != "tauri-webview2":
            raise ValueError("A complete native desktop ZIP is required.")
    smoke = json.loads((folder / "smoke.json").read_text(encoding="utf-8"))
    setup = json.loads((folder / "setup-smoke.json").read_text(encoding="utf-8"))
    for record in (build, smoke, setup):
        if record["commit"] != tag_sha or record["version"] != version or record["local_worktree"] is not False:
            raise ValueError("The package version and commit must match the release tag.")
    if (smoke.get("legacy_upgrade_rollback") != "passed"
            or smoke.get("legacy_driver") not in {"source", "executable"}):
        raise ValueError("The same Windows ZIP must pass the previous release upgrade and rollback checks.")
    if (smoke["package_sha256"] != digest or smoke["cli"] != "passed"
            or smoke["backup_restore"] != "passed" or not native_desktop_passed(smoke["desktop"], version, digest)):
        raise ValueError("The same Windows ZIP must pass the packaged CLI and desktop checks.")
    if (setup["installer_sha256"] != setup_digest or setup["package_sha256"] != digest
            or setup.get("shipping_app_id") is not True
            or any(setup.get(field) != "passed" for field in ("installation", "reinstall", "uninstall_retains_data"))
            or not native_desktop_passed(setup["desktop"], version, digest)):
        raise ValueError("Setup must use the same payload and pass installation, desktop, and retention checks.")
    return f"{digest}:{setup_digest}"


def native_desktop_passed(report, version, digest):
    return (report.get("windowKind") == "tauri-webview2" and report.get("clickMethod") == "cdp-mouse-events"
            and report.get("portablePackageSha256") == digest and report.get("cancellation") == "passed"
            and report.get("guiVersion") == version and report.get("ownedProcessesRemaining") == 0
            and report.get("ownedListenersRemaining") == 0
            and all(report.get(field) is True for field in ("visibleWindow", "catalogRendered", "purposeSearch",
                                                           "detailOpened", "cleanupRendered", "loopbackPortClosed",
                                                           "assetsVerified", "closedDuringScan"))
            and all(report.get("review", {}).get(field) is True for field in REVIEW_CHECKS))


def resolve_tag(api, tag):
    target = api(f"git/ref/tags/{tag}")["object"]
    for _ in range(8):
        if not SHA.fullmatch(target["sha"]):
            break
        if target["type"] == "commit":
            return target["sha"]
        if target["type"] != "tag":
            break
        target = api(f"git/tags/{target['sha']}")["object"]
    raise ValueError("The tag must resolve to a commit.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--expected-digest")
    parser.add_argument("folder", type=Path)
    args = parser.parse_args()
    repository = os.environ["GITHUB_REPOSITORY"]
    tag, run_id, channel = os.environ["RELEASE_TAG"], os.environ["BUILD_RUN_ID"], os.environ["RELEASE_CHANNEL"]
    version = tag_version(tag, channel)
    if not re.fullmatch("[1-9][0-9]*", run_id):
        raise ValueError("A numeric build run ID is required.")

    def api(path):
        return json.loads(subprocess.check_output(["gh", "api", f"repos/{repository}/{path}"], encoding="utf-8"))

    tag_sha = resolve_tag(api, tag)
    run = api(f"actions/runs/{run_id}")
    artifact = check_run(run, api("actions/workflows/build.yml"), repository, tag_sha)
    args.folder.mkdir(parents=True)
    subprocess.run(["gh", "run", "download", run_id, "--repo", repository, "--name", artifact,
                    "--dir", str(args.folder)], check=True)
    digest = check_artifact(args.folder, version, tag_sha)
    if args.expected_digest is not None and not hmac.compare_digest(digest, args.expected_digest):
        raise ValueError("The publish input differs from the verified package.")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as stream:
            stream.write(f"digest={digest}\n")
    print(f"Verified {tag} / {tag_sha} / build {run_id} / {digest}")


if __name__ == "__main__":
    main()
