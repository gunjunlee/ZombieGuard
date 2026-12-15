#!/usr/bin/env python3
"""Init-only Viewpoint/MooGL smoke wrapper with offline log checks.

Wraps scripts/run-t3-local.sh tests/zbspec/fixture plus explicitly supplied
owner-provided mod directories. It never downloads, subscribes, grants trust,
or bypasses launcher/mod approval. Missing or malformed prerequisites return 78.
"""

from __future__ import annotations

import argparse
import os
import platform
import re
import stat
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUN_T3 = Path("scripts/run-t3-local.sh")
FIXTURE = Path("tests/zbspec/fixture")
AGENT_JAR = Path("java/build/jdk25/libs/ZombieBuddy.jar")

BLOCKED = 78
PASS = 0
FAIL = 1

PZ_GENERAL = "LOG  : General      f:0> "
PZ_MOD = "LOG  : Mod          f:0> "
PZ_LUA = "LOG  : Lua          f:0> "
ZBSPEC_EXACT = PZ_LUA + "ZBSPEC_RESULT 3/0/0/sp"
LOADING_VIEWPOINT = PZ_MOD + "loading Viewpoint"
VIEWPOINT_LOADED = PZ_GENERAL + "[Viewpoint] loaded"
VIEWPOINT_MAIN_SUCCESS = (
    PZ_GENERAL + "[ZB] class viewpoint.Main: method main() invoked successfully"
)
MOOGL_PREMAIN_SUCCESS = (
    "[ZB] class com.fulcrologic.moogl.PreMain: method premain() invoked successfully"
)
OPENGL_RE = re.compile(
    r"^LOG  : General      f:0> OpenGL version:\s*(\d+)\.(\d+)(?:\.\d+)?(.*)$"
)
RENDERER_RE = re.compile(
    r"^LOG  : General      f:0> GraphicsCard:\s*(\S.*)$"
)
MOOGL_PRELOAD_RE = re.compile(
    r"^\[MooGLLoader\] opengl=(.+?) \((?:set|kept user value of) org\.lwjgl\.opengl\.libname\) "
    r"glfw=(.+?) \((?:set|kept user value of) org\.lwjgl\.glfw\.libname\)$"
)
SOFTWARE_RENDERER_RE = re.compile(r"llvmpipe|softpipe|swiftshader|software|basic render", re.I)

# Viewpoint prints its banner before Java initialization can fail.
FAILURE_SUBSTRINGS = (
    "class viewpoint.Main: error invoking main()",
    "no /viewpoint/build.properties",
    "[MooGLLoader] no expected dylib hashes",
    "MGL GL Error in ",
    "MGL: buffer texture binding table exhausted",
    "Could not initialize class viewpoint.",
    "Failed to transform/load patch jar",
    "trying to load viewpoint.Main: null",
    "Lua((MOD:Viewpoint))",
    "Viewpoint_Build.lua:",
    "UnsatisfiedLinkError",
    "ExceptionInInitializerError",
    "NoClassDefFoundError",
    "UnsupportedClassVersionError",
    "ClassFormatError",
    "LinkageError",
)


def is_apple_silicon(system: str | None = None, machine: str | None = None) -> bool:
    system = system if system is not None else platform.system()
    machine = machine if machine is not None else platform.machine()
    return system == "Darwin" and machine.lower() in {"arm64", "aarch64"}


def _mod_info_id(mod_dir: Path) -> str | None:
    for rel in ("42/mod.info", "common/mod.info", "mod.info"):
        info = mod_dir / rel
        if info.is_symlink() or not info.is_file():
            continue
        if info.stat().st_size > 65536:
            return None
        text = info.read_text(encoding="utf-8", errors="replace")
        for line in text.splitlines():
            stripped = line.strip()
            if stripped.startswith("id="):
                return stripped[3:].strip()
    return None


def _validate_owner_mod(path: Path | None, label: str, expected_id: str) -> list[str]:
    if path is None:
        return [f"missing explicit owner-provided {label} path"]
    errors: list[str] = []
    try:
        if path.is_symlink():
            return [f"{label} path must not be a symlink: {path}"]
        st = path.stat()
        if not stat.S_ISDIR(st.st_mode):
            return [f"{label} path is not a directory: {path}"]
    except OSError as exc:
        return [f"{label} path is not accessible: {exc}"]
    mod_id = _mod_info_id(path)
    if mod_id != expected_id:
        errors.append(f"{label} mod.info id must be {expected_id!r}, got {mod_id!r}")
    return errors


