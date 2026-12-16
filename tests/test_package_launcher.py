import hashlib
import importlib.util
import json
import os
import pathlib
import plistlib
import subprocess
import sys
import tempfile
import unittest
import zipfile
from unittest import mock

sys.dont_write_bytecode = True
ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "package_launcher.py"
spec = importlib.util.spec_from_file_location("package_launcher", SCRIPT)
pkg = importlib.util.module_from_spec(spec)
assert spec.loader is not None
with mock.patch.object(sys, "path", [str(SCRIPT.parent), *sys.path]):
    spec.loader.exec_module(pkg)

VERSION = "3.0.0-beta3"
AGENT = b"staged agent bytes"


class PackageLauncherTests(unittest.TestCase):
    def fixture(self, system="Darwin", id_text="12345\n"):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = pathlib.Path(tmp.name).resolve()
        (root / "java").mkdir()
        (root / "42").mkdir()
        for size in (128, 256):
            (root / f"42/icon_beta_{size}.png").write_bytes(b"icon")
        (root / "java" / "VERSION").write_text(VERSION + "\n", encoding="utf-8")
        if id_text is not None:
            (root / "workshop").mkdir()
            (root / "workshop" / "item_id.txt").write_text(id_text, encoding="utf-8")
        for name in ("LICENSE.txt", "SECURITY.md", "CREDITS.txt"):
            (root / name).write_text(name + "\n", encoding="utf-8")
        (root / "doc").mkdir()
        (root / "doc" / "PLAY.md").write_text("play\n", encoding="utf-8")
        for name in pkg.LOCAL_CHECKS:
            path = root / "tests" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"test")
        release = root / "runtime" / "target" / "release"
        release.mkdir(parents=True)
        suffix = ".exe" if system == "Windows" else ""
        for stem, mode in (("szb-launch", 0o750), ("szb-probe", 0o755), ("szb-scan", 0o700)):
            binary = release / (stem + suffix)
            binary.write_bytes(b"binary-" + stem.encode())
            binary.chmod(mode)
        if suffix:
            (release / "szb-scan-worker.exe").write_bytes(b"worker")
        ui = root / "build" / "launcher-ui.jar"
        ui.parent.mkdir(parents=True)
        ui.write_bytes(b"trusted ui")
        (root / "build/checks").mkdir()
        (root / "build/checks/LoadingClick.class").write_bytes(b"test only")
        (root / "scripts").mkdir()
        (root / "scripts" / "workshop_meta.py").write_text("# stub\n", encoding="utf-8")
        staged = root / "build" / "workshop" / "Contents" / "mods" / "ZombieBuddy" / "libs" / "ZombieBuddy.jar"
        staged.parent.mkdir(parents=True)
        staged.write_bytes(AGENT)
        return root

    def run_package(self, root, **kwargs):
        with mock.patch.object(pkg, "finish_mac") as finish, mock.patch.object(
            pkg.launcher_notices, "collect", return_value=b"sample notices"
        ), mock.patch.object(
            pkg.subprocess, "run",
            return_value=subprocess.CompletedProcess([], 0),
        ) as run:
            result = pkg.package(root=root, **kwargs)
        if kwargs.get("system") == "Darwin":
            finish.assert_called_once_with(mock.ANY, kwargs.get("local", False))
        else:
            finish.assert_not_called()
        run.assert_called_once()
        call = run.call_args
        self.assertEqual(call.args[0], [sys.executable, "scripts/workshop_meta.py", "--check"])
        self.assertEqual(call.kwargs["cwd"], root.resolve())
        return result

    def names(self, zip_path):
        with zipfile.ZipFile(zip_path) as zf:
            return set(zf.namelist())

    def test_mac_notary_requires_acceptance_and_checks_final_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "test.zip"
            path.touch()
            for status in ("Invalid", "Accepted"):
                def run(cmd, **kwargs):
                    return subprocess.CompletedProcess(cmd, 0, json.dumps({"status": status, "id": "example"}))
                with mock.patch.object(pkg, "developer_id", return_value="identity"), mock.patch.object(
                    subprocess, "run", side_effect=run
                ) as commands:
                    if status == "Invalid":
                        with self.assertRaisesRegex(pkg.PackageError, "Invalid"):
                            pkg.finish_mac(path, False)
                    else:
                        pkg.finish_mac(path, False)
                    calls = [c.args[0] for c in commands.call_args_list]
                    signed = [c for c in calls if "--sign" in c]
                    self.assertEqual([pathlib.Path(c[-1]).name for c in signed], ["szb-probe", "szb-scan", "ZombieGuard.app"])
                    self.assertTrue(all("--timestamp" in c and "runtime" in c for c in signed))
                    submit = next(c for c in calls if "submit" in c)
                    self.assertTrue(any(pathlib.Path(c[0]).name == "szb-scan" for c in calls[:calls.index(submit)]))
                    self.assertIn("ZombieGuard", submit)
                    self.assertIn("--wait", submit)
                    self.assertEqual(any("staple" in c for c in calls), status == "Accepted")
                    if status == "Accepted":
                        self.assertIn("validate", calls[-2])
                        self.assertIn("spctl", calls[-1])

    def test_failed_signing_never_replaces_previous_zip(self):
        root = self.fixture()
        archive, checksum = self.run_package(root, system="Darwin", machine="arm64")
        archive.write_bytes(b"previous")
        previous = checksum.read_bytes()
        with mock.patch.object(pkg.launcher_notices, "collect", return_value=b"sample"), \
                mock.patch.object(pkg, "finish_mac", side_effect=pkg.PackageError("rejected")), \
                self.assertRaisesRegex(pkg.PackageError, "rejected"):
            pkg.package(root, system="Darwin", machine="arm64")
        self.assertEqual(archive.read_bytes(), b"previous")
        self.assertEqual(checksum.read_bytes(), previous)

    def test_macos_production_app_bundle_and_hashes(self):
        root = self.fixture()
        zip_path, sha_path = self.run_package(root, system="Darwin", machine="arm64")
        stem = f"ZombieGuard-{VERSION}-macos-arm64"
        self.assertEqual(zip_path, root / "build" / "launcher" / f"{stem}.zip")
        self.assertEqual(sha_path, root / "build" / "launcher" / f"{stem}.zip.sha256")
        digest = hashlib.sha256(zip_path.read_bytes()).hexdigest()
        self.assertEqual(sha_path.read_text(encoding="ascii"), f"{digest}  {zip_path.name}\n")
        base = "ZombieGuard.app/Contents/Resources"
        binaries = "ZombieGuard.app/Contents/MacOS"
        expected = {
            "ZombieGuard.app/Contents/Info.plist",
            "ZombieGuard.app/Contents/Resources/ZombieGuard.icns",
            f"{binaries}/szb-launch", f"{binaries}/szb-probe", f"{binaries}/szb-scan",
            f"{base}/launcher-ui.jar", f"{base}/LICENSE.txt", f"{base}/SECURITY.md",
            f"{base}/doc/PLAY.md", f"{base}/workshop.json", f"{base}/CREDITS.txt", f"{base}/THIRD_PARTY.txt",
        }
        self.assertEqual(self.names(zip_path), expected)
        with zipfile.ZipFile(zip_path) as zf:
            plist = plistlib.loads(zf.read("ZombieGuard.app/Contents/Info.plist"))
            self.assertEqual(plist["CFBundleExecutable"], "szb-launch")
            self.assertEqual(plist["CFBundlePackageType"], "APPL")
            self.assertEqual(plist["CFBundleIdentifier"], "io.github.gunjunlee.zombieguard")
            self.assertEqual(plist["CFBundleVersion"], "3.0.0")
            self.assertEqual(plist["CFBundleShortVersionString"], "3.0.0")
            icon = zf.read("ZombieGuard.app/Contents/Resources/" + plist["CFBundleIconFile"])
            self.assertTrue(icon.startswith(b"icns"))
            self.assertEqual(int.from_bytes(icon[4:8], "big"), len(icon))
            self.assertIs(plist["NSHighResolutionCapable"], True)
            self.assertEqual(zf.read(f"{base}/THIRD_PARTY.txt"), b"sample notices")
            self.assertEqual(zf.read(f"{base}/CREDITS.txt"), b"CREDITS.txt\n")
            workshop = json.loads(zf.read(f"{base}/workshop.json"))
            self.assertEqual(workshop, {
                "publishedfileid": 12345,
                "agent_sha256": hashlib.sha256(AGENT).hexdigest(),
            })
            launch = zf.getinfo(f"{binaries}/szb-launch")
            self.assertEqual((launch.external_attr >> 16) & 0o777, 0o750)
            self.assertTrue((zf.getinfo(f"{binaries}/szb-probe").external_attr >> 16) & 0o111)
            self.assertNotIn(f"{base}/ZombieBuddy.jar", zf.namelist())
            self.assertNotIn(str(root), "\n".join(zf.namelist()))

    def test_local_mode_needs_no_published_id_and_stages_agent(self):
        root = self.fixture(id_text="0\n")
        zip_path, sha_path = self.run_package(root, system="Darwin", machine="arm64", local=True)
        stem = f"ZombieGuard-{VERSION}-macos-arm64-local"
        self.assertEqual(zip_path, root / "build" / "launcher" / f"{stem}.zip")
        self.assertEqual(sha_path, root / "build" / "launcher" / f"{stem}.zip.sha256")
        base = "ZombieGuard.app/Contents/Resources"
        with zipfile.ZipFile(zip_path) as zf:
            self.assertEqual(zf.read(f"{base}/ZombieBuddy.jar"), AGENT)
            self.assertEqual(zf.read(f"{base}/THIRD_PARTY.txt"), b"sample notices")
            self.assertEqual(json.loads(zf.read(f"{base}/workshop.json")), {
                "local": True,
                "agent_sha256": hashlib.sha256(AGENT).hexdigest(),
            })
            self.assertIn(f"{base}/launcher-ui.jar", zf.namelist())

    def test_cross_packages_select_each_target_and_mode(self):
        with mock.patch.dict(os.environ, {"CARGO_ENCODED_RUSTFLAGS": "flags", "SZB_UI_SHA256": "hash"}), \
                mock.patch.object(pathlib.Path, "is_dir", return_value=True), \
                mock.patch.object(pathlib.Path, "glob", return_value=[]), \
                mock.patch.object(pkg.subprocess, "run") as run, mock.patch.object(pkg, "package") as pack:
            list(pkg.cross_packages(True))
            self.assertEqual(run.call_count, 2)
            self.assertIn("+crt-static", run.call_args_list[0].kwargs["env"]["CARGO_ENCODED_RUSTFLAGS"])
            self.assertEqual(run.call_args_list[1].args[0][1], "zigbuild")
            self.assertEqual([c.kwargs["target"] for c in pack.call_args_list], [
                "x86_64-pc-windows-gnullvm", "aarch64-pc-windows-gnullvm",
                "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"])
            self.assertTrue(all(c.kwargs["local"] for c in pack.call_args_list))

    def test_non_macos_root_folder_and_windows_exe(self):
        root = self.fixture(system="Windows", id_text=None)
        zip_path, _ = self.run_package(root, system="Windows", machine="AMD64", local=True)
        stem = f"ZombieGuard-{VERSION}-windows-x86_64-local"
        self.assertEqual(zip_path.name, f"{stem}.zip")
        names = self.names(zip_path)
        self.assertIn(f"{stem}/ZombieGuard.exe", names)
        self.assertIn(f"{stem}/szb-probe.exe", names)
        self.assertIn(f"{stem}/szb-scan.exe", names)
        self.assertIn(f"{stem}/szb-scan-worker.exe", names)
        self.assertIn(f"{stem}/launcher-ui.jar", names)
        self.assertIn(f"{stem}/ZombieBuddy.jar", names)
        self.assertIn(f"{stem}/checks/check_game.py", names)
        self.assertIn(f"{stem}/checks/world/LoadingClick.class", names)
        self.assertIn(f"{stem}/checks/world/driver/42/media/lua/client/ZGSaveTest.lua", names)
        self.assertIn(f"{stem}/checks/zbspec/LICENSE-ZBSpec.txt", names)
        self.assertIn(f"{stem}/doc/PLAY.md", names)
        self.assertNotIn(f"{stem}/Info.plist", names)
        self.assertFalse(any(n.startswith("ZombieGuard.app/") for n in names))

    def test_auto_check_runs_extracted_zip_and_propagates_blocked(self):
        for system, platform, name in (("Windows", "win32", "ZombieGuard.exe"),
                                       ("Darwin", "darwin", "szb-launch"), ("Linux", "linux", "ZombieGuard")):
            archive, digest = self.run_package(self.fixture(system), system=system, local=True)

            def run(args):
                python, isolated, script = args
                self.assertEqual((python, isolated), (sys.executable, "-I"))
                self.assertEqual(script.read_bytes(), b"test")
                folder = script.parent.parent
                binary = (folder.with_name("MacOS") if platform == "darwin" else folder) / name
                self.assertTrue(binary.is_file())
                if platform != "win32":
                    self.assertTrue(os.access(binary, os.X_OK))
                return subprocess.CompletedProcess(args, 78)

            with self.subTest(system=system), mock.patch.object(sys, "platform", platform), \
                    mock.patch.object(subprocess, "run", side_effect=run) as check:
                self.assertEqual(pkg.check_local(archive, digest), 78)
                self.assertFalse(check.call_args.args[0][-1].exists())
                archive.write_bytes(b"changed")
                with self.assertRaises(pkg.PackageError):
                    pkg.check_local(archive, digest)
                check.assert_called_once()

    def test_linux_test_bundle_only_includes_reviewed_inputs(self):
        root = self.fixture(system="Linux")
        (root / "tests/render/42/private.log").write_text("private")
        zip_path, _ = self.run_package(root, system="Linux", machine="x86_64", local=True)
        names = self.names(zip_path)
        self.assertIn(f"{zip_path.stem}/ZombieGuard", names)
        self.assertIn(f"{zip_path.stem}/checks/render/42/media/lua/client/SZBRenderTest.lua", names)
        self.assertFalse(any("private.log" in name for name in names))
        (root / "tests/check_game.py").unlink()
        with self.assertRaises(pkg.PackageError):
            pkg.package(root, system="Linux", machine="x86_64", local=True)

    def test_production_id_and_release_inputs_fail_closed(self):
        cases = [("0\n", "0"), ("3619862853\n", "upstream"), ("abc\n", "decimal"), ("", "decimal")]
        for text, expected in cases:
            with self.subTest(id=text):
                root = self.fixture(id_text=text)
                with mock.patch.object(pkg.subprocess, "run") as run:
                    with self.assertRaisesRegex(pkg.PackageError, expected):
                        pkg.package(root=root, system="Darwin", machine="arm64")
                run.assert_not_called()
                self.assertFalse((root / "build" / "launcher").exists())

        for kind in ("missing", "empty", "symlink"):
            with self.subTest(binary=kind):
                root = self.fixture()
                binary = root / "runtime" / "target" / "release" / "szb-probe"
                if kind == "missing":
                    binary.unlink()
                elif kind == "empty":
                    binary.write_bytes(b"")
                else:
                    target = root / "real-binary"
                    target.write_bytes(b"x")
                    binary.unlink()
                    binary.symlink_to(target)
                with self.assertRaises(pkg.PackageError):
                    pkg.package(root=root, system="Darwin", machine="arm64")

    def test_check_failure_and_missing_inputs(self):
        root = self.fixture()
        with mock.patch.object(
            pkg.subprocess, "run",
            return_value=subprocess.CompletedProcess([], 1),
        ):
            with self.assertRaisesRegex(pkg.PackageError, "workshop_meta.py --check failed"):
                pkg.package(root=root, system="Darwin", machine="arm64")
        self.assertFalse((root / "build" / "launcher").exists())

        root = self.fixture()
        (root / "build" / "workshop" / "Contents" / "mods" / "ZombieBuddy" / "libs" / "ZombieBuddy.jar").unlink()
        with mock.patch.object(
            pkg.subprocess, "run",
            return_value=subprocess.CompletedProcess([], 0),
        ):
            with self.assertRaisesRegex(pkg.PackageError, "staged agent JAR"):
                pkg.package(root=root, system="Darwin", machine="arm64")

        root = self.fixture()
        (root / "build" / "launcher-ui.jar").unlink()
        with mock.patch.object(pkg.subprocess, "run") as run:
            with self.assertRaisesRegex(pkg.PackageError, "launcher-ui.jar"):
                pkg.package(root=root, system="Darwin", machine="arm64")
        run.assert_not_called()

    def test_missing_notices_stop_packaging(self):
        root = self.fixture()
        with mock.patch.object(pkg.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), \
             mock.patch.object(pkg.launcher_notices, "collect", side_effect=ValueError("missing license")):
            with self.assertRaisesRegex(pkg.PackageError, "missing license"):
                pkg.package(root=root, local=True)
        self.assertFalse((root / "build/launcher").exists())

    def test_notices_use_locked_sources_and_reject_missing_text(self):
        root = self.fixture()
        crate = root / "yara-x"
        crate.mkdir()
        meta = {"resolve": {"root": "app"}, "packages": [
            {"id": "app"}, {"id": "yara", "name": "yara-x", "version": "1.25.0",
                             "license": "BSD-3-Clause", "manifest_path": str(crate / "Cargo.toml")}]}
        rev = "ae2d36586f36726d268d634437ec23c701d941f2"
        (crate / ".cargo_vcs_info.json").write_text(json.dumps({"git": {"sha1": rev}}))
        text = pkg.launcher_notices.render(ROOT, meta)
        self.assertIn(b"yara-x 1.25.0", text)
        self.assertIn(b"Copyright (c) 2024. The YARA-X Authors", text)
        self.assertNotIn(str(root).encode(), text)
        (crate / ".cargo_vcs_info.json").unlink()
        with self.assertRaisesRegex(ValueError, "missing license"):
            pkg.launcher_notices.render(ROOT, meta)
        (crate / "LICENSE").write_text("  ")
        with self.assertRaisesRegex(ValueError, "Empty"):
            pkg.launcher_notices.render(ROOT, meta)
        (crate / "LICENSE").write_text("example license")
        (crate / "NOTICE").write_text("example notice")
        text = pkg.launcher_notices.render(ROOT, meta)
        self.assertIn(b"example license", text)
        self.assertIn(b"example notice", text)


if __name__ == "__main__":
    unittest.main()
