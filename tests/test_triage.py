import contextlib
import importlib.util
import io
import json
import os
import pathlib
import sys
import tempfile
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "triage.py"


def load_triage():
    spec = importlib.util.spec_from_file_location("triage", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


triage_mod = load_triage()


def job(name, conclusion="success", steps=None, status="completed"):
    return {
        "name": name,
        "status": status,
        "conclusion": conclusion,
        "steps": steps or [],
    }


def step(name, conclusion="failure"):
    return {"name": name, "conclusion": conclusion}


def payload(*jobs):
    return json.dumps({"total_count": len(jobs), "jobs": list(jobs)})


class TriageTests(unittest.TestCase):
    def test_empty_and_unknown_payloads_never_repair(self):
        for raw in [
            "",
            "   \n",
            "not json",
            "{}",
            '{"jobs": []}',
            "[]",
            '{"jobs": [{"name": 123}]}',
        ]:
            lines, repair = triage_mod.triage(raw)
            self.assertFalse(repair, raw)
            self.assertEqual(lines, [triage_mod.UNKNOWN_RESPONSE])

    def test_no_failed_jobs_repair_false(self):
        lines, repair = triage_mod.triage(
            payload(
                job("Build and deterministic tests (ubuntu-latest)"),
                job("T1 isolation probe (ubuntu-latest)", conclusion="skipped"),
                job("Java Agent, JIT and JNI (windows-latest)"),
            )
        )
        self.assertFalse(repair)
        self.assertEqual(lines, [triage_mod.NO_FAILED_JOBS])

    def test_truncated_results_or_skipped_security_block_repair(self):
        build = job("Build and deterministic tests (ubuntu-latest)", "failure", [step("Clippy")])
        self.assertFalse(triage_mod.triage(json.dumps({"total_count": 2, "jobs": [build]}))[1])
        for result in ["skipped", "failure", "cancelled"]:
            raw = payload(build, job("T1 isolation probe (windows-11-arm)", result))
            self.assertFalse(triage_mod.triage(raw)[1])

    def test_build_clippy_failure_qualifies(self):
        lines, repair = triage_mod.triage(
            payload(
                job("Build and deterministic tests (ubuntu-latest)", "failure", [step("Clippy")]),
                job("Security contract hashes"),
                job("T1 isolation probe (ubuntu-latest)"),
            )
        )
        self.assertTrue(repair)
        self.assertEqual(
            lines,
            ["- Build and deterministic tests (ubuntu-latest): clippy failure (repair eligible)"],
        )

    def test_build_cargo_build_and_test_failures_qualify(self):
        lines, repair = triage_mod.triage(
            payload(
                job("Build and deterministic tests (windows-latest)", "failure", [step("Build binaries")]),
                job(
                    "Build and deterministic tests (macos-latest)",
                    "failure",
                    [step("Deterministic Rust tests (lib + scanner)")],
                ),
            )
        )
        self.assertTrue(repair)
        self.assertEqual(
            lines,
            [
                "- Build and deterministic tests (windows-latest): cargo build failure (repair eligible)",
                "- Build and deterministic tests (macos-latest): Rust test failure (repair eligible)",
            ],
        )

    def test_platform_check_never_triggers_repairs(self):
        raw = payload(job("Build and deterministic tests (windows-latest)", "failure",
                          [step("Check game discovery and notices")]))
        lines, repair = triage_mod.triage(raw)
        self.assertFalse(repair)
        self.assertIn("platform check failure", lines[0])

    def test_format_and_unknown_steps_do_not_qualify(self):
        lines, repair = triage_mod.triage(
            payload(job("Build and deterministic tests (ubuntu-latest)", "failure", [step("Format")]))
        )
        self.assertFalse(repair)
        self.assertEqual(
            lines,
            ["- Build and deterministic tests (ubuntu-latest): format check failure (not eligible)"],
        )

        lines, repair = triage_mod.triage(
            payload(
                job(
                    "Build and deterministic tests (ubuntu-latest)",
                    "failure",
                    [step("Clippy"), step("Mystery step")],
                )
            )
        )
        self.assertFalse(repair)
        self.assertIn(
            "- Build and deterministic tests (ubuntu-latest): clippy failure (repair eligible)", lines
        )
        self.assertIn(
            "- Build and deterministic tests (ubuntu-latest): unrecognized failed step (not eligible).",
            lines,
        )

    def test_other_failure_disqualifies_even_with_clippy(self):
        lines, repair = triage_mod.triage(
            payload(
                job("Build and deterministic tests (ubuntu-latest)", "failure", [step("Clippy")]),
                job("T1 isolation probe (ubuntu-latest)", "failure", [step("Run T1 isolation tests and probe")]),
            )
        )
        self.assertFalse(repair)
        self.assertEqual(
            lines,
            [
                "- Build and deterministic tests (ubuntu-latest): clippy failure (repair eligible)",
                "T1 isolation probe (ubuntu-latest): protected isolation failure (not eligible)",
            ],
        )

    def test_protected_java_contract_and_unknown_jobs_never_qualify_or_inject(self):
        hostile = "<script>alert(1)</script>"
        lines, repair = triage_mod.triage(
            payload(
                job("Security contract hashes", "failure", [step("Verify protected security contract hashes")]),
                job("Java Agent, JIT and JNI (ubuntu-latest)", "failure", [step("Run Java check script")]),
                job(hostile, "failure", [step(hostile)]),
            )
        )
        self.assertFalse(repair)
        self.assertEqual(
            lines,
            [
                "Security contract hashes: protected contract failure (not eligible)",
                "Java Agent, JIT and JNI (ubuntu-latest): Java failure (not eligible)",
                "Unrecognized failed job (not eligible).",
            ],
        )
        self.assertNotIn(hostile, "\n".join(lines))

    def test_incomplete_or_unknown_status_never_qualifies(self):
        lines, repair = triage_mod.triage(
            payload(job("Build and deterministic tests (ubuntu-latest)", None, [], status="in_progress"))
        )
        self.assertFalse(repair)
        self.assertEqual(lines, [triage_mod.INCOMPLETE_JOB])

        lines, repair = triage_mod.triage(
            payload(job("Build and deterministic tests (ubuntu-latest)", "weird"))
        )
        self.assertFalse(repair)
        self.assertEqual(lines, [triage_mod.INCOMPLETE_JOB])

        lines, repair = triage_mod.triage(
            payload(job("Build and deterministic tests (ubuntu-latest)", "timed_out", [step("Clippy")]))
        )
        self.assertFalse(repair)
        self.assertIn(
            "- Build and deterministic tests (ubuntu-latest): non-failure job termination (not eligible).",
            lines,
        )

    def test_actual_run_49461873010_t1_failures_do_not_qualify(self):
        raw = payload(
            job("Security contract hashes"),
            job("Build and deterministic tests (windows-latest)"),
            job("Build and deterministic tests (ubuntu-latest)"),
            job("Build and deterministic tests (macos-latest)"),
            job("Java Agent, JIT and JNI (windows-latest)"),
            job("Java Agent, JIT and JNI (ubuntu-latest)"),
            job("Java Agent, JIT and JNI (macos-latest)"),
            job("T1 isolation probe (windows-latest)", "failure", [step("Run T1 isolation tests and probe")]),
            job("T1 isolation probe (ubuntu-latest)", "failure", [step("Run T1 isolation tests and probe")]),
            job("T1 isolation probe (macos-latest)"),
        )
        lines, repair = triage_mod.triage(raw)
        self.assertFalse(repair)
        self.assertEqual(
            lines,
            [
                "T1 isolation probe (windows-latest): protected isolation failure (not eligible)",
                "T1 isolation probe (ubuntu-latest): protected isolation failure (not eligible)",
            ],
        )

    def test_main_writes_stdout_summary_and_appends_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            summary_path = tmp_path / "summary.md"
            output_path = tmp_path / "output.txt"
            summary_path.write_text("existing-summary\n", encoding="utf-8")
            output_path.write_text("previous=1\n", encoding="utf-8")
            raw = payload(
                job("Build and deterministic tests (ubuntu-latest)", "failure", [step("Clippy")])
            )
            stdout = io.StringIO()
            with mock.patch.dict(
                os.environ,
                {"GITHUB_STEP_SUMMARY": str(summary_path), "GITHUB_OUTPUT": str(output_path)},
                clear=False,
            ):
                with mock.patch.object(sys, "stdin", io.StringIO(raw)):
                    with contextlib.redirect_stdout(stdout):
                        code = triage_mod.main()
            expected = "- Build and deterministic tests (ubuntu-latest): clippy failure (repair eligible)\n"
            self.assertEqual(code, 0)
            self.assertEqual(stdout.getvalue(), expected)
            self.assertEqual(summary_path.read_text(encoding="utf-8"), "existing-summary\n" + expected)
            self.assertEqual(output_path.read_text(encoding="utf-8"), "previous=1\nrepair=true\n")

    def test_main_repair_false_on_protected_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            summary_path = tmp_path / "summary.md"
            output_path = tmp_path / "output.txt"
            raw = payload(job("Java Agent, JIT and JNI (ubuntu-latest)", "failure"))
            with mock.patch.dict(
                os.environ,
                {"GITHUB_STEP_SUMMARY": str(summary_path), "GITHUB_OUTPUT": str(output_path)},
                clear=False,
            ):
                with mock.patch.object(sys, "stdin", io.StringIO(raw)):
                    with contextlib.redirect_stdout(io.StringIO()):
                        code = triage_mod.main()
            self.assertEqual(code, 0)
            self.assertEqual(output_path.read_text(encoding="utf-8"), "repair=false\n")
            self.assertIn("Java failure (not eligible)", summary_path.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
