#!/usr/bin/env python3
"""Publish reviewed launcher ZIPs and one existing Steam Workshop update together."""
import argparse
import json
from pathlib import Path
import re
import stat
import subprocess
import sys
import time
from zipfile import ZipFile

import workshop_meta as workshop
from package_launcher import MACOS_APP, ROOT, read_version, read_workshop_id, sha256_file

REPO = "gunjunlee/ZombieGuard-Releases"
API = f"repos/{REPO}/releases"


def assets(archives, version, item, agent):
    files = {}
    for path in archives:
        match = re.fullmatch(rf"ZombieGuard-{re.escape(version)}-(macos|windows|linux)-(arm64|x86_64)\.zip", path.name)
        if not match or path.name in {p.name for p in files}:
            raise ValueError(f"Unexpected or duplicate ZIP: {path.name}")
        checksum = path.with_suffix(".zip.sha256")
        for p in (path, checksum):
            if not stat.S_ISREG(workshop.safe(p).st_mode):
                raise ValueError(f"Expected regular file: {p}")
            files[p] = sha256_file(p)
        if checksum.read_text(encoding="ascii") != f"{files[path]}  {path.name}\n":
            raise ValueError(f"Wrong checksum: {path.name}")
        mac = match[1] == "macos"
        suffix = ".exe" if match[1] == "windows" else ""
        binaries = f"{MACOS_APP}/Contents/MacOS" if mac else path.stem
        prefix = f"{MACOS_APP}/Contents/Resources" if mac else path.stem
        required = {f"{prefix}/{name}" for name in (
            "workshop.json", "launcher-ui.jar", "LICENSE.txt", "CREDITS.txt", "SECURITY.md",
            "doc/PLAY.md", "THIRD_PARTY.txt")}
        required.update(f"{binaries}/{name}{suffix}" for name in (
            "szb-probe", "szb-scan", "szb-launch" if mac else "ZombieGuard"))
        if match[1] == "windows":
            required.add(f"{binaries}/szb-scan-worker.exe")
        optional = set()
        if mac:
            required.update({f"{MACOS_APP}/Contents/Info.plist", f"{MACOS_APP}/Contents/Resources/ZombieGuard.icns"})
            required.add(f"{MACOS_APP}/Contents/_CodeSignature/CodeResources")
            optional.add(f"{MACOS_APP}/Contents/CodeResources")
        with ZipFile(path) as z:
            entries = [i for i in z.infolist() if not i.is_dir()]
            names = {i.filename for i in entries}
            if (len(entries) != len(names) or names - optional != required
                    or any(stat.S_ISLNK(i.external_attr >> 16) or not i.file_size for i in entries)):
                raise ValueError(f"Unexpected archive contents: {path.name}")
            if json.loads(z.read(f"{prefix}/workshop.json")) != {"publishedfileid": int(item), "agent_sha256": agent}:
                raise ValueError(f"Workshop ID or JAR mismatch: {path.name}")
    guide = ROOT / "doc/ZombieGuard-Modding.md"
    if not workshop.read(guide.relative_to(ROOT)).strip():
        raise ValueError("Empty mod developer guide")
    files[guide] = sha256_file(guide)
    return files


def gh(*args):
    return subprocess.check_output(["gh", *args], cwd=ROOT, text=True)


def lookup(tag):
    return gh("api", "--hostname", "github.com", API, "--paginate", "--jq",
              f'.[] | select(.tag_name == "{tag}")')


def draft(tag, files):
    data = lookup(tag)
    if not data.strip():
        raise ValueError(f"Missing draft for {tag}")
    release = json.loads(data)
    expected = {p.name: "sha256:" + digest for p, digest in files.items()}
    uploaded = {a["name"]: a["digest"] for a in release["assets"]}
    if not release["draft"] or release["tag_name"] != tag or uploaded != expected:
        raise ValueError(f"Release is public or its assets differ: {tag}")
    return release["id"]


