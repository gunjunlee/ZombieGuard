import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPTS = ROOT / "scripts"
PREPARE = SCRIPTS / "prepare_workshop.py"
META = SCRIPTS / "workshop_meta.py"
UPLOAD = SCRIPTS / "upload_workshop.py"
AUDIT_STUB = "def audit_jar(path):\n    pass\n"
STEAMCMD_STUB = '''#!/usr/bin/env python3
import json, os, pathlib, sys

argv = sys.argv[1:]
pathlib.Path(os.environ["STEAMCMD_LOG"]).write_text(
    json.dumps({"argv": argv, "cwd": os.getcwd()}), encoding="utf-8"
)
if "+workshop_build_item" in argv:
    vdf = pathlib.Path(argv[argv.index("+workshop_build_item") + 1])
    text = vdf.read_text(encoding="utf-8")
    if '"publishedfileid" "0"' in text:
        assigned = os.environ.get("STEAMCMD_ASSIGNED_ID", "555555555")
        text = text.replace('"publishedfileid" "0"',
                            '"publishedfileid" "' + assigned + '"', 1)
        vdf.write_text(text, encoding="utf-8")
'''
PNG = b"\x89PNG\r\n\x1a\nfixture"
VERSION = "3.0.0-test"
TITLE = "ZombieBuddy Test Title"
DESCRIPTION = "ZombieBuddy by Andrey Zaikin (MIT) GitHub zed-0xff/ZombieBuddy"
UPSTREAM = "3619862853"

FILES = {
    "42/mod.info": (
        "name=ZombieBuddy\n"
        "id=ZombieBuddy\n"
        "poster=icon_beta_256.png\n"
        "icon=icon_beta_128.png\n"
        "javaJarFile=../libs/ZombieBuddy.jar\n"
        "javaPkgName=me.zed_0xff.zombie_buddy\n"
    ).encode(),
    "42/icon_beta_128.png": PNG + b"128",
    "42/icon_beta_256.png": PNG + b"256",
    "42/icon_128.png": b"unlisted icon",
    "42/icon_256.png": b"unlisted icon",
    "42/media/lua/client/ZombieBuddy.lua": b"-- fixture client\n",
    "42/media/lua/client/ZombieBuddy_Options.lua": b"-- fixture options\n",
    "42/media/lua/client/Unlisted.lua": b"-- unlisted lua\n",
    "common/media/lua/shared/Translate/EN/UI.json": b'{"UI_ZB_Test":"Test"}\n',
    "common/media/lua/shared/Translate/EN/UI_EN.txt": b"unlisted translation\n",
    "LICENSE.txt": b"Fixture license\n",
    "CREDITS.txt": b"Fixture credits\n",
    "java/VERSION": (VERSION + "\n").encode(),
    "java/build/jdk25/libs/ZombieBuddy.jar": b"fixture-agent-jar",
    "java/build/jdk25/libs/Other.jar": b"unlisted-jar",
    "workshop/title.txt": (TITLE + "\n").encode(),
    "workshop/description.ko.txt": ("한국어 " + DESCRIPTION + "\n").encode(),
    "workshop/description.en.txt": (DESCRIPTION + "\n").encode(),
}

STAGED = {
    "42/mod.info": FILES["42/mod.info"],
    "42/icon_beta_128.png": FILES["42/icon_beta_128.png"],
    "42/icon_beta_256.png": FILES["42/icon_beta_256.png"],
    "42/media/lua/client/ZombieBuddy.lua": FILES["42/media/lua/client/ZombieBuddy.lua"],
    "42/media/lua/client/ZombieBuddy_Options.lua": FILES["42/media/lua/client/ZombieBuddy_Options.lua"],
    "common/media/lua/shared/Translate/EN/UI.json": FILES["common/media/lua/shared/Translate/EN/UI.json"],
    "LICENSE.txt": FILES["LICENSE.txt"],
    "CREDITS.txt": FILES["CREDITS.txt"],
    "libs/ZombieBuddy.jar": FILES["java/build/jdk25/libs/ZombieBuddy.jar"],
}


