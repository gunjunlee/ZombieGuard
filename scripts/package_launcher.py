#!/usr/bin/env python3
"""Package the native launcher. Mac distribution builds submit the signed app to Apple for notarization."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import plistlib
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

import launcher_notices

ROOT = Path(__file__).resolve().parent.parent
TOOLS = Path.home() / ".local/share/zombieguard/toolchains"
MINGW = TOOLS / "llvm-mingw-20261215-ucrt-macos-universal"
UPSTREAM_WORKSHOP_ID = 3619862853
MACOS_APP = "ZombieGuard.app"
LOCAL_CHECKS = (
    "check_game.py",
    "render/42/mod.info",
    "render/42/media/lua/client/SZBRenderTest.lua",
    "world/driver/42/mod.info",
    "world/driver/42/media/lua/client/ZGSaveTest.lua",
    "zbspec/LICENSE-ZBSpec.txt",
    "zbspec/fixture/42/mod.info",
    "zbspec/fixture/common/media/lua/client/ZBSpecFixture.lua",
)


class PackageError(Exception):
    pass


def regular_file(path: Path, label: str) -> Path:
    if path.is_symlink() or not path.is_file():
        raise PackageError(f"{label} must be a regular non-symlink file")
    return path


def read_workshop_id(root: Path) -> int:
    path = regular_file(root / "workshop" / "item_id.txt", "workshop/item_id.txt")
    raw = path.read_text(encoding="utf-8").strip()
    if not re.fullmatch(r"0|[1-9][0-9]{0,19}", raw) or int(raw) >= 2**64:
        raise PackageError("workshop/item_id.txt must contain a decimal Workshop ID")
    item_id = int(raw)
    if item_id == 0:
        raise PackageError("workshop/item_id.txt contains 0 (new-item placeholder); set a nonzero Workshop ID")
    if item_id == UPSTREAM_WORKSHOP_ID:
        raise PackageError(f"refusing upstream Workshop ID {UPSTREAM_WORKSHOP_ID}")
    return item_id


def read_version(root: Path) -> str:
    path = regular_file(root / "java" / "VERSION", "java/VERSION")
    version = path.read_text(encoding="utf-8").strip()
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[a-zA-Z0-9.-]+)?", version):
        raise PackageError("java/VERSION must be a nonempty filename-safe version")
    return version


def platform_name(system: str | None = None) -> str:
    name = (system or platform.system()).lower()
    names = {"darwin": "macos", "linux": "linux", "windows": "windows"}
    if name not in names:
        raise PackageError(f"unsupported platform: {system or platform.system()}")
    return names[name]


def arch_name(machine: str | None = None) -> str:
    value = (machine or platform.machine()).lower()
    names = {
        "arm64": "arm64",
        "aarch64": "arm64",
        "x86_64": "x86_64",
        "amd64": "x86_64",
        "x64": "x86_64",
    }
    if value not in names:
        raise PackageError(f"unsupported architecture: {machine or platform.machine()}")
    return names[value]


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def add_file(zf: zipfile.ZipFile, source: Path, name: str, *, executable: bool = False) -> None:
    mode = stat.S_IMODE(source.stat().st_mode)
    if executable and not (mode & 0o111):
        mode = 0o755
    info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
    info.create_system = 3
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = (stat.S_IFREG | mode) << 16
    with source.open("rb") as src, zf.open(info, "w") as dst:
        shutil.copyfileobj(src, dst)


def add_bytes(zf: zipfile.ZipFile, name: str, data: bytes) -> None:
    info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
    info.create_system = 3
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = (stat.S_IFREG | 0o644) << 16
    zf.writestr(info, data)


def mac_icon(root: Path) -> bytes:
    def chunk(kind, data):
        return struct.pack(">4sI", kind, len(data) + 8) + data
    return chunk(b"icns", b"".join(
        chunk(kind, regular_file(root / f"42/icon_beta_{size}.png", "app icon").read_bytes())
        for kind, size in [(b"ic07", 128), (b"ic08", 256)]
    ))


def info_plist(version: str) -> bytes:
    return plistlib.dumps(
        {
            "CFBundleExecutable": "szb-launch",
            "CFBundleIdentifier": "io.github.gunjunlee.zombieguard",
            "CFBundlePackageType": "APPL",
            "CFBundleName": "ZombieGuard",
            "CFBundleIconFile": "ZombieGuard.icns",
            "CFBundleShortVersionString": version.split("-")[0],
            "CFBundleVersion": version.split("-")[0],
            "NSHighResolutionCapable": True,
        },
        fmt=plistlib.FMT_XML,
        sort_keys=True,
    )


def developer_id() -> str:
    identities = subprocess.check_output(["security", "find-identity", "-v", "-p", "codesigning"], text=True)
    matches = re.findall(r'\b([A-Fa-f0-9]{40}) "Developer ID Application:', identities)
    if len(matches) != 1:
        raise PackageError("Expected exactly one valid Developer ID Application identity in Keychain")
    return matches[0]


def finish_mac(archive: Path, local: bool) -> None:
    def run(*args):
        subprocess.run(list(args), check=True)

    if not local:
        run(sys.executable, ROOT / "scripts/security-contract-hash.py", "--check")
    folder = archive.parent / "sign"
    app = folder / MACOS_APP
    run("ditto", "-x", "-k", archive, folder)
    signing = ["--sign", "-"] if local else ["--timestamp", "--sign", developer_id()]
    for target in (app / "Contents/MacOS/szb-probe", app / "Contents/MacOS/szb-scan", app):
        run("codesign", "--force", "--options", "runtime", *signing, target)
    run("codesign", "--verify", "--deep", "--strict", app)
    # A valid signature alone does not guarantee a working hardened scanner.
    sample = archive.parent / "check.lua"
    sample.write_text("return true\n", encoding="ascii")
    subprocess.run([app / "Contents/MacOS/szb-scan", sample], check=True, stdout=subprocess.DEVNULL)
    pack = ["ditto", "-c", "-k", "--keepParent", "--norsrc", app]
    if not local:
        submission = folder / "submission.zip"
        run(*pack, submission)
        result = subprocess.run(
            ["xcrun", "notarytool", "submit", submission, "--keychain-profile", "ZombieGuard",
             "--wait", "--output-format", "json"], check=True, stdout=subprocess.PIPE, text=True)
        report = json.loads(result.stdout)
        if report["status"] != "Accepted":
            raise PackageError(f"Apple notarization {report['status']}: {report['id']}")
        print(f"Apple notarization accepted: {report['id']}")
        run("xcrun", "stapler", "staple", app)
    archive.unlink()
    run(*pack, archive)
    verify = archive.parent / "verify"
    run("ditto", "-x", "-k", archive, verify)
    final = verify / MACOS_APP
    run("codesign", "--verify", "--deep", "--strict", final)
    if not local:
        run("xcrun", "stapler", "validate", final)
        run("spctl", "--assess", "--type", "execute", "--verbose", final)


def package(
    root: Path = ROOT,
    system: str | None = None,
    machine: str | None = None,
    local: bool = False,
    target: str | None = None,
) -> tuple[Path, Path]:
    root = root.resolve()
    item_id = None if local else read_workshop_id(root)
    version = read_version(root)
    plat = platform_name(system)
    arch = arch_name(machine)
    exe = ".exe" if plat == "windows" else ""

    binaries = []
    names = ["szb-launch", "szb-probe", "szb-scan"]
    if plat == "windows":
        names.append("szb-scan-worker")
    for stem in names:
        path = regular_file(root / "runtime" / "target" / (target or "") / "release" / (stem + exe), f"release binary {stem}{exe}")
        if path.stat().st_size == 0:
            raise PackageError(f"release binary is empty: {path.name}")
        binaries.append(path)
    ui_jar = regular_file(root / "build" / "launcher-ui.jar", "build/launcher-ui.jar")
    docs = [
        regular_file(root / "LICENSE.txt", "LICENSE.txt"),
        regular_file(root / "CREDITS.txt", "CREDITS.txt"),
        regular_file(root / "SECURITY.md", "SECURITY.md"),
        regular_file(root / "doc" / "PLAY.md", "doc/PLAY.md"),
    ]
    checks = [regular_file(root / "tests" / name, name) for name in LOCAL_CHECKS] if local else []
    if local:
        click = regular_file(root / "build/checks/LoadingClick.class", "local loading test")

    try:
        check = subprocess.run(
            [sys.executable, "scripts/workshop_meta.py", "--check"],
            cwd=root,
            check=False,
        )
    except OSError as exc:
        raise PackageError(f"could not run workshop_meta.py --check: {exc}") from None
    if check.returncode != 0:
        raise PackageError(f"workshop_meta.py --check failed (exit {check.returncode})")

    staged_jar = regular_file(
        root / "build" / "workshop" / "Contents" / "mods" / "ZombieBuddy" / "libs" / "ZombieBuddy.jar",
        "staged agent JAR",
    )
    agent_sha256 = sha256_file(staged_jar)
    try:
        notices = launcher_notices.collect(root, target)
        if target and plat == "windows":
            notices += b"\nLLVM MinGW\n" + (MINGW / "LICENSE.TXT").read_bytes()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise PackageError(f"Could not collect launcher notices: {exc}") from exc

    out_dir = root / "build" / "launcher"
    label = "-local" if local else ""
    stem = f"ZombieGuard-{version}-{plat}-{arch}{label}"
    zip_path = out_dir / f"{stem}.zip"
    sha_path = zip_path.with_suffix(".zip.sha256")
    if local:
        workshop = {"local": True, "agent_sha256": agent_sha256}
    else:
        workshop = {"publishedfileid": item_id, "agent_sha256": agent_sha256}
    workshop_bytes = (json.dumps(workshop, separators=(",", ":")) + "\n").encode("utf-8")

    binaries_dir = f"{MACOS_APP}/Contents/MacOS" if plat == "macos" else stem
    prefix = f"{MACOS_APP}/Contents/Resources" if plat == "macos" else stem
    out_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out_dir) as work:
        archive = Path(work) / zip_path.name
        checksum = Path(work) / sha_path.name
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            if plat == "macos":
                add_bytes(zf, f"{MACOS_APP}/Contents/Info.plist", info_plist(version))
                add_bytes(zf, f"{MACOS_APP}/Contents/Resources/ZombieGuard.icns", mac_icon(root))
            for path in binaries:
                name = "ZombieGuard" + exe if plat != "macos" and path == binaries[0] else path.name
                add_file(zf, path, f"{binaries_dir}/{name}", executable=True)
            add_file(zf, ui_jar, f"{prefix}/launcher-ui.jar")
            if local:
                add_file(zf, staged_jar, f"{prefix}/ZombieBuddy.jar")
                add_file(zf, click, f"{prefix}/checks/world/LoadingClick.class")
                for path in checks:
                    add_file(zf, path, f"{prefix}/checks/{path.relative_to(root / 'tests').as_posix()}")
            for path in docs:
                add_file(zf, path, f"{prefix}/{path.relative_to(root).as_posix()}")
            add_bytes(zf, f"{prefix}/THIRD_PARTY.txt", notices)
            add_bytes(zf, f"{prefix}/workshop.json", workshop_bytes)

        if plat == "macos":
            finish_mac(archive, local)
        checksum.write_text(f"{sha256_file(archive)}  {archive.name}\n", encoding="ascii")
        archive.replace(zip_path)
        checksum.replace(sha_path)
    return zip_path, sha_path


def check_local(archive: Path, checksum: Path) -> int:
    """Exercise only the test archive just built on this machine."""
    expected = f"{sha256_file(archive)}  {archive.name}\n"
    if not archive.name.endswith("-local.zip") or checksum.read_text(encoding="ascii") != expected:
        raise PackageError("Local package checksum or filename mismatch")
    with tempfile.TemporaryDirectory(prefix="zg-check-") as tmp:
        with zipfile.ZipFile(archive) as files:
            files.extractall(tmp)
        folder = Path(tmp) / (f"{MACOS_APP}/Contents/MacOS" if sys.platform == "darwin" else archive.stem)
        if sys.platform != "win32":
            for name in ("szb-launch" if sys.platform == "darwin" else "ZombieGuard", "szb-probe", "szb-scan"):
                (folder / name).chmod(0o700)
        resources = folder.with_name("Resources") if sys.platform == "darwin" else folder
        return subprocess.run([sys.executable, "-I", resources / "checks/check_game.py"]).returncode


CROSS_TARGETS = {
    "windows": ("x86_64-pc-windows-gnullvm", "aarch64-pc-windows-gnullvm"),
    "linux": ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"),
}


def cross_packages(local: bool):
    if not os.environ.get("SZB_UI_SHA256") or not os.environ.get("CARGO_ENCODED_RUSTFLAGS"):
        raise PackageError("Cross builds must run through scripts/build-launcher.sh")
    for system, targets in CROSS_TARGETS.items():
        env = os.environ.copy()
        args = ["cargo", "build", "--manifest-path", "runtime/Cargo.toml", "--release", "--locked", "--bins"]
        if system == "windows":
            tool_bin = MINGW / "bin"
            env["CARGO_ENCODED_RUSTFLAGS"] += "\x1f-Ctarget-feature=+crt-static"
            for target in targets:
                arch = target.split("-")[0]
                key = target.upper().replace("-", "_")
                env[f"CARGO_TARGET_{key}_LINKER"] = f"{arch}-w64-mingw32-clang"
                args.extend(["--target", target])
        else:
            tool_bin = TOOLS / "zig/bin"
            args[1] = "zigbuild"
            args.extend(["--features", "openssl"])
            for target in targets:
                args.extend(["--target", target + ".2.31"])
        if not tool_bin.is_dir():
            raise PackageError(f"Missing {tool_bin}. See doc/WORKSHOP.md")
        env["PATH"] = str(tool_bin) + os.pathsep + env["PATH"]
        subprocess.run(args, cwd=ROOT, env=env, check=True)
        if system == "windows":
            for target in targets:
                for binary in (ROOT / "runtime/target" / target / "release").glob("szb-*.exe"):
                    imports = subprocess.check_output([tool_bin / "llvm-readobj", "--coff-imports", binary])
                    if b"libunwind.dll" in imports.lower():
                        raise PackageError(f"Unexpected dynamic libunwind dependency in {binary}")
        for target in targets:
            yield package(system=system, machine=target.split("-")[0], local=local, target=target)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--local", action="store_true", help="package with the staged agent for local use")
    mode.add_argument("--test", action="store_true", help="build a local ZIP and run the licensed game checks")
    parser.add_argument("--all", action="store_true", help="also cross-compile Windows and Linux on Mac")
    args = parser.parse_args(argv)
    try:
        zip_path, sha_path = package(local=args.local or args.test)
        print(zip_path.relative_to(ROOT).as_posix(), flush=True)
        print(sha_path.relative_to(ROOT).as_posix(), flush=True)
        if args.all:
            for archive, checksum in cross_packages(args.local or args.test):
                print(archive.relative_to(ROOT), checksum.relative_to(ROOT), flush=True)
        return check_local(zip_path, sha_path) if args.test else 0
    except (PackageError, OSError, zipfile.BadZipFile, subprocess.CalledProcessError, json.JSONDecodeError) as exc:
        print(f"package_launcher: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
