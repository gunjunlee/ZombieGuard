"""Unattended checks for a local ZIP. All game sessions use temporary data."""
import hashlib
from io import BytesIO
import json
import os
from pathlib import Path
import platform
import re
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import BadZipFile, ZipFile

HERE = Path(__file__).resolve().parent
BINARY = {"Windows": "ZombieGuard.exe", "Linux": "ZombieGuard", "Darwin": "szb-launch"}
LUA = b"LOG  : Lua          f:0> "


def passed(stage, output):
    if stage == "probe":
        report = json.loads(output)
        return (isinstance(report, dict) and report.get("schema") == "szb-probe/v1"
                and report.get("result") == "PASS")
    if stage == "ready":
        return output.strip() == b"ready"
    if any(error in output for error in (b"UnsatisfiedLinkError", b"ExceptionInInitializerError",
                                         b"SceneShaderStore.defaultShader", b"Failed to transform/load patch jar")):
        return False
    token, expected = ((b"ZBSPEC_RESULT", b"ZBSPEC_RESULT 3/0/0/sp") if stage == "play-smoke"
                       else (b"SZB_RENDER", b"SZB_RENDER frames=90"))
    return [line for line in output.splitlines() if token in line] == [LUA + expected]


def make_test_agent(folder, output):
    config = json.loads((folder / "workshop.json").read_bytes())
    agent = (folder / "ZombieBuddy.jar").read_bytes()
    if not isinstance(config, dict) or config.get("local") is not True or set(config) != {"local", "agent_sha256"}:
        raise ValueError("expected local package")
    if hashlib.sha256(agent).hexdigest() != config["agent_sha256"]:
        raise ValueError("local agent mismatch")
    # The test entry point calls the full production premain before handling the loading prompt.
    with ZipFile(BytesIO(agent)) as src, ZipFile(output, "x") as dst:
        if src.namelist().count("META-INF/MANIFEST.MF") != 1 or "LoadingClick.class" in src.namelist():
            raise ValueError("unexpected agent archive")
        for entry in src.infolist():
            data = src.read(entry)
            if entry.filename == "META-INF/MANIFEST.MF":
                old = b"Premain-Class: me.zed_0xff.zombie_buddy.Agent"
                if data.count(old) != 1:
                    raise ValueError("unexpected entry point")
                data = data.replace(old, b"Premain-Class: LoadingClick")
            dst.writestr(entry, data)
        dst.write(HERE / "world/LoadingClick.class", "LoadingClick.class")


def evidence(lines, previous):
    if len(lines) != 4 or lines[0] != ("CONTINUE " + previous[0] if previous else "NEW"):
        raise ValueError("wrong world action")
    states = [re.fullmatch(r"STATE ([0-9]+) (ZG-[0-9]+) ([0-9]+[.][0-9]+)", line) for line in lines[1:3]]
    live = re.fullmatch(r"LIVE ([0-9]+) ([0-9]+)", lines[3])
    if not all(states) or not live or int(live[1]) < 180 or int(live[2]) < 100:
        raise ValueError("incomplete gameplay")
    a, b = states
    identity = a[1], a[2]
    if identity != (b[1], b[2]) or float(a[3]) >= float(b[3]):
        raise ValueError("game did not advance")
    if previous and (identity != previous[:2] or float(a[3]) < previous[2]):
        raise ValueError("world, character, item or time changed on reload")
    return identity[0], identity[1], float(b[3])


def check_world(exe):
    settings = Path.home() / ".zombieguard/profile/options.ini"
    if not settings.is_file() or settings.is_symlink() or settings.stat().st_size > 1024 * 1024:
        return 78
    # Reuse only the player's existing decision. Never accept terms in the test.
    terms = re.findall(rb"^termsOfServiceVersion=[1-9][0-9]*\r?$", settings.read_bytes(), re.M)
    if len(terms) != 1:
        return 78
    game = json.loads(subprocess.check_output([exe, "discover"], timeout=30, stderr=subprocess.DEVNULL))
    with TemporaryDirectory(prefix="zg-world-") as tmp:
        home = Path(tmp).resolve()
        env = dict(os.environ, HOME=str(home), USERPROFILE=str(home), TMPDIR=str(home), TEMP=str(home),
                   TMP=str(home), SZB_GAME_DIR=game["root"])
        profile = home / ".zombieguard/profile"
        storage = profile / "mod_storage/zgsavetest"
        storage.mkdir(parents=True)
        # The unattended world must keep ticking if another window takes focus.
        (profile / "options.ini").write_bytes(
            terms[0].strip() + b"\nfocusloss=false\nfullScreen=false\nwidth=1280\nheight=720\n")
        agent = home / "Test.jar"
        make_test_agent(HERE.parent, agent)
        previous = None
        for phase in ("new", "continue"):
            print("world", phase, flush=True)
            (storage / "phase.txt").write_text(phase, encoding="ascii")
            result = storage / "result.txt"
            result.write_bytes(b"")
            child = subprocess.run([exe, "run", agent, HERE / "world/driver"], env=env,
                                   capture_output=True, timeout=360)
            if child.returncode:
                return child.returncode
            previous = evidence(result.read_text(encoding="ascii").splitlines(), previous)
            db = profile / "Saves/Sandbox" / previous[0] / "players.db"
            con = sqlite3.connect(db.as_uri() + "?mode=ro&immutable=1", uri=True)
            try:
                if con.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
                    raise ValueError("save database integrity")
                if con.execute("SELECT isDead, length(data)>0 FROM localPlayers").fetchall() != [(0, 1)]:
                    raise ValueError("expected one saved player")
            finally:
                con.close()
            print("PASS world", phase, flush=True)
    return 0


def check(exe):
    for stage, args in (("probe", []), ("ready", []), ("play-smoke", [HERE / "zbspec/fixture"]),
                        ("render-test", [HERE / "render"])):
        print(stage, flush=True)
        try:
            result = subprocess.run([exe, stage, *args], capture_output=True, timeout=210)
            if result.returncode:
                print("BLOCKED" if result.returncode == 78 else "FAIL", stage, "exit", result.returncode)
                return 78 if result.returncode == 78 else 1
            if not passed(stage, result.stdout):
                print("FAIL", stage, "unexpected result")
                return 1
        except (OSError, ValueError, subprocess.TimeoutExpired) as error:
            print("FAIL", stage, type(error).__name__)
            return 1
        print("PASS", stage)
    try:
        code = check_world(exe)
    except (OSError, ValueError, KeyError, BadZipFile, sqlite3.Error, subprocess.SubprocessError) as error:
        print("FAIL world", type(error).__name__)
        return 1
    if code == 78:
        print("BLOCKED world. Check the game requirements and existing terms decision.")
    elif code:
        print("FAIL world exit", code)
    return code


if __name__ == "__main__":
    if len(sys.argv) != 1 or platform.system() not in BINARY:
        raise SystemExit("Run check_game.py in the extracted local test package.")
    print(platform.system(), platform.machine())
    folder = HERE.parent.with_name("MacOS") if sys.platform == "darwin" else HERE.parent
    raise SystemExit(check(folder / BINARY[platform.system()]))
