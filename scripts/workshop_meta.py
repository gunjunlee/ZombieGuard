#!/usr/bin/env python3
"""Render SteamCMD metadata locally, or verify the exact staged payload."""
import argparse
from pathlib import Path
import re
import stat
import sys

from workshop_audit import audit_jar

ROOT = Path(__file__).resolve().parents[1]
STAGE = ROOT / "build/workshop"
VDF = STAGE / "zombiebuddy.vdf"
MOD = Path("Contents/mods/ZombieBuddy")
JAR = MOD / "libs/ZombieBuddy.jar"
FILES = {MOD / name: name for name in (
    "42/mod.info", "42/icon_beta_128.png", "42/icon_beta_256.png",
    "42/media/lua/client/ZombieBuddy.lua", "42/media/lua/client/ZombieBuddy_Options.lua",
    "common/media/lua/shared/Translate/EN/UI.json", "LICENSE.txt", "CREDITS.txt",
)}
FILES[JAR] = "java/build/jdk25/libs/ZombieBuddy.jar"
FILES[Path("preview.png")] = "42/icon_beta_256.png"
PATHS = set(FILES) | {Path(VDF.name), Path("workshop.txt")}
DIRS = {d for p in PATHS for d in p.parents}


def safe(path):
    s = path.lstat()
    if stat.S_ISLNK(s.st_mode) or getattr(s, "st_file_attributes", 0) & 0x400:
        raise ValueError(f"symlink or reparse point: {path}")
    return s


def read(name):
    path = ROOT
    for part in Path(name).parts:
        path /= part
        info = safe(path)
    if not stat.S_ISREG(info.st_mode):
        raise ValueError(f"Expected file: {path}")
    return path.read_bytes()


def validate_id(value):
    if (not re.fullmatch(r"0|[1-9][0-9]{0,19}", value) or int(value) >= 2**64
            or value == "3619862853"):
        raise ValueError(f"Invalid or upstream Workshop ID {value!r}")
    return value


def item_id():
    return validate_id(read("workshop/item_id.txt").decode().rstrip("\r\n"))


def staged_id():
    ids = re.findall(r'^\s*"publishedfileid"\s+"([0-9]+)"\s*$', VDF.read_text(encoding="utf-8"), re.M)
    if len(ids) != 1:
        raise ValueError("Check the Workshop item ID in Steam before restaging")
    return validate_id(ids[0])


def descriptions(version):
    result = {}
    for lang in ("ko", "en"):
        body = read(f"workshop/description.{lang}.txt").decode().strip()
        if not all(s in body for s in ("ZombieBuddy", "Andrey", "Zaikin", "MIT", "zed-0xff/ZombieBuddy")):
            raise ValueError(f"Missing ZombieBuddy author, license or source in Workshop description ({lang})")
        result[lang] = f"ZombieGuard {version}\n\n{body}"
    return result


def vdf():
    item = item_id()
    title, version = (read(n).decode().strip() for n in ("workshop/title.txt", "java/VERSION"))
    if not title or not version or "\n" in title or "\n" in version:
        raise ValueError("Invalid title or version")
    fields = dict(appid="108600", publishedfileid=item, contentfolder=str(STAGE / "Contents"),
                  previewfile=str(STAGE / "preview.png"), title=title,
                  description=descriptions(version)["en"],
                  changenote=version)
    if item == "0":
        fields["visibility"] = "2"  # Only new items request a visibility change.
    lines = ['"workshopitem"', "{"]
    for key, value in fields.items():
        if any(ord(c) < 32 and c != "\n" for c in value):
            raise ValueError(f"Control character in {key}")
        value = value.replace("\\", "\\\\").replace('"', '\\"')
        lines.append(f'    "{key}" "{value}"')
    return "\n".join(lines) + "\n}\n"


def payload():
    files = {rel: read(src) for rel, src in FILES.items()}
    files[Path("workshop.txt")] = f"id={item_id()}\n".encode()
    files[Path(VDF.name)] = vdf().encode()
    return files


def inspect_stage():
    """Never descend into a link or remove an unknown file, even during cleanup."""
    for path in (STAGE.parent, STAGE):
        try:
            if not stat.S_ISDIR(safe(path).st_mode):
                raise ValueError(f"Expected directory: {path}")
        except FileNotFoundError:
            return set()
    found = set()
    pending = [STAGE]
    while pending:
        for p in pending.pop().iterdir():
            rel = p.relative_to(STAGE)
            s = safe(p)
            if stat.S_ISDIR(s.st_mode) and rel in DIRS:
                pending.append(p)
            elif stat.S_ISREG(s.st_mode) and rel in PATHS and s.st_nlink == 1:
                found.add(rel)
            else:
                raise ValueError(f"Unexpected or linked staging entry: {rel}")
    if Path(VDF.name) in found and (assigned := staged_id()) not in ("0", item_id()):
        raise ValueError(f"Preserve SteamCMD publishedfileid {assigned} in workshop/item_id.txt first")
    return found


def check():
    if inspect_stage() != PATHS:
        raise ValueError("Incomplete staging tree. Run scripts/prepare_workshop.py")
    for name, expected in payload().items():
        if (STAGE / name).read_bytes() != expected:
            raise ValueError(f"Staged file differs: {name}")
    audit_jar(STAGE / JAR)
    print(f"Verified {len(PATHS)} files for Workshop ID {item_id()}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--description", choices=("ko", "en"))
    try:
        args = parser.parse_args()
        if args.check:
            check()
        elif args.description:
            print(descriptions(read("java/VERSION").decode().strip())[args.description])
        else:
            print(vdf(), end="")
    except Exception as e:
        sys.exit(f"workshop_meta: {e}")
