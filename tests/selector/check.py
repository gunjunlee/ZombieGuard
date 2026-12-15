"""Local macOS check of the packaged launcher against a licensed B42 install."""
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

DRIVER = Path(__file__).resolve().parent / "driver"


def mod(root, mod_id, name, code, requires=""):
    path = root / "42.20"
    scripts = path / "media/lua/client"
    scripts.mkdir(parents=True)
    (path / "mod.info").write_text(f"id={mod_id}\nname={name}\n{requires}\n")
    (scripts / f"{mod_id}.lua").write_text(code)


def check(exe, home):
    staged = home / "Zomboid/Workshop/One/Contents/mods"
    local = home / "Zomboid/mods"
    mod(staged / "One", "ZGCheckSample", "First priority", "ZGCheckLoaded = true", r"require=\ZGCheckBase")
    mod(staged / "Two", "ZGCheckBase", "Test dependency", "ZGCheckDependency = true")
    # B42 validates the real common/media path when a tile pack is activated on reload.
    tiles = staged / "Two/common/media"
    tiles.mkdir(parents=True)
    (tiles / "tileGeometry.txt").write_text("tileGeometry\n{\n    VERSION = 2,\n}\n")
    mod(local / "Three", "ZGCheckSample", "Shadowed", 'error("wrong duplicate")')
    mod(local / "Four", "ZGCheckLocal", "Local", 'error("inactive mod ran")')
    town = local / "Four/common/media/maps/ZG Test Town"
    town.mkdir(parents=True)
    (town / "map.info").write_text("title=ZG Test Town\nlots=Muldraugh, KY\n")
    profile = home / ".zombieguard/profile"
    storage = profile / "mod_storage/zgselectiontest"
    storage.mkdir(parents=True)
    env = dict(os.environ, HOME=str(home))
    for step in ("enable", "disable", "verify"):
        (storage / "zg-mode.txt").write_text(step)
        report = storage / "zg-check.txt"
        report.write_text("")
        with subprocess.Popen([exe, "play-ui", "4", "1280x720", DRIVER], env=env, stdin=subprocess.PIPE) as app:
            try:
                rc = app.wait(timeout=150)
            finally:
                app.stdin.close()
        lines = report.read_text().splitlines()
        print(step, *lines, flush=True)
        expected = ["PASS loaded" if step == "enable" else "PASS verify"]
        if step != "verify":
            expected.insert(0, "TOGGLED " + step)
        if rc or [s for s in lines if not s.startswith("LIST ")] != expected:
            raise SystemExit("Game selector check failed")
        saved = (profile / "active-mods.txt").read_text().splitlines()
        if set(saved) != ({"ZGCheckSample", "ZGCheckBase"} if step == "enable" else set()):
            raise SystemExit("Selection did not persist correctly")


if __name__ == "__main__":
    if sys.platform != "darwin" or len(sys.argv) != 2 or not os.environ.get("SZB_GAME_DIR"):
        raise SystemExit("Set SZB_GAME_DIR on macOS and pass the packaged szb-launch")
    with TemporaryDirectory() as tmp:
        check(Path(sys.argv[1]).resolve(strict=True), Path(tmp).resolve())
