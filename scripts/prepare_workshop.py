#!/usr/bin/env python3
"""Stage a private new Workshop item or update an existing item. No uploads."""
import argparse
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

from workshop_meta import STAGE, VDF, JAR, PATHS, inspect_stage, payload, check
from workshop_audit import audit_jar


def prepare(clear):
    found = inspect_stage()
    if STAGE.exists() and found != PATHS:
        raise ValueError("Refusing to replace an incomplete or unknown Workshop tree")
    if clear and not STAGE.exists():
        return
    STAGE.parent.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=STAGE.parent) as tmp:
        fresh, previous = Path(tmp) / "fresh", Path(tmp) / "previous"
        if not clear:
            for name, data in payload().items():
                path = fresh / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
            audit_jar(fresh / JAR)
        if STAGE.exists():
            STAGE.rename(previous)
        if not clear:
            try:
                fresh.rename(STAGE)
                check()
            except Exception:
                if STAGE.exists():
                    STAGE.rename(fresh)
                if previous.exists():
                    previous.rename(STAGE)
                raise
            print(f"SteamCMD build file: {VDF}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--clear", action="store_true", help="remove only the validated staging tree")
    try:
        prepare(parser.parse_args().clear)
    except Exception as e:
        sys.exit(f"prepare_workshop: {e}")
