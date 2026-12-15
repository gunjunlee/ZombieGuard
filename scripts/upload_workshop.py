#!/usr/bin/env python3
"""Check a SteamCMD upload. Only --create-private or --update ID invokes SteamCMD."""
import argparse
from pathlib import Path
import re
import subprocess
import sys

from workshop_meta import VDF, check, item_id, safe, staged_id


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--steamcmd", type=Path, help="path to steamcmd.sh or steamcmd.exe")
    parser.add_argument("--account", help="Steam login name only. Enter credentials in SteamCMD.")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--create-private", action="store_true")
    action.add_argument("--update", metavar="ID")
    args = parser.parse_args()
    check()
    item = item_id()
    if not args.create_private and args.update is None:
        print(f"Dry run only. SteamCMD input: {VDF}")
        return
    if (item == "0" and not args.create_private) or (item != "0" and args.update != item):
        parser.error("Target does not match workshop/item_id.txt")
    if not args.steamcmd or not re.fullmatch(r"[a-zA-Z0-9_]+", args.account or ""):
        parser.error("Supply --steamcmd PATH and --account NAME")
    program = args.steamcmd.expanduser()
    safe(program)
    if not program.is_file():
        parser.error("SteamCMD must be a regular file")
    program = program.resolve(strict=True)
    subprocess.run([str(program), "+login", args.account, "+workshop_build_item",
                    str(VDF), "+quit"], cwd=program.parent, check=True)
    print("SteamCMD exited. Confirm the result and visibility in Steam Workshop.")
    assigned = staged_id()
    if assigned == "0" or (item != "0" and assigned != item):
        sys.exit("Workshop ID not confirmed. Check Steam before attempting another upload.")
    if item == "0":
        print(f"Verify ownership of {assigned} and record it in workshop/item_id.txt before restaging.")


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        sys.exit(f"upload_workshop: {exc}")
