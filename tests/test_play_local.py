import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "play-local.sh"
AGENT = "java/build/jdk25/libs/ZombieBuddy.jar"
STUB = """#!/usr/bin/env python3
import json, os, sys
with open(os.environ["PLAY_LOCAL_STUB_LOG"], "a", encoding="utf-8") as f:
    f.write(json.dumps({"args": sys.argv[1:], "cwd": os.getcwd()}) + "\\n")
raise SystemExit(int(os.environ.get("PLAY_LOCAL_STUB_RC", "0")))
"""


class PlayLocalTests(unittest.TestCase):
    def make_root(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = pathlib.Path(tmp.name)
        scripts = root / "scripts"
        scripts.mkdir()
        shutil.copy2(SCRIPT, scripts / "play-local.sh")
        (scripts / "play-local.sh").chmod(0o755)
        launcher = root / "runtime" / "target" / "debug" / "szb-launch"
        launcher.parent.mkdir(parents=True)
        launcher.write_text(STUB, encoding="utf-8")
        launcher.chmod(0o755)
        agent = root / AGENT
        agent.parent.mkdir(parents=True)
        agent.write_bytes(b"built agent")
        return root, root / "calls.jsonl"

    def run_script(self, root, log, *args, extra_env=None):
        env = os.environ.copy()
        env["PLAY_LOCAL_STUB_LOG"] = str(log)
        env.update(extra_env or {})
        return subprocess.run(
            [str(root / "scripts" / "play-local.sh"), *args],
            cwd=root,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )

    def calls(self, log):
        if not log.exists():
            return []
        return [json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()]

    def test_run_forwards_individual_mod_directories_and_warns(self):
        root, log = self.make_root()
        proc = self.run_script(root, log, "mods/A One", "mods/B")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn(".zombieguard/profile", proc.stderr)
        calls = self.calls(log)
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0]["args"], ["run", AGENT, "mods/A One", "mods/B"])
        self.assertEqual(pathlib.Path(calls[0]["cwd"]).resolve(), root.resolve())

    def test_smoke_and_check_modes(self):
        root, log = self.make_root()
        proc = self.run_script(root, log, "--smoke", "mod")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn("saves are temporary", proc.stderr)
        self.assertEqual(self.calls(log)[0]["args"], ["smoke", AGENT, "mod"])

        log.unlink()
        proc = self.run_script(root, log, "--check")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual([c["args"] for c in self.calls(log)], [["discover"], ["probe"]])
        self.assertNotIn("saves are temporary", proc.stderr)

    def test_missing_prereqs_fail_closed_without_building(self):
        cases = [
            ("runtime/target/debug/szb-launch", "cargo build --manifest-path runtime/Cargo.toml"),
            (AGENT, "java/gradlew -p java --no-daemon shadowJar"),
        ]
        for missing, instruction in cases:
            with self.subTest(missing=missing):
                root, log = self.make_root()
                (root / missing).unlink()
                fake_bin = root / "fake-bin"
                fake_bin.mkdir()
                marker = root / "build-called"
                for name in ("cargo", "gradlew"):
                    tool = fake_bin / name
                    tool.write_text(f"#!/bin/sh\n: > {marker}\n", encoding="utf-8")
                    tool.chmod(0o755)
                proc = self.run_script(
                    root, log, "--check",
                    extra_env={"PATH": f"{fake_bin}:{os.environ['PATH']}", "BUILD_MARKER": str(marker)},
                )
                self.assertEqual(proc.returncode, 78)
                self.assertIn(missing, proc.stderr)
                self.assertIn(instruction, proc.stderr)
                self.assertFalse(marker.exists())
                self.assertEqual(self.calls(log), [])

    def test_rejects_overrides_and_bad_usage(self):
        for args in (
            ["--exec"],
            ["--no-probe"],
            ["--java"],
            ["--policy", "x"],
            ["--smoke", "--check"],
            ["--check", "mod"],
            ["mod", "--smoke"],
        ):
            with self.subTest(args=args):
                root, log = self.make_root()
                proc = self.run_script(root, log, *args)
                self.assertEqual(proc.returncode, 2)
                self.assertIn("usage:", proc.stderr)
                self.assertEqual(self.calls(log), [])

    def test_stub_exit_status_is_propagated(self):
        root, log = self.make_root()
        proc = self.run_script(root, log, extra_env={"PLAY_LOCAL_STUB_RC": "7"})
        self.assertEqual(proc.returncode, 7)


if __name__ == "__main__":
    unittest.main()
