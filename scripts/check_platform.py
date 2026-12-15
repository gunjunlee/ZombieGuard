"""Check a native debug build on CI without installing Steam or the game."""
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
from tempfile import TemporaryDirectory

from launcher_notices import collect

ROOT = Path(__file__).resolve().parents[1]


def check_session(base, exe, env, work, java):
    tools = Path(os.environ["SZB_TEST_JDK"]) / "bin"
    guard = Path(os.environ["SZB_TEST_FIXTURES"]) / "guard-agent.jar"
    jre = java.parents[1]
    # Windows JDK tools can replace Korean command-line characters with '?'.
    # Let Python place both outputs at the exact installation paths being tested.
    subprocess.run([tools / "jlink", "--add-modules", "java.instrument", "--output", "jre"],
                   cwd=base, check=True, timeout=120)
    subprocess.run([tools / "javac", "-encoding", "UTF-8", "-d", "classes",
                    ROOT / "tests/compat/MainScreenState.java"], cwd=base, check=True, timeout=60)
    subprocess.run([tools / "jar", "--create", "--file", "fixture.jar", "-C", "classes", "."],
                   cwd=base, check=True, timeout=60)
    jre.parent.mkdir(parents=True, exist_ok=True)
    (base / "jre").rename(jre)
    (base / "fixture.jar").replace(work / "projectzomboid.jar")
    home = base / "user"
    home.mkdir()
    env.update(HOME=str(home), USERPROFILE=str(home))
    profile = home / ".zombieguard/profile"
    for expected in ("new", "restored"):
        subprocess.run([exe, "run", guard], env=env, check=True, timeout=120)
        if (profile / "Saves/Sandbox/내 월드/check.txt").read_bytes() != expected.encode():
            raise SystemExit("Unexpected save after launcher exit")
    print("PASS two launcher sessions, saved settings and Korean world path (no game)")


def check(base, session=False):
    system = platform.system()
    suffix = ".exe" if system == "Windows" else ""
    exe = ROOT / "runtime/target/debug" / ("szb-launch" + suffix)
    steam = base / "게임 설치/steamapps"
    root = steam / "common/ProjectZomboid"
    if system == "Darwin":
        root /= "Project Zomboid.app/Contents"
        work = natives = root / "Java"
        arch = "aarch64" if platform.machine() == "arm64" else "x86_64"
        java = root / f"PlugIns/jre-{arch}/Contents/Home/bin/java"
    else:
        work = root
        natives = root / {"Linux": "linux64", "Windows": "win64"}[system]
        java = root / "jre64/bin" / ("java" + suffix)
    natives.mkdir(parents=True)
    (work / "media").mkdir()
    (work / "projectzomboid.jar").touch()
    (steam / "appmanifest_108600.acf").write_bytes(b'"buildid" "12345"\n')
    env = dict(os.environ, SZB_GAME_DIR=str(root))
    cmd = [exe, "discover"]
    missing = subprocess.run(cmd, env=env, capture_output=True, timeout=15)
    if missing.returncode == 0 or b"bundled JVM" not in missing.stderr:
        raise SystemExit("Missing bundled Java was not rejected")
    if session:
        check_session(base, exe, env, work, java)
    else:
        java.parent.mkdir(parents=True)
        java.touch()
    game = json.loads(subprocess.check_output(cmd, env=env, timeout=15))
    if (game["steam_build_id"] != "12345" or not java.samefile(game["java"])
            or not work.samefile(game["working_dir"]) or not natives.samefile(game["native_dir"])):
        raise SystemExit("Unexpected Steam installation layout")
    print("PASS game discovery and missing Java check")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--session", action="store_true", help="exercise two JVM launches with the guard agent")
    args = parser.parse_args()
    with TemporaryDirectory() as tmp:
        check(Path(tmp).resolve(), args.session)
    if not args.session:
        print("PASS native dependency notices", len(collect(ROOT)), "bytes")