def wait_for_files(folder, payload, timeout=300):
    def matches(path, expected):
        info = workshop.safe(path)
        return stat.S_ISREG(info.st_mode) and info.st_size == len(expected) and path.read_bytes() == expected

    deadline = time.monotonic() + timeout
    while True:
        try:
            if all(matches(folder / p, data) for p, data in payload.items()):
                return
        except (FileNotFoundError, PermissionError):
            pass
        if time.monotonic() >= deadline:
            raise TimeoutError("Subscription not synced. Check Steam downloads and use --resume after verification.")
        time.sleep(3)


def publish(args, files, tag, payload):
    if args.publish:
        if lookup(tag).strip():
            raise ValueError(f"{tag} already exists. Check the draft before using --resume.")
        notes = (f"Steam Workshop https://steamcommunity.com/sharedfiles/filedetails/?id={args.update}\n\n"
                 "앱은 Assets에서 운영체제와 CPU에 맞는 ZIP을 선택하세요.\n"
                 "Download the ZIP for your OS and CPU under Assets.\n\n"
                 "모드 개발 가이드 / Mod developer guide · ZombieGuard-Modding.md (한국어 / English)\n\nSHA-256\n\n" +
                 "\n".join(f"    {digest}  {path.name}" for path, digest in files.items() if path.suffix in {".zip", ".md"}))
        gh("release", "create", tag, "--repo", "github.com/" + REPO, "--draft", "--target", "main",
           "--title", f"ZombieGuard {tag[1:]}", "--notes", notes, *map(str, files))
    release_id = draft(tag, files)
    if args.publish:
        subprocess.run([sys.executable, "scripts/upload_workshop.py", "--steamcmd", args.steamcmd,
                        "--account", args.account, "--update", args.update], cwd=ROOT, check=True)
    print("Waiting for Steam to sync the subscription...", flush=True)
    wait_for_files(args.subscription, payload)
    if draft(tag, files) != release_id:
        raise ValueError("Draft changed during upload")
    print(gh("api", "--hostname", "github.com", "--method", "PATCH", f"{API}/{release_id}",
             "-F", "draft=false", "--jq", ".html_url").strip())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archives", nargs="+", type=Path)
    parser.add_argument("--update", required=True, help="Existing Workshop ID")
    parser.add_argument("--steamcmd")
    parser.add_argument("--account")
    parser.add_argument("--subscription", type=Path, help="Steam workshop/content/108600/<ID> directory")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--publish", action="store_true", help="Create draft, upload to Steam and publish after sync")
    action.add_argument("--resume", action="store_true", help="Verify and publish the existing draft without uploading to Steam")
    args = parser.parse_args()
    if args.update != str(read_workshop_id(ROOT)):
        parser.error("Wrong Workshop ID")
    workshop.check()
    version = read_version(ROOT)
    files = assets([p.absolute() for p in args.archives], version, args.update, sha256_file(workshop.STAGE / workshop.JAR))
    print(f"v{version} -> {REPO}", *(p.name for p in files), sep="\n")
    if not (args.publish or args.resume):
        print("Dry run only. No upload.")
        return
    if args.publish and not (args.steamcmd and Path(args.steamcmd).expanduser().is_file() and re.fullmatch(r"[a-zA-Z0-9_]+", args.account or "")):
        parser.error("Supply --steamcmd and --account")
    if not args.subscription or not args.subscription.is_dir() or not args.subscription.resolve(strict=True).match(f"workshop/content/108600/{args.update}"):
        parser.error("Supply the installed Steam subscription folder for this item")
    subprocess.run([sys.executable, "scripts/security-contract-hash.py", "--check"], cwd=ROOT, check=True)
    payload = {p.relative_to("Contents"): (workshop.STAGE / p).read_bytes()
               for p in workshop.FILES if p.parts[0] == "Contents"}
    publish(args, files, "v" + version, payload)


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        sys.exit(f"release: {exc}")
