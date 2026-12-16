import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1] / "scripts"), *sys.path]):
    import release


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.archive = self.base / "ZombieGuard-1.2.3-windows-x86_64.zip"
        self.config = {"publishedfileid": 123, "agent_sha256": "a" * 64}
        self.make_package()

    def make_package(self, extra=None):
        with ZipFile(self.archive, "w") as z:
            for name in ("ZombieGuard.exe", "szb-probe.exe", "szb-scan.exe", "szb-scan-worker.exe", "launcher-ui.jar",
                         "LICENSE.txt", "CREDITS.txt", "doc/PLAY.md", "SECURITY.md", "THIRD_PARTY.txt"):
                z.writestr(f"{self.archive.stem}/{name}", b"test")
            z.writestr(f"{self.archive.stem}/workshop.json", json.dumps(self.config))
            if extra:
                z.writestr(extra, b"private")
        self.checksum()

    def checksum(self):
        digest = hashlib.sha256(self.archive.read_bytes()).hexdigest()
        self.archive.with_suffix(".zip.sha256").write_text(f"{digest}  {self.archive.name}\n")

    def assets(self):
        return release.assets([self.archive], "1.2.3", "123", "a" * 64)

    def test_only_matching_production_assets(self):
        self.assertEqual(len(self.assets()), 3)
        for key, value in [("publishedfileid", 456), ("agent_sha256", "b" * 64)]:
            with patch.dict(self.config, {key: value}):
                self.make_package()
                with self.assertRaises(ValueError):
                    self.assets()
        self.make_package("profile/Saves/players.db")
        with self.assertRaises(ValueError):
            self.assets()
        self.make_package()
        self.archive.write_bytes(b"changed")
        with self.assertRaises(ValueError):
            self.assets()

    def test_mac_bundle_layout_requires_signature_resources(self):
        self.archive = self.base / "ZombieGuard-1.2.3-macos-arm64.zip"
        base = "ZombieGuard.app/Contents"
        with ZipFile(self.archive, "w") as z:
            for name in ("szb-launch", "szb-probe", "szb-scan"):
                z.writestr(f"{base}/MacOS/{name}", b"binary")
            z.writestr(f"{base}/Info.plist", b"plist")
            for name in ("ZombieGuard.icns", "launcher-ui.jar", "LICENSE.txt", "CREDITS.txt",
                         "doc/PLAY.md", "SECURITY.md", "THIRD_PARTY.txt"):
                z.writestr(f"{base}/Resources/{name}", b"test")
            z.writestr(f"{base}/Resources/workshop.json", json.dumps(self.config))
        self.checksum()
        with self.assertRaises(ValueError):
            self.assets()
        with ZipFile(self.archive, "a") as z:
            z.writestr(f"{base}/_CodeSignature/CodeResources", b"signature")
            z.writestr(f"{base}/CodeResources", b"ticket")
        self.checksum()
        self.assertEqual(len(self.assets()), 3)

    def test_public_guide_is_required_and_hashed(self):
        guide = release.ROOT / "doc/ZombieGuard-Modding.md"
        self.assertEqual(self.assets()[guide], hashlib.sha256(guide.read_bytes()).hexdigest())
        with patch.object(release.workshop, "read", return_value=b""), self.assertRaises(ValueError):
            self.assets()

    def test_draft_requires_exact_remote_digests(self):
        files = self.assets()
        remote = {"id": 7, "tag_name": "v1.2.3", "draft": True,
                  "assets": [{"name": p.name, "digest": "sha256:" + h} for p, h in files.items()]}
        with patch.object(release, "gh", side_effect=lambda *args: json.dumps(remote)):
            self.assertEqual(release.draft("v1.2.3", files), 7)
            for change in ({"draft": False}, {"assets": []}, {"tag_name": "v2"}):
                with patch.dict(remote, change), self.assertRaises(ValueError):
                    release.draft("v1.2.3", files)
            remote["assets"][0]["digest"] = "sha256:bad"
            with self.assertRaises(ValueError):
                release.draft("v1.2.3", files)

    def test_wait_for_actual_subscription(self):
        payload = {Path("mods/ZombieBuddy/libs/ZombieBuddy.jar"): b"new"}
        with self.assertRaises(TimeoutError):
            release.wait_for_files(self.base, payload, timeout=0)
        path = self.base / next(iter(payload))
        path.parent.mkdir(parents=True)
        path.write_bytes(b"old")
        with self.assertRaises(TimeoutError):
            release.wait_for_files(self.base, payload, timeout=0)
        path.write_bytes(b"new")
        release.wait_for_files(self.base, payload, timeout=0)

    def test_publish_order_and_resume(self):
        from argparse import Namespace
        args = Namespace(publish=True, account="fixture", steamcmd="steamcmd", update="123", subscription=self.base)
        files = self.assets()
        events = []
        def github(*cmd):
            events.append("create" if cmd[0] == "release" else "publish")
            if cmd[0] == "release":
                self.assertIn("--draft", cmd)
                guide = release.ROOT / "doc/ZombieGuard-Modding.md"
                self.assertIn(str(guide), cmd)
                self.assertIn(f"{files[guide]}  {guide.name}", cmd[cmd.index("--notes") + 1])
                self.assertIn("github.com/gunjunlee/ZombieGuard-Releases", cmd)
            else:
                self.assertIn("draft=false", cmd)
            return ""
        with patch.object(release, "lookup", return_value=""), patch.object(release, "gh", side_effect=github), \
             patch.object(release, "draft", side_effect=lambda *_: events.append("verify") or 7), \
             patch.object(release.subprocess, "run", side_effect=lambda *a, **kw: events.append("steam")), \
             patch.object(release, "wait_for_files", side_effect=lambda *_: events.append("sync")):
            release.publish(args, files, "v1.2.3", {})
            self.assertEqual(events, ["create", "verify", "steam", "sync", "verify", "publish"])
            events.clear()
            args.publish = False
            release.publish(args, files, "v1.2.3", {})
            self.assertEqual(events, ["verify", "sync", "verify", "publish"])
            events.clear()
            with patch.object(release, "wait_for_files", side_effect=TimeoutError), self.assertRaises(TimeoutError):
                release.publish(args, files, "v1.2.3", {})
            self.assertEqual(events, ["verify"])

    def test_dry_run_never_contacts_steam_or_github(self):
        with patch.object(sys, "argv", ["release.py", "--update", "123", str(self.archive)]), \
             patch.object(release, "read_workshop_id", return_value=123), \
             patch.object(release, "read_version", return_value="1.2.3"), \
             patch.object(release.workshop, "check"), \
             patch.object(release, "sha256_file", return_value="a" * 64), \
             patch.object(release, "assets", return_value={}), \
             patch.object(release, "publish") as publish:
            release.main()
            publish.assert_not_called()
