"""Check a native debug build on CI without installing Steam or the game."""
import argparse
from functools import partial
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
from tempfile import TemporaryDirectory

from launcher_notices import collect

ROOT = Path(__file__).resolve().parents[1]


def profile_command(exe, env, key, *args, ok=True):
    proc = subprocess.run([exe, "--profile", key, *args], env=env, capture_output=True, timeout=120)
    if (proc.returncode == 0) != ok:
        raise AssertionError((args[0], proc.returncode, proc.stdout[-500:], proc.stderr[-500:]))
    return proc.stdout.strip().decode("ascii")


def check_transfers(exe, home):
    profiles = home / ".zombieguard/profiles"
    a, b = "a" * 32, "b" * 32
    for key in (a, b):
        (profiles / key).mkdir(parents=True)
    env = dict(os.environ, HOME=str(home), USERPROFILE=str(home))
    invoke = partial(profile_command, exe, env)
    source = home / "Zomboid"
    world = source / "Saves/Sandbox/한글 월드"
    (world / "map").mkdir(parents=True)
    for name in ("map_ver.bin", "players.db"):
        (world / name).write_bytes(b"data")
    (source / "options.ini").write_bytes(b"volume=8")
    data = profiles / a / "profile"
    before = invoke(a, "backup")
    invoke(a, "import", "worlds", "Sandbox/한글 월드")
    assert (data / "Saves/Sandbox/한글 월드/players.db").read_bytes() == b"data"
    assert not (data / "options.ini").exists()
    settings = invoke(a, "import", "settings")
    assert settings.endswith("-settings")
    assert not (profiles / a / "backups" / settings / "profile").exists()
    player = data / "Saves/Sandbox/한글 월드/players.db"
    player.write_bytes(b"new progress")
    redo = invoke(a, "restore", settings)
    assert not (data / "options.ini").exists() and player.read_bytes() == b"new progress"
    invoke(a, "restore", redo)
    assert player.read_bytes() == b"new progress"
    player.write_bytes(b"data")
    assert (data / "options.ini").read_bytes() == b"volume=8"
    invoke(b, "restore", before, ok=False)
    undo = invoke(a, "restore", before)
    assert not (data / "options.ini").exists() and not (data / "Saves/Sandbox").exists()
    invoke(a, "restore", undo)
    assert (data / "options.ini").read_bytes() == b"volume=8"
    assert (world / "players.db").read_bytes() == b"data"
    assert (data / "Saves/Sandbox/한글 월드/players.db").read_bytes() == b"data"
    if os.name == "nt":
        # A junction is a reparse point even when the OS reports a directory.
        subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", "linked", "map"],
                       cwd=world, check=True, capture_output=True)
        invoke(a, "import", "worlds", "Sandbox/한글 월드", ok=False)
        (world / "linked").rmdir()
    print("PASS profile save and settings import, backup, restore and undo")


