import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

from scripts.build_windows import NATIVE_FILES, PACKAGE, PACKAGE_FILES, SETUP, sha256
from scripts.verify_release import REVIEW_CHECKS, check_artifact, check_run, resolve_tag, tag_version


class ReleaseGateTests(unittest.TestCase):
    def test_version_channel_and_annotated_tag(self):
        self.assertEqual(tag_version("v0.4.0-rc.1", "prerelease"), "0.4.0rc1")
        self.assertEqual(tag_version("v0.4.0", "stable"), "0.4.0")
        for tag, channel in (("v0.4.0-rc.1", "stable"), ("v0.4.0", "prerelease"), ("v0.4.0-test", "verify")):
            with self.subTest(tag=tag, channel=channel), self.assertRaises(ValueError):
                tag_version(tag, channel)
        refs = {"git/ref/tags/v0.4.0": {"object": {"type": "tag", "sha": "a" * 40}},
                "git/tags/" + "a" * 40: {"object": {"type": "commit", "sha": "b" * 40}}}
        self.assertEqual(resolve_tag(refs.__getitem__, "v0.4.0"), "b" * 40)

    def test_only_exact_successful_trusted_build_attempt_is_eligible(self):
        repository = "owner/project"
        commit = "c" * 40
        run = dict(status="completed", conclusion="success", workflow_id=27,
                   head_repository={"full_name": repository}, head_branch="main", event="push",
                   head_sha=commit, run_attempt=2)
        self.assertEqual(check_run(run, {"id": 27}, repository, commit), "windows-x64-2")
        for mismatch in ({"head_branch": "v0.4.0-test"}, {"event": "pull_request"},
                         {"head_repository": {"full_name": "someone/fork"}}, {"workflow_id": 28},
                         {"head_sha": "d" * 40}, {"conclusion": "failure"}):
            with self.subTest(mismatch=mismatch), self.assertRaises(ValueError):
                check_run({**run, **mismatch}, {"id": 27}, repository, commit)

    def test_asset_version_commit_and_desktop_evidence_are_bound_to_same_bytes(self):
        with TemporaryDirectory() as temporary:
            folder = Path(temporary)
            archive = folder / PACKAGE
            metadata = {"commit": "c" * 40, "version": "0.4.0rc1", "local_worktree": False}
            with ZipFile(archive, "x") as bundle:
                bundle.writestr("build-info.json", json.dumps({**metadata, "desktop": "tauri-webview2"}))
                for name in PACKAGE_FILES + NATIVE_FILES:
                    if name != "build-info.json":
                        bundle.writestr(name, "fixture")
            digest = sha256(archive)
            installer = folder / SETUP
            installer.write_bytes(b"installer fixture")
            setup_digest = sha256(installer)
            (folder / "SHA256SUMS.txt").write_text(f"{digest}  {PACKAGE}\n{setup_digest}  {SETUP}\n", encoding="ascii")
            desktop = dict(guiVersion=metadata["version"], visibleWindow=True, catalogRendered=True,
                           purposeSearch=True, detailOpened=True, cleanupRendered=True, windowKind="tauri-webview2",
                           clickMethod="cdp-mouse-events", ownedProcessesRemaining=0, loopbackPortClosed=True,
                           ownedListenersRemaining=0, assetsVerified=True, closedDuringScan=True,
                           cancellation="passed", portablePackageSha256=digest,
                           review=dict.fromkeys(REVIEW_CHECKS, True))
            smoke = {**metadata, "package_sha256": digest, "cli": "passed", "backup_restore": "passed",
                     "legacy_upgrade_rollback": "passed", "legacy_driver": "source", "desktop": desktop}
            receipt = folder / "smoke.json"
            receipt.write_text(json.dumps(smoke), encoding="utf-8")
            setup = {**metadata, "installer_sha256": setup_digest, "package_sha256": digest, "shipping_app_id": True,
                     "installation": "passed", "reinstall": "passed", "uninstall_retains_data": "passed", "desktop": desktop}
            setup_receipt = folder / "setup-smoke.json"
            setup_receipt.write_text(json.dumps(setup), encoding="utf-8")
            self.assertEqual(check_artifact(folder, metadata["version"], metadata["commit"]), f"{digest}:{setup_digest}")
            setup_receipt.write_text(json.dumps({**setup, "shipping_app_id": False}), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Setup must use the same payload"):
                check_artifact(folder, metadata["version"], metadata["commit"])
            setup_receipt.write_text(json.dumps(setup), encoding="utf-8")
            for missing_legacy_evidence in ({"legacy_upgrade_rollback": "not_run"}, {"legacy_driver": "none"}):
                with self.subTest(evidence=missing_legacy_evidence):
                    receipt.write_text(json.dumps({**smoke, **missing_legacy_evidence}), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "upgrade and rollback"):
                        check_artifact(folder, metadata["version"], metadata["commit"])
            for missing_desktop_evidence in ({"visibleWindow": False}, {"loopbackPortClosed": False},
                                             {"windowKind": "browser"}, {"review": {"savedOnlySelected": True}}):
                with self.subTest(evidence=missing_desktop_evidence):
                    receipt.write_text(json.dumps({**smoke, "desktop": {**desktop, **missing_desktop_evidence}}),
                                       encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "desktop checks"):
                        check_artifact(folder, metadata["version"], metadata["commit"])
            with archive.open("ab") as stream:
                stream.write(b"different package")
            with self.assertRaisesRegex(ValueError, "checksum"):
                check_artifact(folder, metadata["version"], metadata["commit"])