class PrepareWorkshopTests(unittest.TestCase):
    def make_root(self, item_id="0\n"):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = pathlib.Path(tmp.name).resolve()
        scripts = root / "scripts"
        scripts.mkdir()
        shutil.copy2(PREPARE, scripts / "prepare_workshop.py")
        shutil.copy2(META, scripts / "workshop_meta.py")
        shutil.copy2(UPLOAD, scripts / "upload_workshop.py")
        (scripts / "workshop_audit.py").write_text(AUDIT_STUB, encoding="utf-8")
        for rel, data in FILES.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        (root / "workshop" / "item_id.txt").write_text(item_id, encoding="utf-8")
        return root

    def run_cli(self, root, script, *args, extra_env=None):
        env = os.environ.copy()
        env["PYTHONDONTWRITEBYTECODE"] = "1"
        env.update(extra_env or {})
        return subprocess.run(
            [sys.executable, f"scripts/{script}", *args],
            cwd=root,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )

    def prepared(self, item_id="0\n"):
        root = self.make_root(item_id)
        proc = self.run_cli(root, "prepare_workshop.py")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        return root

    def vdf_values(self, text):
        return dict(re.findall(r'^\s*"([^"]+)"\s+"((?:\\.|[^"\\])*)"\s*$', text, re.M))

    def staged_root(self, root):
        return root / "build" / "workshop" / "Contents" / "mods" / "ZombieBuddy"

    def test_descriptions_are_separate_and_versioned(self):
        root = self.prepared()
        for lang, body in (("ko", "한국어 " + DESCRIPTION), ("en", DESCRIPTION)):
            result = self.run_cli(root, "workshop_meta.py", "--description", lang)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, f"ZombieGuard {VERSION}\n\n{body}\n")

    def test_no_staging_without_workshop_credit(self):
        root = self.make_root()
        (root / "workshop/description.ko.txt").write_text("ZombieBuddy", encoding="utf-8")
        result = self.run_cli(root, "prepare_workshop.py")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Missing ZombieBuddy author", result.stderr)
        self.assertFalse(self.staged_root(root).exists())

    def test_prepare_happy_path_stages_allowlist_and_private_vdf(self):
        root = self.prepared()

        staged = self.staged_root(root)
        actual = {
            path.relative_to(staged).as_posix()
            for path in staged.rglob("*")
            if path.is_file()
        }
        self.assertEqual(actual, set(STAGED))
        for rel, data in STAGED.items():
            self.assertEqual((staged / rel).read_bytes(), data, rel)
        self.assertFalse((root / "build" / "workshop" / "Contents" / "mods" / "Other").exists())

        self.assertEqual(
            (root / "build" / "workshop" / "preview.png").read_bytes(),
            FILES["42/icon_beta_256.png"],
        )
        self.assertEqual(
            (root / "build" / "workshop" / "workshop.txt").read_bytes(), b"id=0\n"
        )
        vdf_path = root / "build" / "workshop" / "zombiebuddy.vdf"
        text = vdf_path.read_text(encoding="utf-8")
        values = self.vdf_values(text)
        self.assertIn('"workshopitem"', text)
        self.assertEqual(values["appid"], "108600")
        self.assertEqual(values["publishedfileid"], "0")
        self.assertEqual(values["visibility"], "2")
        self.assertEqual(
            values["contentfolder"], str(root / "build" / "workshop" / "Contents")
        )
        self.assertEqual(
            values["previewfile"], str(root / "build" / "workshop" / "preview.png")
        )
        self.assertEqual(values["title"], TITLE)
        self.assertEqual(values["description"], f"ZombieGuard {VERSION}\n\n{DESCRIPTION}")
        self.assertEqual(values["changenote"], VERSION)

        check = self.run_cli(root, "workshop_meta.py", "--check")
        self.assertEqual(check.returncode, 0, check.stderr)

    def test_meta_check_rejects_missing_changed_and_extra_local_files(self):
        for kind in ("missing", "changed", "extra"):
            with self.subTest(kind=kind):
                root = self.prepared()
                staged = self.staged_root(root)
                if kind == "missing":
                    (staged / "LICENSE.txt").unlink()
                elif kind == "changed":
                    (staged / "42/media/lua/client/ZombieBuddy.lua").write_bytes(b"changed")
                else:
                    (staged / "foreign.txt").write_text("foreign", encoding="utf-8")
                check = self.run_cli(root, "workshop_meta.py", "--check")
                self.assertNotEqual(check.returncode, 0)
                self.assertIn("workshop_meta:", check.stderr)

    def test_upstream_workshop_id_is_refused_before_staging(self):
        root = self.make_root(UPSTREAM + "\n")
        proc = self.run_cli(root, "prepare_workshop.py")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn(UPSTREAM, proc.stderr)
        self.assertFalse((root / "build" / "workshop").exists())

    def test_update_uses_item_id_and_omits_visibility(self):
        root = self.prepared("987654321\n")
        vdf_path = root / "build" / "workshop" / "zombiebuddy.vdf"
        text = vdf_path.read_text(encoding="utf-8")
        values = self.vdf_values(text)
        self.assertEqual(values["publishedfileid"], "987654321")
        self.assertNotIn('"visibility"', text)
        self.assertNotIn("visibility", values)
        self.assertEqual(
            (root / "build" / "workshop" / "workshop.txt").read_bytes(),
            b"id=987654321\n",
        )
        self.assertEqual(
            values["contentfolder"], str(root / "build" / "workshop" / "Contents")
        )
        self.assertEqual(
            values["previewfile"], str(root / "build" / "workshop" / "preview.png")
        )
        self.assertEqual(values["title"], TITLE)
        self.assertEqual(values["description"], f"ZombieGuard {VERSION}\n\n{DESCRIPTION}")
        self.assertEqual(values["changenote"], VERSION)

    def test_steam_assigned_vdf_id_is_not_overwritten_or_cleared(self):
        root = self.prepared()
        vdf_path = root / "build" / "workshop" / "zombiebuddy.vdf"
        assigned = "777777777"
        text = vdf_path.read_text(encoding="utf-8").replace(
            '"publishedfileid" "0"', f'"publishedfileid" "{assigned}"'
        )
        vdf_path.write_text(text, encoding="utf-8")
        before = vdf_path.read_bytes()

        proc = self.run_cli(root, "prepare_workshop.py")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn(assigned, proc.stderr)
        self.assertEqual(vdf_path.read_bytes(), before)

        proc = self.run_cli(root, "prepare_workshop.py", "--clear")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn(assigned, proc.stderr)
        self.assertEqual(vdf_path.read_bytes(), before)
        self.assertTrue((self.staged_root(root) / "42/mod.info").is_file())

        (root / "workshop" / "item_id.txt").write_text(assigned + "\n", encoding="utf-8")
        proc = self.run_cli(root, "prepare_workshop.py")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        values = self.vdf_values(vdf_path.read_text(encoding="utf-8"))
        self.assertEqual(values["publishedfileid"], assigned)
        self.assertNotIn("visibility", values)

    def test_clear_rejects_symlinks_and_foreign_entries(self):
        # Symlinked stage root must not be followed or removed.
        root = self.make_root()
        target = root / "outside"
        target.mkdir()
        sentinel = target / "keep.txt"
        sentinel.write_text("keep", encoding="utf-8")
        build = root / "build"
        build.mkdir()
        (build / "workshop").symlink_to(target, target_is_directory=True)
        proc = self.run_cli(root, "prepare_workshop.py", "--clear")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("symlink", proc.stderr)
        self.assertTrue((build / "workshop").is_symlink())
        self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep")

        # A foreign file must block clearing and remain untouched.
        root = self.prepared()
        foreign = root / "build" / "workshop" / "foreign.txt"
        foreign.write_text("keep", encoding="utf-8")
        proc = self.run_cli(root, "prepare_workshop.py", "--clear")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("foreign", proc.stderr)
        self.assertTrue(foreign.is_file())
        self.assertTrue((self.staged_root(root) / "42/mod.info").is_file())

        # A nested symlink is rejected too.
        root = self.prepared()
        target = root / "outside.txt"
        target.write_text("keep", encoding="utf-8")
        link = self.staged_root(root) / "link"
        link.symlink_to(target)
        proc = self.run_cli(root, "prepare_workshop.py", "--clear")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("symlink", proc.stderr)
        self.assertTrue(link.is_symlink())
        self.assertEqual(target.read_text(encoding="utf-8"), "keep")

    def test_safe_clear_removes_only_staged_output(self):
        root = self.prepared()
        source_before = {rel: (root / rel).read_bytes() for rel in FILES}
        proc = self.run_cli(root, "prepare_workshop.py", "--clear")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertFalse((root / "build" / "workshop").exists())
        for rel, data in source_before.items():
            self.assertEqual((root / rel).read_bytes(), data, rel)
        self.assertEqual(
            (root / "workshop" / "item_id.txt").read_text(encoding="utf-8"), "0\n"
        )
        again = self.run_cli(root, "prepare_workshop.py", "--clear")
        self.assertEqual(again.returncode, 0, again.stderr)

    def fake_steamcmd(self, root, assigned="555555555"):
        program = root / "fake-steamcmd"
        program.write_text(STEAMCMD_STUB, encoding="utf-8")
        program.chmod(0o755)
        log = root / "steamcmd-call.json"
        env = {"STEAMCMD_LOG": str(log), "STEAMCMD_ASSIGNED_ID": assigned}
        return program, log, env

    def test_upload_dry_run_never_calls_steamcmd(self):
        root = self.prepared()
        program, log, env = self.fake_steamcmd(root)
        for args in ((), ("--steamcmd", str(program), "--account", "tester")):
            with self.subTest(args=args):
                proc = self.run_cli(root, "upload_workshop.py", *args, extra_env=env)
                self.assertEqual(proc.returncode, 0, proc.stderr)
                self.assertIn("Dry run only", proc.stdout)
                self.assertFalse(log.exists())

    def test_upload_invalid_targets_fail_without_calling_steamcmd(self):
        cases = [
            ("existing", "123456789\n", ["--create-private"]),
            ("existing", "123456789\n", ["--update", "999999999"]),
            ("existing", "123456789\n", ["--update"]),
            ("new", "0\n", ["--update", "123456789"]),
            ("missing-login", "123456789\n", ["--update", "123456789"]),
        ]
        for name, item_id, target in cases:
            with self.subTest(case=name):
                root = self.prepared(item_id)
                program, log, env = self.fake_steamcmd(root)
                args = list(target)
                if name != "missing-login":
                    args = ["--steamcmd", str(program), "--account", "tester", *args]
                proc = self.run_cli(root, "upload_workshop.py", *args, extra_env=env)
                self.assertNotEqual(proc.returncode, 0)
                self.assertFalse(log.exists())

    def test_create_rejects_invalid_steamcmd_response(self):
        for assigned in ("0", UPSTREAM, str(2**64)):
            with self.subTest(assigned=assigned):
                root = self.prepared()
                program, log, env = self.fake_steamcmd(root, assigned=assigned)
                proc = self.run_cli(root, "upload_workshop.py", "--steamcmd", str(program),
                                    "--account", "tester", "--create-private", extra_env=env)
                self.assertTrue(log.exists())
                self.assertNotEqual(proc.returncode, 0)

    def test_upload_valid_create_and_update_use_fake_steamcmd_only(self):
        for mode in ("create", "update"):
            with self.subTest(mode=mode):
                if mode == "create":
                    root = self.prepared()
                    target = ["--create-private"]
                    assigned = "555555555"
                else:
                    root = self.prepared("123456789\n")
                    target = ["--update", "123456789"]
                    assigned = "123456789"
                program, log, env = self.fake_steamcmd(root, assigned=assigned)
                proc = self.run_cli(
                    root, "upload_workshop.py", "--steamcmd", str(program),
                    "--account", "tester", *target, extra_env=env,
                )
                self.assertEqual(proc.returncode, 0, proc.stderr)
                record = json.loads(log.read_text(encoding="utf-8"))
                self.assertEqual(record["argv"], [
                    "+login", "tester", "+workshop_build_item",
                    str(root / "build" / "workshop" / "zombiebuddy.vdf"), "+quit",
                ])
                self.assertEqual(record["cwd"], str(program.parent))
                if mode == "create":
                    self.assertIn("Verify ownership of " + assigned, proc.stdout)
                    self.assertIn(
                        '"publishedfileid" "' + assigned + '"',
                        (root / "build" / "workshop" / "zombiebuddy.vdf").read_text(encoding="utf-8"),
                    )


if __name__ == "__main__":
    unittest.main()
