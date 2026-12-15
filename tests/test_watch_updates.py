import importlib.util
import json
import pathlib
import tempfile
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "watch-updates.py"


def load_watch_updates():
    spec = importlib.util.spec_from_file_location("watch_updates", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


wu = load_watch_updates()


def baseline_state():
    return {
        "schema": "szb-maintenance-state/v1",
        "game_branches": {"pre-release": {"buildid": 27293603}, "public": {"buildid": 27379912}},
        "viewpoint_updated": 1797274661,
        "moogl_updated": 1797300974,
    }


class WatchUpdatesTests(unittest.TestCase):
    def test_checked_in_state_is_valid_numeric_snapshot(self):
        state = wu.load_state(ROOT / "maintenance-state.json")
        self.assertEqual(state["game_branches"]["public"], 27379912)
        self.assertIsInstance(state["viewpoint_updated"], int)
        self.assertEqual(state["moogl_updated"], 1797300974)

    def test_current_versions_reads_repo_pins(self):
        versions = wu.current_versions()
        self.assertEqual(versions["mxc-sdk"], "1.2.0")
        self.assertEqual(versions["yara-x"], "1.25.0")
        self.assertEqual(versions["zip"], "9.9.0")
        self.assertEqual(versions["byte-buddy"], "1.18.14")
        self.assertEqual(versions["asm-tree"], "9.10.1")
        self.assertEqual(versions["gson"], "2.14.0")
        self.assertEqual(versions["bouncycastle"], "1.86")


    def test_current_versions_reads_zip_inline_table_without_fallback(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            (root / "runtime").mkdir()
            (root / "java").mkdir()
            (root / "java" / "build.gradle").write_text("", encoding="utf-8")
            (root / "runtime" / "Cargo.toml").write_text(
                'mxc-sdk = "=1.2.0"\nyara-x = "=1.25.0"\n'
                'zip = { default-features = false, version = "9.9.0" }\n',
                encoding="utf-8",
            )
            self.assertEqual(wu.current_versions(root)["zip"], "9.9.0")
            (root / "runtime" / "Cargo.toml").write_text(
                'zip = "9.9.0"\n', encoding="utf-8"
            )
            self.assertIsNone(wu.current_versions(root)["zip"])

    def test_latest_crate_missing_version_raises(self):
        with mock.patch.object(wu, "fetch_json", return_value={"crate": {}}):
            with self.assertRaises(ValueError):
                wu.latest_crate("zip")

    def test_zip_is_monitored_for_latest_version_and_osv(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            state = tmp_path / "state.json"
            state.write_text(json.dumps(baseline_state()), encoding="utf-8")
            out = tmp_path / "updates.json"
            osv_calls = []

            def crate_version(name):
                return {"mxc-sdk": "1.2.0", "yara-x": "1.25.0", "zip": "9.10.0"}[name]

            def osv(package, ecosystem, version):
                osv_calls.append((package, ecosystem, version))
                return []

            patches = [
                mock.patch.object(wu, "latest_game_branches", return_value={"pre-release": 27293603, "public": 27379912}),
                mock.patch.object(
                    wu,
                    "workshop_updated",
                    side_effect=lambda item_id: {"3809306528": 1797274661, "3854597699": 1797300974}[item_id],
                ),
                mock.patch.object(wu, "latest_crate", side_effect=crate_version),
                mock.patch.object(wu, "latest_maven", return_value="1.0.0"),
                mock.patch.object(wu, "osv_advisories", side_effect=osv),
            ]
            for p in patches:
                p.start()
            try:
                code = wu.main(["--out", str(out), "--state", str(state)])
            finally:
                for p in patches:
                    p.stop()
            self.assertEqual(code, 0)
            report = json.loads(out.read_text(encoding="utf-8"))
            self.assertEqual(report["dependencies"]["current"]["zip"], "9.9.0")
            self.assertEqual(report["dependencies"]["latest"]["zip"], "9.10.0")
            self.assertIn(
                {"name": "zip", "current": "9.9.0", "latest": "9.10.0"},
                report["dependencies"]["outdated"],
            )
            self.assertIn(("zip", "crates.io", "9.9.0"), osv_calls)

    def test_zip_lookup_failure_is_detected(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            state = tmp_path / "state.json"
            state.write_text(json.dumps(baseline_state()), encoding="utf-8")
            out = tmp_path / "updates.json"
            patches = self._mock_network()
            patches[2] = mock.patch.object(
                wu,
                "latest_crate",
                side_effect=lambda name: (_ for _ in ()).throw(RuntimeError("zip lookup failed"))
                if name == "zip"
                else "9.9.9",
            )
            for p in patches:
                p.start()
            try:
                code = wu.main(["--out", str(out), "--state", str(state)])
            finally:
                for p in patches:
                    p.stop()
            self.assertEqual(code, 1)
            report = json.loads(out.read_text(encoding="utf-8"))
            self.assertIn("zip: zip lookup failed", report["errors"])
            self.assertIsNone(report["dependencies"]["latest"]["zip"])

    def test_zip_osv_failure_and_advisory_are_detected(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            state = tmp_path / "state.json"
            state.write_text(json.dumps(baseline_state()), encoding="utf-8")
            out = tmp_path / "updates.json"
            patches = self._mock_network()
            patches[-1] = mock.patch.object(
                wu,
                "osv_advisories",
                side_effect=lambda package, ecosystem, version: (_ for _ in ()).throw(
                    RuntimeError("osv down")
                )
                if package == "zip"
                else [],
            )
            for p in patches:
                p.start()
            try:
                code = wu.main(["--out", str(out), "--state", str(state)])
            finally:
                for p in patches:
                    p.stop()
            self.assertEqual(code, 1)
            report = json.loads(out.read_text(encoding="utf-8"))
            self.assertIn("osv:zip: osv down", report["errors"])

            patches = self._mock_network()
            patches[-1] = mock.patch.object(
                wu,
                "osv_advisories",
                side_effect=lambda package, ecosystem, version: [
                    {"id": "GHSA-zip", "summary": "zip advisory", "aliases": []}
                ]
                if package == "zip"
                else [],
            )
            for p in patches:
                p.start()
            try:
                code = wu.main(["--out", str(out), "--state", str(state)])
            finally:
                for p in patches:
                    p.stop()
            self.assertEqual(code, 1)
            report = json.loads(out.read_text(encoding="utf-8"))
            self.assertEqual(
                report["dependencies"]["advisories"],
                [
                    {
                        "name": "zip",
                        "version": "9.9.0",
                        "vulns": [{"id": "GHSA-zip", "summary": "zip advisory", "aliases": []}],
                    }
                ],
            )

    def test_missing_direct_zip_pin_is_detected(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            state = tmp_path / "state.json"
            state.write_text(json.dumps(baseline_state()), encoding="utf-8")
            out = tmp_path / "updates.json"
            versions = wu.current_versions()
            versions["zip"] = None
            patches = self._mock_network()
            patches.append(mock.patch.object(wu, "current_versions", return_value=versions))
            for p in patches:
                p.start()
            try:
                code = wu.main(["--out", str(out), "--state", str(state)])
            finally:
                for p in patches:
                    p.stop()
            self.assertEqual(code, 1)
            report = json.loads(out.read_text(encoding="utf-8"))
            self.assertIn("zip: missing direct version pin", report["errors"])

    def test_latest_maven_prefers_release_and_ignores_snapshots(self):
        xml = b"""<metadata><versioning><release>2.0.1</release><versions>
          <version>1.9.0</version><version>2.0.0-SNAPSHOT</version><version>2.0.1</version>
        </versions></versioning></metadata>"""
        with mock.patch.object(wu, "fetch", return_value=xml):
            self.assertEqual(wu.latest_maven("com/example", "lib"), "2.0.1")

    def test_latest_maven_falls_back_to_stable_versions(self):
        xml = b"""<metadata><versioning><versions>
          <version>1.0.0</version><version>1.2.3</version><version>1.2.4-RC1</version>
        </versions></versioning></metadata>"""
        with mock.patch.object(wu, "fetch", return_value=xml):
            self.assertEqual(wu.latest_maven("com/example", "lib"), "1.2.3")

    def test_latest_game_branches_extracts_integer_build_ids(self):
        payload = {
            "data": {
                "108600": {
                    "depots": {
                        "branches": {
                            "pre-release": {"buildid": "27293603"},
                            "public": {"buildid": "27379912"},
                        }
                    }
                }
            }
        }
        with mock.patch.object(wu, "fetch_json", return_value=payload):
            branches = wu.latest_game_branches()
        self.assertEqual(branches, {"pre-release": 27293603, "public": 27379912})

    def test_latest_game_branches_rejects_empty_result(self):
        with mock.patch.object(wu, "fetch_json", return_value={"data": {"108600": {"depots": {"branches": {}}}}}):
            with self.assertRaises(ValueError):
                wu.latest_game_branches()

    def test_workshop_updated_extracts_timestamp(self):
        payload = {"response": {"publishedfiledetails": [{"time_updated": 1797274661}]}}
        with mock.patch.object(wu, "fetch", return_value=json.dumps(payload).encode()):
            self.assertEqual(wu.workshop_updated("3809306528"), 1797274661)
        payload = {"response": {"publishedfiledetails": [{"time_updated": 1797300974}]}}
        with mock.patch.object(wu, "fetch", return_value=json.dumps(payload).encode()):
            self.assertEqual(wu.workshop_updated("3854597699"), 1797300974)

    def test_workshop_updated_rejects_missing_timestamp(self):
        with mock.patch.object(wu, "fetch", return_value=b'{"response":{"publishedfiledetails":[{}]}}'):
            with self.assertRaises(ValueError):
                wu.workshop_updated("3809306528")
            with self.assertRaises(ValueError):
                wu.workshop_updated("3854597699")

    def test_osv_advisories_returns_sorted_findings_and_handles_empty(self):
        payload = {
            "vulns": [
                {"id": "GHSA-zzzz", "summary": "second", "aliases": ["CVE-2"]},
                {"id": "GHSA-aaaa", "summary": "first", "aliases": ["CVE-1"]},
            ]
        }
        with mock.patch.object(wu, "fetch_json", return_value=payload) as mocked:
            result = wu.osv_advisories("pkg", "Maven", "1.0.0")
        self.assertEqual([item["id"] for item in result], ["GHSA-aaaa", "GHSA-zzzz"])
        self.assertEqual(result[0]["aliases"], ["CVE-1"])
        mocked.assert_called_once_with(
            "https://api.osv.dev/v1/query",
            payload={"package": {"name": "pkg", "ecosystem": "Maven"}, "version": "1.0.0"},
        )
        with mock.patch.object(wu, "fetch_json", return_value={}):
            self.assertEqual(wu.osv_advisories("pkg", "Maven", "1.0.0"), [])

    def test_load_state_rejects_missing_and_invalid_state(self):
        with tempfile.TemporaryDirectory() as tmp:
            missing = pathlib.Path(tmp) / "missing.json"
            with self.assertRaises(wu.StateError):
                wu.load_state(missing)
            bad_schema = pathlib.Path(tmp) / "bad-schema.json"
            bad_schema.write_text(json.dumps({"schema": "wrong"}), encoding="utf-8")
            with self.assertRaises(wu.StateError):
                wu.load_state(bad_schema)
            bad_build = pathlib.Path(tmp) / "bad-build.json"
            data = baseline_state()
            data["game_branches"]["public"]["buildid"] = "27379912"
            bad_build.write_text(json.dumps(data), encoding="utf-8")
            with self.assertRaises(wu.StateError):
                wu.load_state(bad_build)
            missing_moogl = pathlib.Path(tmp) / "missing-moogl.json"
            data = baseline_state()
            del data["moogl_updated"]
            missing_moogl.write_text(json.dumps(data), encoding="utf-8")
            with self.assertRaises(wu.StateError):
                wu.load_state(missing_moogl)

    def test_compute_changes_includes_added_removed_changed_branches_and_workshops(self):
        state = {"game_branches": {"removed": 10, "changed": 20, "same": 30}, "viewpoint_updated": 100, "moogl_updated": 200}
        snapshot = {"game_branches": {"added": 40, "changed": 21, "same": 30}, "viewpoint_updated": 101, "moogl_updated": 201}
        changes = wu.compute_changes(state, snapshot)
        self.assertEqual(
            changes,
            [
                {"name": "game_branch_added", "branch": "added", "buildid": 40},
                {"name": "game_branch_removed", "branch": "removed", "buildid": 10},
                {"name": "game_branch_changed", "branch": "changed", "current": 20, "latest": 21},
                {"name": "viewpoint_updated", "current": 100, "latest": 101},
                {"name": "moogl_updated", "current": 200, "latest": 201},
            ],
        )

    def test_old_timestamp_does_not_disable_comparison(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "state.json"
            data = baseline_state()
            data["checked_at_unix"] = 1
            path.write_text(json.dumps(data), encoding="utf-8")
            state = wu.load_state(path)
            changes = wu.compute_changes(
                state,
                {"game_branches": {"pre-release": 27293603, "public": 27379999}, "viewpoint_updated": 1797274661, "moogl_updated": 1797300974},
            )
        self.assertEqual(len(changes), 1)
        self.assertEqual(changes[0]["name"], "game_branch_changed")

    def _mock_network(self):
        return [
            mock.patch.object(wu, "latest_game_branches", return_value={"pre-release": 27293603, "public": 27379912}),
            mock.patch.object(
                wu,
                "workshop_updated",
                side_effect=lambda item_id: {"3809306528": 1797274661, "3854597699": 1797300974}[item_id],
            ),
            mock.patch.object(wu, "latest_crate", return_value="9.9.9"),
            mock.patch.object(wu, "latest_maven", return_value="9.9.9"),
            mock.patch.object(wu, "osv_advisories", return_value=[]),
        ]

    def test_main_unchanged_baseline_exits_zero_and_writes_summary(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            state = tmp_path / "state.json"
            state.write_text(json.dumps(baseline_state()), encoding="utf-8")
            out = tmp_path / "updates.json"
            summary = tmp_path / "summary.md"
            patches = self._mock_network()
            for p in patches:
                p.start()
            try:
                code = wu.main(["--out", str(out), "--state", str(state), "--summary", str(summary)])
            finally:
                for p in patches:
                    p.stop()
            self.assertEqual(code, 0)
            report = json.loads(out.read_text(encoding="utf-8"))
            self.assertEqual(report["changes"], [])
            self.assertFalse(report["reverify_required"])
            self.assertEqual(report["moogl_updated"], 1797300974)
            self.assertIn("No game/Viewpoint/MooGL baseline changes detected", summary.read_text(encoding="utf-8"))

    def test_main_change_exits_nonzero_requests_reverification_and_keeps_baseline(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            state = tmp_path / "state.json"
            original = json.dumps(baseline_state())
            state.write_text(original, encoding="utf-8")
            out = tmp_path / "updates.json"
            summary = tmp_path / "summary.md"
            patches = [
                mock.patch.object(wu, "latest_game_branches", return_value={"pre-release": 27293603, "public": 27379999, "beta": 123}),
                mock.patch.object(
                    wu,
                    "workshop_updated",
                    side_effect=lambda item_id: {"3809306528": 1797274999, "3854597699": 1797301999}[item_id],
                ),
                mock.patch.object(wu, "latest_crate", return_value="1.2.0"),
                mock.patch.object(wu, "latest_maven", return_value="1.0.0"),
                mock.patch.object(wu, "osv_advisories", return_value=[]),
            ]
            for p in patches:
                p.start()
            try:
                code = wu.main(["--out", str(out), "--state", str(state), "--summary", str(summary)])
            finally:
                for p in patches:
                    p.stop()
            self.assertEqual(code, 1)
            report = json.loads(out.read_text(encoding="utf-8"))
            names = [(c["name"], c.get("branch")) for c in report["changes"]]
            self.assertIn(("game_branch_changed", "public"), names)
            self.assertIn(("game_branch_added", "beta"), names)
            self.assertIn(("moogl_updated", None), names)
            self.assertTrue(report["reverify_required"])
            summary_text = summary.read_text(encoding="utf-8")
            self.assertIn("Re-verification required", summary_text)
            self.assertIn("added branch `beta`", summary_text)
            self.assertIn("MooGL Workshop updated", summary_text)
            self.assertIn("baseline was not promoted", summary_text)
            self.assertEqual(state.read_text(encoding="utf-8"), original)

    def test_main_missing_state_is_error_not_silent(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            out = tmp_path / "updates.json"
            patches = self._mock_network()
            for p in patches:
                p.start()
            try:
                code = wu.main(["--out", str(out), "--state", str(tmp_path / "missing.json")])
            finally:
                for p in patches:
                    p.stop()
            self.assertEqual(code, 1)
            report = json.loads(out.read_text(encoding="utf-8"))
            self.assertTrue(any(error.startswith("state: missing state file") for error in report["errors"]))
            self.assertEqual(report["changes"], [])

    def test_main_exits_nonzero_on_advisory(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            state = tmp_path / "state.json"
            state.write_text(json.dumps(baseline_state()), encoding="utf-8")
            out = tmp_path / "updates.json"
            patches = self._mock_network()
            patches[-1] = mock.patch.object(
                wu,
                "osv_advisories",
                return_value=[{"id": "GHSA-test", "summary": "test", "aliases": []}],
            )
            for p in patches:
                p.start()
            try:
                code = wu.main(["--out", str(out), "--state", str(state)])
            finally:
                for p in patches:
                    p.stop()
            self.assertEqual(code, 1)
            report = json.loads(out.read_text(encoding="utf-8"))
            self.assertEqual(report["dependencies"]["advisories"][0]["vulns"][0]["id"], "GHSA-test")


if __name__ == "__main__":
    unittest.main()
