import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

spec = importlib.util.spec_from_file_location("check_game", Path(__file__).with_name("check_game.py"))
game = importlib.util.module_from_spec(spec)
spec.loader.exec_module(game)


class DesktopCheckTests(unittest.TestCase):
    good = [b'{"schema":"szb-probe/v1","result":"PASS"}', b"ready\n",
            game.LUA + b"ZBSPEC_RESULT 3/0/0/sp\r\n", game.LUA + b"SZB_RENDER frames=90\n"]

    def run_check(self, outputs, code=0):
        calls = [subprocess.CompletedProcess([], code, data, b"private path") for data in outputs]
        log = io.StringIO()
        with patch.object(subprocess, "run", side_effect=calls) as run, contextlib.redirect_stdout(log), \
                patch.object(game, "check_world", return_value=0) as world:
            result = game.check(Path("test executable"))
        self.assertEqual(world.call_count, int(result == 0))
        self.assertNotIn("private", log.getvalue())
        return result, [call.args[0][1] for call in run.call_args_list]

    def test_only_temporary_game_modes(self):
        self.assertEqual(self.run_check(self.good), (0, ["probe", "ready", "play-smoke", "render-test"]))
        self.assertEqual(self.run_check(self.good, 78), (78, ["probe"]))

    def test_rejects_incomplete_or_conflicting_evidence(self):
        for step, data in [(0, b"private"), (0, b'{"result":"FAIL"}'), (1, b""),
                           (2, self.good[2] * 2), (2, game.LUA + b"ZBSPEC_RESULT 2/1/0/sp"),
                           (3, b"SZB_RENDER frames=90"), (3, self.good[3] + b"UnsatisfiedLinkError")]:
            result, calls = self.run_check(self.good[:step] + [data])
            self.assertEqual(result, 1)
            self.assertEqual(len(calls), step + 1)

    def test_continue_requires_same_live_world_and_marked_item(self):
        state = ["NEW", "STATE 123 ZG-99 2.0", "STATE 123 ZG-99 2.2", "LIVE 180 120"]
        first = game.evidence(state, None)
        saved = ["CONTINUE 123", "STATE 123 ZG-99 2.3", "STATE 123 ZG-99 2.5", "LIVE 180 120"]
        self.assertEqual(game.evidence(saved, first), ("123", "ZG-99", 2.5))
        for old, new in [("123", "124"), ("ZG-99", "ZG-98"), ("2.3", "2.0"), ("2.5", "2.3"),
                         ("CONTINUE 123", "NEW"), ("180", "179"), ("120", "99")]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                game.evidence([line.replace(old, new) for line in saved], first)

    def test_no_existing_terms_decision_blocks_world_without_launch(self):
        with TemporaryDirectory() as tmp, patch.object(Path, "home", return_value=Path(tmp)), \
                patch.object(subprocess, "check_output") as discover:
            settings = Path(tmp) / ".zombieguard/profile/options.ini"
            settings.parent.mkdir(parents=True)
            for value in (b"", b"termsOfServiceVersion=0", b"termsOfServiceVersion=1\ntermsOfServiceVersion=2"):
                settings.write_bytes(value)
                self.assertEqual(game.check_world(Path("unused")), 78)
                self.assertEqual(settings.read_bytes(), value)
            discover.assert_not_called()

    def test_only_matching_local_agent_is_copied_and_original_stays_intact(self):
        with TemporaryDirectory() as tmp, patch.object(game, "HERE", Path(tmp)) as root:
            (root / "world").mkdir()
            (root / "world/LoadingClick.class").write_bytes(b"helper")
            source, copy = root / "ZombieBuddy.jar", root / "Test.jar"
            with ZipFile(source, "w") as jar:
                jar.writestr("META-INF/MANIFEST.MF", b"Premain-Class: me.zed_0xff.zombie_buddy.Agent\r\n")
                jar.writestr("original.class", b"original")
            agent = source.read_bytes()
            config = root / "workshop.json"
            digest = hashlib.sha256(agent).hexdigest()
            for bad in ({"publishedfileid": 1, "agent_sha256": digest},
                        {"local": True, "agent_sha256": "0" * 64}):
                config.write_text(json.dumps(bad))
                with self.assertRaises(ValueError):
                    game.make_test_agent(root, copy)
                self.assertFalse(copy.exists())
            config.write_text(json.dumps({"local": True, "agent_sha256": digest}))
            game.make_test_agent(root, copy)
            self.assertEqual(source.read_bytes(), agent)
            with ZipFile(copy) as jar:
                self.assertEqual(jar.read("META-INF/MANIFEST.MF"), b"Premain-Class: LoadingClick\r\n")
                self.assertEqual(jar.read("original.class"), b"original")
                self.assertEqual(jar.read("LoadingClick.class"), b"helper")