def prereq_errors(
    viewpoint: Path | None,
    moogl: Path | None,
    *,
    root: Path = ROOT,
    system: str | None = None,
    machine: str | None = None,
) -> list[str]:
    errors: list[str] = []
    apple = is_apple_silicon(system, machine)
    if moogl is None and apple:
        errors.append("Apple silicon requires an explicit owner-provided MooGL path")
    errors.extend(_validate_owner_mod(viewpoint, "Viewpoint", "Viewpoint"))
    if moogl is not None:
        errors.extend(_validate_owner_mod(moogl, "MooGL", "MooGL"))
        for rel in (
            "42/media/java/MooGLLoader.jar",
            "libs/libmoogl.dylib",
            "libs/libglfw.dylib",
        ):
            p = moogl / rel
            if p.is_symlink() or not p.is_file():
                errors.append(f"MooGL missing required file: {rel}")
    if viewpoint is not None and moogl is not None:
        try:
            if viewpoint.resolve() == moogl.resolve():
                errors.append("Viewpoint and MooGL must be distinct directories")
        except OSError:
            pass
    run_t3 = root / RUN_T3
    if run_t3.is_symlink() or not run_t3.is_file() or not os.access(run_t3, os.X_OK):
        errors.append(f"missing executable wrapper: {RUN_T3}")
    fixture = root / FIXTURE
    if fixture.is_symlink() or not fixture.is_dir():
        errors.append(f"missing fixture directory: {FIXTURE}")
    elif _mod_info_id(fixture) != "ZBSpecFixture":
        errors.append("fixture mod.info id must be 'ZBSpecFixture'")
    agent = root / AGENT_JAR
    if agent.is_symlink() or not agent.is_file():
        errors.append(f"missing locally built agent jar: {AGENT_JAR}")
    return errors


def evaluate(exit_code: int, log: str, *, apple_silicon: bool) -> int:
    errors: list[str] = []
    lines = [line.rstrip() for line in log.splitlines()]
    if exit_code != 0:
        errors.append(f"wrapper exit code was {exit_code}, expected 0")
    # The launcher may omit stderr. Require the loader's return markers on stdout.
    required = [ZBSPEC_EXACT, LOADING_VIEWPOINT, VIEWPOINT_LOADED, VIEWPOINT_MAIN_SUCCESS]
    if apple_silicon:
        required.append(MOOGL_PREMAIN_SUCCESS)
    for marker in required:
        count = lines.count(marker)
        if count != 1:
            errors.append(f"expected exactly one {marker!r} line, found {count}")
    for marker in FAILURE_SUBSTRINGS:
        if marker in log:
            errors.append(f"failure marker present: {marker!r}")
    for line in lines:
        if line.startswith("[MooGLLoader]") and not MOOGL_PRELOAD_RE.match(line):
            errors.append("MooGL reported a loader failure")

    renderers = [m.group(1).strip() for line in lines if (m := RENDERER_RE.search(line))]
    if not renderers:
        errors.append("missing graphics renderer log line")
    elif all(SOFTWARE_RENDERER_RE.search(value) for value in renderers):
        errors.append(f"software renderer is not accepted: {renderers!r}")

    opengl = [
        (int(m.group(1)), int(m.group(2)), line)
        for line in lines
        if (m := OPENGL_RE.search(line))
    ]
    if not any((major, minor) >= (4, 3) for major, minor, _ in opengl):
        errors.append("missing OpenGL >= 4.3 log line")
    if apple_silicon:
        if not any((major, minor) >= (4, 3) and "MooGL" in line for major, minor, line in opengl):
            errors.append("Apple silicon OpenGL >= 4.3 log line must identify MooGL")
        preload = [
            m
            for line in lines
            if (m := MOOGL_PRELOAD_RE.match(line))
        ]
        if not any(
            m.group(1).startswith("/") and m.group(2).startswith("/")
            and "libmoogl.dylib" in m.group(1) and "libglfw.dylib" in m.group(2)
            for m in preload
        ):
            errors.append("missing actual MooGL preload success line")

    if errors:
        for error in errors:
            print(f"VIEWPOINT INIT-ONLY FAIL: {error}", file=sys.stderr)
        return FAIL
    print("VIEWPOINT INIT-ONLY PASS (markers supplementary; no gameplay/world claim)")
    return PASS


def run(
    viewpoint: Path | None,
    moogl: Path | None,
    *,
    root: Path = ROOT,
    system: str | None = None,
    machine: str | None = None,
    runner=subprocess.run,
) -> int:
    errors = prereq_errors(
        viewpoint,
        moogl,
        root=root,
        system=system,
        machine=machine,
    )
    if errors:
        for error in errors:
            print(f"VIEWPOINT INIT-ONLY BLOCKED: {error}", file=sys.stderr)
        return BLOCKED
    assert viewpoint is not None
    cmd = ["bash", str(root / RUN_T3), "tests/zbspec/fixture", str(viewpoint.absolute())]
    if moogl is not None:
        cmd.append(str(moogl.absolute()))
    proc = runner(
        cmd,
        cwd=root,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=False,
    )
    return evaluate(
        proc.returncode,
        proc.stdout or "",
        apple_silicon=is_apple_silicon(system, machine),
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--viewpoint", type=Path, help="owner-provided Viewpoint mod directory")
    parser.add_argument("--moogl", type=Path, help="owner-provided MooGL mod directory (Apple silicon)")
    args = parser.parse_args(argv)
    return run(args.viewpoint, args.moogl)


if __name__ == "__main__":
    raise SystemExit(main())
