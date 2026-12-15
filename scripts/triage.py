#!/usr/bin/env python3
"""Offline triage for GitHub Actions jobs JSON on stdin.

Writes fixed, allowlisted failed-job/step summaries and sets repair=true only
for deterministic Rust clippy/build/test failures in Build and deterministic
tests jobs when no other job or step failed.
"""
import json
import os
import sys

PLATFORMS = ("ubuntu-latest", "macos-latest", "windows-latest")
BUILD_JOBS = {f"Build and deterministic tests ({os_name})" for os_name in PLATFORMS}
PROTECTED = {
    "Security contract hashes": "protected contract",
    **{f"Java Agent, JIT and JNI ({p})": "Java" for p in PLATFORMS},
    **{f"T1 isolation probe ({p})": "protected isolation" for p in (*PLATFORMS, "windows-11-arm")},
}

REPAIR_STEPS = {
    "Clippy": "clippy failure (repair eligible)",
    "Build binaries": "cargo build failure (repair eligible)",
    "Deterministic Rust tests (lib + scanner)": "Rust test failure (repair eligible)",
}

NON_REPAIR_STEPS = {
    "Format": "format check failure (not eligible)",
    "Check game discovery and notices": "platform check failure (not eligible)",
}

UNKNOWN_RESPONSE = "Unknown or empty jobs response (not eligible)."
INCOMPLETE_JOB = "Incomplete or unknown job status (not eligible)."
UNRECOGNIZED_JOB = "Unrecognized failed job (not eligible)."
UNRECOGNIZED_STEP = "unrecognized failed step (not eligible)."
NO_FAILED_JOBS = "No failed jobs detected."


def triage(raw):
    try:
        data = json.loads(raw)
        jobs = data["jobs"]
        if not isinstance(jobs, list) or not jobs or data["total_count"] != len(jobs):
            return [UNKNOWN_RESPONSE], False
        if any(not isinstance(job["name"], str) for job in jobs):
            return [UNKNOWN_RESPONSE], False
    except (ValueError, KeyError, TypeError):
        return [UNKNOWN_RESPONSE], False

    lines = []
    repair = True
    for job in jobs:
        name, result = job["name"], job.get("conclusion")
        if job.get("status") != "completed" or result not in (
            "failure", "success", "timed_out", "cancelled", "skipped", "neutral"
        ):
            lines.append(INCOMPLETE_JOB)
            repair = False
        elif result in ("neutral", "skipped"):
            repair = False
        elif result == "success":
            continue
        elif name in PROTECTED:
            lines.append(f"{name}: {PROTECTED[name]} failure (not eligible)")
            repair = False
        elif name not in BUILD_JOBS:
            lines.append(UNRECOGNIZED_JOB)
            repair = False
        elif result != "failure":
            lines.append(f"- {name}: non-failure job termination (not eligible).")
            repair = False
        else:
            steps = job.get("steps")
            failed = [s for s in steps if not isinstance(s, dict) or
                      s.get("conclusion") not in ("success", "skipped")] if isinstance(steps, list) else []
            for step in failed or [None]:
                key = step.get("name") if isinstance(step, dict) and step.get("conclusion") == "failure" else None
                if isinstance(key, str) and key in REPAIR_STEPS:
                    message = REPAIR_STEPS[key]
                else:
                    message = NON_REPAIR_STEPS.get(key, UNRECOGNIZED_STEP) if isinstance(key, str) else UNRECOGNIZED_STEP
                    repair = False
                lines.append(f"- {name}: {message}")
    return list(dict.fromkeys(lines)) or [NO_FAILED_JOBS], bool(lines) and repair


def main():
    lines, repair = triage(sys.stdin.read())
    summary = "\n".join(lines) + "\n"
    sys.stdout.write(summary)

    step_summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if step_summary:
        with open(step_summary, "a", encoding="utf-8") as handle:
            handle.write(summary)

    github_output = os.environ.get("GITHUB_OUTPUT")
    if github_output:
        with open(github_output, "a", encoding="utf-8") as handle:
            handle.write(f"repair={'true' if repair else 'false'}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