def check_profiles(base, exe, env, guard, home):
    profiles = home / ".zombieguard/profiles"
    a, b, both = ("a" * 32, "b" * 32, "c" * 32)
    for key in (a, b, both):
        (profiles / key).mkdir(parents=True)

    invoke = partial(profile_command, exe, env)

    one, two = base / "SampleA", base / "SampleB"
    for mod in (one, two):
        mod.mkdir()
        (mod / "mod.info").write_text(f"id={mod.name}\n")
    (one / "fixture.txt").write_text("original")
    invoke(a, "install-mods", one)
    (one / "fixture.txt").write_text("updated outside profile")
    invoke(b, "install-mods", two)
    invoke(both, "copy-mods", a)
    invoke(both, "install-mods", one, two)
    (two / "broken.jar").write_bytes(b"bad archive")
    invoke(a, "install-mods", two, ok=False)
    invoke("../profile", "clear-mods", ok=False)
    invoke("d" * 32, "clear-mods", ok=False)
    invoke(b, "run", guard, one, ok=False)
    shutil.rmtree(one)
    shutil.rmtree(two)
    # Exercise the UI path with a synthetic package and an unrelated local mod.
    extra = home / "Zomboid/mods/Unselected/42"
    extra.mkdir(parents=True)
    (extra / "mod.info").write_text("id=Unselected\n")
    shutil.copy2(exe.with_name("szb-scan" + exe.suffix), base)
    if os.name == "nt":
        shutil.copy2(exe.with_name("szb-scan-worker.exe"), base)
    shutil.copy2(guard, base / "ZombieBuddy.jar")
    (base / "workshop.json").write_text(json.dumps({
        "local": True, "agent_sha256": hashlib.sha256(guard.read_bytes()).hexdigest()
    }))

    if os.name == "nt":
        result = subprocess.check_output([base / exe.name, "ready"], env=env, timeout=120)
        if result.strip() != b"ready":
            raise SystemExit("Windows packaged AppContainer readiness check failed")

    # PZ resolves Lua files to their real paths before looking them up relative to cwd.
    work = Path(env["SZB_GAME_DIR"])
    if platform.system() == "Darwin":
        work /= "Java"
    lua = work / "media/lua/shared"
    lua.mkdir(parents=True)
    (lua / "fixture.lua").write_text("-- fixture")
    toys = ROOT / "tests/toys"
    camera = toys / "Camera/install.command"
    speed = toys / "Speed/install.bat"
    (work / "media/settings.txt").write_text("original")
    (work / "media/remove.txt").write_text("remove")
    (work / "media/omit.txt").write_text("omit")
    invoke(a, "install-script", camera)
    invoke(b, "install-script", speed)
    invoke(both, "copy-profile", a, "environment")
    invoke(both, "install-script", speed)
    invoke(both, "install-script", toys / "Plain/install.sh")
    scripts = sorted(toys.glob("*/install.*"))
    assert len(scripts) == 13
    for script in scripts:
        if script.parent.name not in {"Camera", "Speed", "Plain"}:
            invoke(a, "install-script", script, ok=False)
    print("PASS toy installers and rejection cases", flush=True)

    package = base / "shell recipe"
    package.mkdir()
    script = package / ("setup.cmd" if os.name == "nt" else "setup.sh")
    (package / "input.txt").write_text("private")
    secret = home / "outside.txt"
    secret.write_text("outside")
    if os.name == "nt":
        script.write_text("echo escaped > shell.txt")
        invoke(a, "shell", script, ok=False)
        invoke(a, "multiplayer", "127.0.0.1:16261", ok=False)
        invoke(a, "multiplayer-ui", "127.0.0.1:16261", "4", "auto", ok=False)
        assert not (profiles / a / "environment/steps/0001").exists()
        print("PASS Windows CMD and multiplayer blocked", flush=True)
    else:
        recipe = f"""set -eu
test ! -r '{secret}'
test -z "${{SZB_HOST_SECRET:-}}"
test "$(cat media/settings.txt)" = original
for f in settings; do cp "$MOD_DIR/input.txt" "media/$f.txt"; done
rm media/remove.txt
echo media/omit.txt > zombieguard.remove
printf 'shell' > shell.txt
"""
        script.write_text(recipe)
        plan = package / "Zombiefile.zg"
        finish = package / ("finish.cmd" if os.name == "nt" else "finish.sh")
        finish.write_text("if not exist shell.txt exit /b 1\n>done.txt echo done" if os.name == "nt"
                          else "test -f shell.txt\nprintf done > done.txt")
        digest = hashlib.sha256((work / "projectzomboid.jar").read_bytes()).hexdigest()
        plan.write_text(f"FROM {digest}\nRUN {script.name}\nRUN {finish.name}\n")
        invoke(a, "shell", plan)
        step = profiles / a / "environment/steps/0001"
        for name, value in [("shell.txt", b"shell"), ("done.txt", b"done"), ("media/settings.txt", b"private")]:
            actual = (step / "files" / name).read_bytes()
            assert actual.strip() == value, (name, actual[:80])
        removed = [Path(name) for name in json.loads((step / "removed.json").read_bytes())]
        assert removed == [Path("media/omit.txt"), Path("media/remove.txt")], removed
        assert not (step / "files/zombieguard.remove").exists()
        assert (work / "media/omit.txt").read_text() == "omit"
        for invalid in ("../outside.txt", "projectzomboid.jar", "zombieguard.args", "missing.txt"):
            script.write_text(f">zombieguard.remove echo {invalid}\n")
            invoke(a, "shell", script, ok=False)
        plan.write_text(f"FROM {'0' * 64}\nRUN {script.name}\n")
        invoke(a, "shell", plan, ok=False)
        plan.write_text("FROM game\nRUN ../not-a-script.sh\n")
        invoke(a, "shell", plan, ok=False)
        assert (work / "media/settings.txt").read_text() == "original"
        assert (work / "media/remove.txt").is_file() and not (work / "shell.txt").exists()
        assert secret.read_text() == "outside"
        script.write_text("@echo off\necho ready" if os.name == "nt" else "pwd")
        invoke(a, "shell", script)
        script.write_text("echo fail > shell.txt\n" + ("exit /b 7" if os.name == "nt" else "exit 7"))
        invoke(a, "shell", script, ok=False)
        python = package / "install.py"
        python.write_text("print('unexpected execution')")
        invoke(a, "shell", python, ok=False)
        plan.write_text("FROM game\nRUN install.py\n")
        invoke(a, "shell", plan, ok=False)
    invoke(a, "add-agent", guard, ok=False)
    invoke(a, "--agent", "0" * 64, "play-ui", "4", "auto", ok=False)
    script.write_text("echo -javaagent:extra.jar > zombieguard.args")
    invoke(a, "shell", script, ok=False)
    script.write_text("echo bad > projectzomboid.jar")
    invoke(a, "shell", script, ok=False)
    if os.name != "nt":
        script.write_text("ln -s media/settings.txt linked.txt")
        invoke(a, "shell", script, ok=False)
    invoke(a, "remove-step", "../", ok=False)
    invoke(both, "remove-step", "2")
    (work / "media/settings.txt").write_text("new source")
    print("PASS installer policy, independent installation, rollback and removal", flush=True)

    def play(key, expected, state, engine):
        with subprocess.Popen([base / exe.name, "--profile", key, "play-ui", "4", "auto"],
                              stdin=subprocess.PIPE, env=env) as app:
            if code := app.wait(timeout=120):
                error = profiles / key / "profile/mod_storage/failure.txt"
                detail = error.read_text(encoding="utf-8")[:1500] if error.is_file() else "no fixture report"
                raise AssertionError((engine, code, detail))
        data = profiles / key / "profile"
        assert (data / "Saves/Sandbox/내 월드/check.txt").read_text() == state
        assert (data / "mod_storage/fixture.txt").read_text() == expected

        assert (data / "mod_storage/engine.txt").read_text() == engine

    # An options-only installation must not rebuild the game tree on launch.
    plain = "8" * 32
    (profiles / plain).mkdir()
    invoke(plain, "install-mods")
    script.write_text("echo -Dzg.mod.reuse=true >> zombieguard.args")
    invoke(plain, "install-script", script)
    frozen = profiles / plain / "instance/game/projectzomboid.jar"
    identity = frozen.stat().st_ino
    for state in ("new", "restored"):
        play(plain, "", state, "")
        assert frozen.stat().st_ino == identity
        assert not (frozen.parent / "zombieguard.args").exists()
        assert (profiles / plain / "profile/mod_storage/reuse.txt").read_text() == "instance"
    if os.name != "nt":
        invoke(plain, "reset-environment")
        script.write_text("echo modified > media/settings.txt")
        invoke(plain, "shell", script)
        assert (frozen.parent / "media/settings.txt").read_text() == "new source"
        assert (work / "media/settings.txt").read_text() == "new source"
    print("PASS read-only game reuse, independent settings and shell copy")

    camera_engine = "Camera" if os.name == "nt" else "CameraShell"
    play(a, "Aoriginal", "new", camera_engine)
    for i, parts in enumerate([["settings"], ["saves"], ["settings", "saves"]], 4):
        target = str(i) * 32
        dest = profiles / target
        dest.mkdir()
        invoke(target, "copy-profile", a, *parts)
        data = dest / "profile"
        assert (data / "options.ini").exists() == ("settings" in parts)
        assert (data / "mod_storage/engine.txt").exists() == ("settings" in parts)
        world = data / "Saves/Sandbox/내 월드/check.txt"
        assert world.exists() == ("saves" in parts)
        if world.exists():
            world.write_text("independent")
        (dest / "name.txt").write_text("published")
        invoke(target, "copy-profile", a, *parts, ok=False)
    clone = "7" * 32
    (profiles / clone).mkdir()
    invoke(clone, "install-mods")
    invoke(clone, "copy-profile", a, "environment")
    if os.name != "nt":
        invoke(a, "remove-step", "1")
    assert (profiles / a / "environment/steps/0000").is_dir()
    assert not (profiles / a / "environment/steps/0001").exists()
    (home / ".zombieguard/active-profile").write_text(a)
    (profiles / a / "name.txt").write_text("A")
    invoke(a, "delete-profile", ok=False)
    (home / ".zombieguard/active-profile").unlink()
    invoke(a, "reset-environment")
    invoke(target, "rename-profile", "Renamed")
    assert (dest / "name.txt").read_text() == "Renamed"
    invoke(target, "delete-profile")
    assert not dest.exists()
    play(b, "B", "new", "Speed")
    play(clone, "", "new", camera_engine)
    invoke(a, "clear-mods")
    play(both, "AoriginalB", "new", "CameraSpeed")
    play(a, "", "restored", "")
    invoke(both, "remove-step", "0")
    play(both, "AoriginalB", "restored", "Speed")
    assert (home / ".zombieguard/profile/Saves/Sandbox/내 월드/check.txt").read_text() == "restored"
    print("PASS isolated profile installs, clone, failed install rollback, independent saves and settings")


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
    mod = base / "테스트 모드"
    mod.mkdir()
    (mod / "mod.info").write_text("id=ScanTest\n", encoding="ascii")
    # A package missing its scanner must stop before opening the profile or launching Java.
    for name in ("szb-launch", "szb-probe"):
        shutil.copy2(exe.with_name(name + exe.suffix), base)
    missing = subprocess.run([base / exe.name, "run", guard, mod], env=env, capture_output=True, timeout=120)
    if not missing.returncode or profile.exists() or b"mod scanner" not in missing.stderr:
        raise SystemExit("Missing scanner did not block game startup")
    bad = mod / "broken.jar"
    bad.write_bytes(b"invalid archive")
    rejected = subprocess.run([exe, "run", guard, mod], env=env, capture_output=True, timeout=120)
    if not rejected.returncode or profile.exists() or b"mod scan rejected" not in rejected.stderr:
        raise SystemExit("Rejected archive reached game startup")
    bad.unlink()
    cached = home / ".zombieguard/instance/game/projectzomboid.jar"
    for expected in ("new", "restored"):
        subprocess.run([exe, "run", guard, mod], env=env, check=True, timeout=120)
        if os.name == "nt":
            if expected == "new":
                identity = cached.stat().st_ino
            else:
                assert cached.stat().st_ino == identity, "unchanged game cache rebuilt"
        if (profile / "Saves/Sandbox/내 월드/check.txt").read_bytes() != expected.encode():
            raise SystemExit("Unexpected save after launcher exit")
    print("PASS two launcher sessions, saved settings and Korean world path (no game)")
    check_profiles(base, exe, env, guard, home)


def check(base, session=False):
    system = platform.system()
    suffix = ".exe" if system == "Windows" else ""
    exe = ROOT / "runtime/target/debug" / ("szb-launch" + suffix)
    check_transfers(exe, base / "transfers")
    steam = base / "게임 설치/steamapps"
    root = steam / "common/ProjectZomboid"
    if system == "Darwin":
        root /= "Project Zomboid.app/Contents"
        work = natives = root / "Java"
        arch = "aarch64" if platform.machine() == "arm64" else "x86_64"
        java = root / f"PlugIns/jre-{arch}/Contents/Home/bin/java"
    else:
        if system == "Linux":
            root /= "projectzomboid"
        work = root
        natives = root if system == "Windows" else root / "natives"
        java = root / "jre64/bin" / ("java" + suffix)
    natives.mkdir(parents=True)
    if system == "Windows":
        (root / "ZGFixture.dll").write_bytes(b"fixture")
    elif system == "Linux":
        (natives / "ZGFixture.so").write_bytes(b"fixture")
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
