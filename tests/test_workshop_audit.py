import importlib.util
import io
import pathlib
import sys
import tempfile
import unittest
import zipfile
from unittest import mock

sys.dont_write_bytecode = True
SCRIPT = pathlib.Path(__file__).resolve().parent.parent / "scripts" / "workshop_audit.py"
spec = importlib.util.spec_from_file_location("workshop_audit", SCRIPT)
audit = importlib.util.module_from_spec(spec)
assert spec.loader is not None
spec.loader.exec_module(audit)

PACKAGE = "me/zed_0xff/zombie_buddy/"
MANIFEST = (
    "Manifest-Version: 1.0\n"
    "Premain-Class: me.zed_0xff.zombie_buddy.Agent\n"
    "Can-Redefine-Classes: true\nCan-Retransform-Classes: true\n"
    "Implementation-Version: test-1.0\n"
)


class WorkshopAuditTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = pathlib.Path(self.temp.name).resolve()
        self.version = "test-1.0"
        self.sources = {
            "authors.json": b'{"authors":[]}\n',
            "42/icon_beta_128.png": b"\x89PNG\r\n\x1a\nicon",
            "LICENSE.txt": b"MIT test license\n",
            "CREDITS.txt": b"fixture credits",
        }
        (self.root / "java").mkdir()
        (self.root / "java" / "VERSION").write_text(self.version + "\n", encoding="utf-8")
        for rel, data in self.sources.items():
            path = self.root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        patcher = mock.patch.object(audit, "ROOT", self.root)
        patcher.start()
        self.addCleanup(patcher.stop)

    def patches_jar(self, extra=None):
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as jar:
            jar.writestr("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\n")
            jar.writestr(PACKAGE + "patches/Patch_Test.class", b"patch")
            for name, data in (extra or {}).items():
                jar.writestr(name, data)
        return buf.getvalue()

    def write_jar(self, *, manifest=MANIFEST, extra=None, omit=(), patch_extra=None):
        entries = {
            "META-INF/MANIFEST.MF": manifest,
            PACKAGE + "Agent.class": b"agent",
            PACKAGE + "SandboxGuard.class": b"sandbox",
            PACKAGE + "Loader.class": b"loader",
            "authors.json": self.sources["authors.json"],
            "zb_icon.png": self.sources["42/icon_beta_128.png"],
            "META-INF/LICENSE-ZombieBuddy.txt": self.sources["LICENSE.txt"],
            "META-INF/CREDITS.txt": self.sources["CREDITS.txt"],
            "META-INF/LICENSE": b"Apache",
            "META-INF/LICENSE.md": b"MIT",
            "META-INF/NOTICE": b"notice",
            "META-INF/licenses/ASM": b"BSD",
            "patches.jar": self.patches_jar(patch_extra),
        }
        for name in omit:
            entries.pop(name)
        entries.update(extra or {})
        path = self.root / "fixture.jar"
        with zipfile.ZipFile(path, "w") as jar:
            for name, data in entries.items():
                jar.writestr(name, data)
        return path

    def test_good_synthetic_jar_passes(self):
        self.assertIsNone(audit.audit_jar(self.write_jar()))

    def test_missing_or_mismatched_notice_and_resources_rejected(self):
        for name in (
            "META-INF/LICENSE-ZombieBuddy.txt",
            "META-INF/CREDITS.txt",
            "META-INF/NOTICE",
            "META-INF/LICENSE",
            "META-INF/LICENSE.md",
            "META-INF/licenses/ASM",
            "authors.json",
            "zb_icon.png",
        ):
            with self.subTest(missing=name):
                with self.assertRaises((KeyError, ValueError)):
                    audit.audit_jar(self.write_jar(omit={name}))
        for name, data in (
            ("META-INF/LICENSE-ZombieBuddy.txt", b"wrong notice\n"),
            ("zb_icon.png", b"wrong icon"),
            ("authors.json", b"wrong authors"),
        ):
            with self.subTest(mismatch=name):
                with self.assertRaisesRegex(ValueError, "Stale resource"):
                    audit.audit_jar(self.write_jar(extra={name: data}))

    def test_wrong_premain_class_rejected(self):
        manifest = MANIFEST.replace("me.zed_0xff.zombie_buddy.Agent", "evil.Agent")
        with self.assertRaisesRegex(ValueError, "Unexpected Premain-Class"):
            audit.audit_jar(self.write_jar(manifest=manifest))

    def test_unexpected_game_classes_dlls_and_nested_content_rejected(self):
        for manifest in (MANIFEST + "Class-Path: other.jar\n", MANIFEST.replace("true", "false")):
            with self.assertRaises(ValueError):
                audit.audit_jar(self.write_jar(manifest=manifest))
        cases = (
            ("unknown service", {"META-INF/services/extra": b"unexpected"}, None),
            ("outer game class", {"zombie/core/Core.class": b"game"}, None),
            ("outer dll", {"win32-x86/attach_hotspot_windows.dll": b"MZ"}, None),
            ("nested game class", {}, {"zombie/core/Core.class": b"game"}),
            ("multiplayer checksum patch", {}, {PACKAGE + "patches/Patch_NetChecksum.class": b"patch"}),
            ("nested dll", {}, {"win32-aarch64/attach_hotspot_windows.dll": b"MZ"}),
            ("nested resource", {}, {"mods/ZombieBuddy/42/mod.info": b"name=x\n"}),
        )
        for label, extra, patch_extra in cases:
            with self.subTest(case=label):
                with self.assertRaisesRegex(ValueError, "Unexpected JAR entry"):
                    audit.audit_jar(self.write_jar(extra=extra, patch_extra=patch_extra))


if __name__ == "__main__":
    unittest.main()
