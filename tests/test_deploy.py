import importlib.machinery
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

loader = importlib.machinery.SourceFileLoader("deploy", str(Path(__file__).resolve().parents[1] / "deploy"))
deploy = importlib.util.module_from_spec(importlib.util.spec_from_loader("deploy", loader))
loader.exec_module(deploy)


class DeployTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.steam = self.root / "steamapps"
        (self.steam / "workshop/content/108600/123").mkdir(parents=True)
        self.calls = []
        for key, value in (("OUTPUT", self.root), ("run", self.record)):
            mocked = patch.object(deploy, key, value)
            mocked.start()
            self.addCleanup(mocked.stop)

    def record(self, *args):
        self.calls.append(args)

    def make_archives(self):
        names = ["macos-arm64", "windows-x86_64", "windows-arm64", "linux-x86_64", "linux-arm64"]
        for name in names:
            (self.root / f"ZombieGuard-1.2.3-{name}.zip").touch()
        return [f"ZombieGuard-1.2.3-{name}.zip" for name in names]

    def test_local_all_never_publishes(self):
        with patch.object(deploy, "configure", return_value=(self.steam, [])) as configure, \
                patch.object(deploy.release, "lookup", side_effect=AssertionError):
            deploy.main(False, local=True)
        configure.assert_called_once_with(True)
        self.assertEqual(self.calls[-1], (*deploy.BUILD, "--local", "--all"))
        self.assertFalse(any("--publish" in c or "--update" in c for c in self.calls))

    def test_missing_cross_package_blocks_publication(self):
        with patch.object(deploy.platform, "machine", return_value="arm64"):
            (self.root / "ZombieGuard-1.2.3-macos-arm64.zip").touch()
            with self.assertRaisesRegex(ValueError, "windows"):
                deploy.ship(self.steam, "123", "1.2.3", [], None)

    def test_check_builds_without_publishing(self):
        with patch.object(deploy, "configure", return_value=(self.steam, [])), \
                patch.object(deploy.release, "lookup", side_effect=AssertionError):
            deploy.main(True)
        self.assertEqual(self.calls[-1][-1], "--test")
        self.assertFalse(any("--publish" in c or "--create-private" in c for c in self.calls))

    def test_resume_does_not_rebuild_or_repeat_steam_upload(self):
        version = "1.2.3"
        zipfile = self.root / "ZombieGuard-1.2.3-macos-arm64.zip"
        zipfile.touch()
        draft = {"draft": True, "assets": [{"name": zipfile.name}, {"name": zipfile.name + ".sha256"}]}
        with patch("builtins.input", return_value="y"):
            deploy.ship(self.steam, "123", version, [], draft)
        self.assertEqual(len(self.calls), 1)
        self.assertIn("--resume", self.calls[0])
        self.assertNotIn("--publish", self.calls[0])

    def test_new_release_excludes_local_and_old_packages(self):
        wanted = self.make_archives()
        (self.root / "ZombieGuard-1.2.3-macos-arm64-local.zip").touch()
        (self.root / "ZombieGuard-1.2.3-macos-x86_64.zip").touch()
        (self.root / "ZombieGuard-1.2.2-linux-x86_64.zip").touch()
        with patch("builtins.input", return_value="y"), patch.object(deploy.platform, "machine", return_value="arm64"):
            deploy.ship(self.steam, "123", "1.2.3", [], None)
        self.assertIn("--publish", self.calls[-1])
        names = [Path(p).name for p in self.calls[-1] if str(p).endswith(".zip")]
        self.assertEqual(names, wanted)

    def test_new_version_requires_unused_number(self):
        (self.root / "java").mkdir()
        version = self.root / "java/VERSION"
        version.write_text("1.2.3")
        with patch.object(deploy, "ROOT", self.root), patch("builtins.input", return_value="1.2.4"), \
                patch.object(deploy.release, "lookup", side_effect=['{"draft":false}', ""]):
            self.assertEqual(deploy.release_version(), ("1.2.4", None))
        self.assertEqual(version.read_text(), "1.2.4\n")

    def test_live_flow_registers_profile_before_build_and_uses_existing_id(self):
        self.make_archives()
        missing = deploy.subprocess.CompletedProcess([], 1, stderr="No Keychain password item found")
        with patch.object(deploy.sys.stdin, "isatty", return_value=True), \
                patch.dict(deploy.os.environ, {"CI": ""}), patch("builtins.input", return_value="y"), \
                patch.object(deploy, "configure", return_value=(self.steam, ["--account", "test"])), \
                patch.object(deploy, "read_workshop_id", return_value=123), \
                patch.object(deploy, "release_version", return_value=("1.2.3", None)), \
                patch.object(deploy, "developer_id"), patch.object(deploy.platform, "machine", return_value="arm64"), \
                patch.object(deploy.subprocess, "run", return_value=missing):
            deploy.main(False)
        self.assertEqual(self.calls[1], ("xcrun", "notarytool", "store-credentials", "ZombieGuard"))
        self.assertEqual(self.calls[2], (*deploy.BUILD, "--test"))
        self.assertEqual(self.calls[3], (*deploy.BUILD, "--all"))
        self.assertEqual(self.calls[4][2:4], ("--update", "123"))
        self.assertIn("--publish", self.calls[4])

    def test_missing_subscription_blocks_upload(self):
        with patch.object(deploy.sys.stdin, "isatty", return_value=True), \
                patch.dict(deploy.os.environ, {"CI": ""}), patch("builtins.input", return_value=""), \
                patch.object(deploy, "configure", return_value=(self.steam, [])), \
                patch.object(deploy, "read_workshop_id", return_value=999), \
                patch.object(deploy, "release_version", return_value=("1.2.3", None)), self.assertRaises(ValueError):
            deploy.main(False)
        self.assertEqual(self.calls[-1], ("open", "https://steamcommunity.com/sharedfiles/filedetails/?id=999"))

    def test_cancel_does_not_publish(self):
        self.make_archives()
        with patch("builtins.input", return_value="n"), patch.object(deploy.platform, "machine", return_value="arm64"):
            with self.assertRaises(SystemExit):
                deploy.ship(self.steam, "123", "1.2.3", [], None)
        self.assertFalse(any("--publish" in c for c in self.calls))
