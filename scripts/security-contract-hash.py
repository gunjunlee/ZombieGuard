#!/usr/bin/env python3
"""Print or check the SHA-256 manifest for protected security-contract files."""
import hashlib
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "tests" / "security" / "CONTRACT.sha256"
PROTECTED = [
    ".github/workflows/ci.yml",
    ".github/workflows/triage.yml",
    ".github/workflows/workshop.yml",
    "LICENSE.txt",
    "CREDITS.txt",
    "licenses/Apache-2.0.txt",
    "licenses/MIT-crates.txt",
    "licenses/MXC.txt",
    "licenses/TraceLogging.txt",
    "licenses/Wasmtime.txt",
    "licenses/YARA-X.txt",
    "42/mod.info",
    "42/icon_beta_128.png",
    "42/icon_beta_256.png",
    "common/media/lua/shared/Translate/EN/UI.json",
    "scripts/draw_preview.py",
    "launcher/landscape.png",
    "java/src/main/java/me/zed_0xff/zombie_buddy/Watermark.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/frontend/ConsoleModApprovalFrontend.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/frontend/ImguiApprovalDialog.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/frontend/ImguiApprovalMain.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/frontend/SwingApprovalMain.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/frontend/TinyfdModApprovalFrontend.java",
    "42/media/lua/client/ZombieBuddy.lua",
    "42/media/lua/client/ZombieBuddy_Options.lua",
    "java/build.gradle",
    "java/test/me/zed_0xff/zombie_buddy/WatermarkIconResourceTest.java",
    "launcher/Launcher.java",
    "scripts/build-launcher.sh",
    "scripts/check_platform.py",
    "scripts/package_launcher.py",
    "scripts/launcher_notices.py",
    "scripts/play-local.sh",
    "scripts/prepare_workshop.py",
    "scripts/upload_workshop.py",
    "scripts/release.py",
    "doc/ZombieGuard-Modding.md",
    "deploy",
    "scripts/workshop_audit.py",
    "scripts/workshop_meta.py",
    "tests/LauncherTest.java",
    "tests/DesktopTest.java",
    "tests/compat/play_child.c",
    "tests/compat/MainScreenState.java",
    "tests/check_game.py",
    "tests/test_check_game.py",
    "tests/world/LoadingClick.java",
    "tests/world/driver/42/mod.info",
    "tests/world/driver/42/media/lua/client/ZGSaveTest.lua",
    "tests/zbspec/LICENSE-ZBSpec.txt",
    "tests/zbspec/fixture/42/mod.info",
    "tests/zbspec/fixture/common/media/lua/client/ZBSpecFixture.lua",
    "tests/render/42/mod.info",
    "tests/render/42/media/lua/client/SZBRenderTest.lua",
    "tests/test_package_launcher.py",
    "tests/test_play_local.py",
    "tests/test_prepare_workshop.py",
    "tests/test_release.py",
    "tests/test_deploy.py",
    "tests/test_workshop_audit.py",
    "tests/workshop/fetch.sh",
    "tests/workshop/ViewpointCompat.java",
    "tests/workshop/audit.py",
    "tests/test_workshop.py",
    "tests/workshop/snapshot.json",
    "tests/viewpoint/run_viewpoint_init.py",
    "tests/test_viewpoint.py",
    "authors.json",
    "java/src/main/java/me/zed_0xff/zombie_buddy/KnownAuthors.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/Loader.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/patches/Patch_Clipboard.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/patches/Patch_ZipLogs.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/patches/Patch_SavedTexture.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/SavedTexture.java",
    "java/test/me/zed_0xff/zombie_buddy/SavedTextureTest.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/PatchEngine.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/PatchTransformer.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/patches/experimental/WatchesAPI.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/ModJarInjector.java",
    "java/test/me/zed_0xff/zombie_buddy/ModJarInjectorTest.java",
    "java/test/me/zed_0xff/zombie_buddy/ModdingGuideTest.java",
    "java/test/me/zed_0xff/zombie_buddy/PreloadApprovalTest.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/ZBSVerifier.java",
    "runtime/Cargo.toml",
    "runtime/Cargo.lock",
    "runtime/src/discover.rs",
    "runtime/src/lib.rs",
    "runtime/src/multiplayer.rs",
    "runtime/src/play.rs",
    "runtime/src/play/backups.rs",
    "runtime/src/play/import.rs",
    "runtime/src/bin/szb-launch.rs",
    "runtime/src/bin/szb-launch/catalog.rs",
    "runtime/src/bin/szb-launch/installed.rs",
    "runtime/src/bin/szb-launch/environment.rs",
    "runtime/src/sandbox/installer.rs",
    *(p.relative_to(ROOT).as_posix() for p in sorted((ROOT / "tests/toys").glob("*/*")) if p.is_file()),
    "java/src/main/java/me/zed_0xff/zombie_buddy/ModCatalog.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/patches/Patch_ZomboidFileSystem.java",
    "tests/selector/check.py",
    "tests/selector/driver/42/mod.info",
    "tests/selector/driver/42/media/lua/client/ZGSelectionTest.lua",
    "runtime/src/bin/szb-probe.rs",
    "runtime/src/bin/szb-scan.rs",
    "runtime/src/bin/szb-scan-worker.rs",
    "runtime/src/scanner.rs",
    "runtime/src/integrity.rs",
    "runtime/src/probe.rs",
    "runtime/src/sandbox.rs",
    "runtime/src/sandbox/scan.rs",
    "runtime/src/sandbox/appcontainer.rs",
    "runtime/src/policy.rs",
    "runtime/tests/t1_security.rs",
    "runtime/tests/jvm_compat.rs",
    "tests/compat/SandboxJvmDriver.java",
    "tests/compat/native_metal.m",
    "ci-macos",
    "scripts/macos_status.py",
    "tests/test_macos_status.py",
    "scripts/ci-java.sh",
    "scripts/triage.py",
    "tests/test_triage.py",
    "runtime/tests/scanner_tests.rs",
    "java/src/main/java/me/zed_0xff/zombie_buddy/Agent.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/MacGameWindow.java",
    "java/src/main/java/me/zed_0xff/zombie_buddy/ClientPort.java",
    "java/test/me/zed_0xff/zombie_buddy/ClientPortTest.java",
    "runtime/rules/default.yar",
    "java/src/main/java/me/zed_0xff/zombie_buddy/SandboxGuard.java",
    "scripts/verify-security-tests.sh",
    "scripts/security-contract-hash.py",
]

def digest(rel: str) -> str:
    h = hashlib.sha256()
    with open(ROOT / rel, "rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()

def current() -> dict[str, str]:
    return {rel: digest(rel) for rel in PROTECTED}

def main() -> int:
    if "--write" in sys.argv:
        lines = [f"{h}  {rel}" for rel, h in current().items()]
        MANIFEST.write_text("\n".join(lines) + "\n", encoding="utf-8")
        print(f"wrote {MANIFEST.relative_to(ROOT)}")
        return 0
    expected: dict[str, str] = {}
    for line in MANIFEST.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        h, rel = line.split("  ", 1)
        expected[rel] = h
    actual = current()
    problems = [f"missing protected path: {path}" for path in sorted(expected.keys() - actual.keys())]
    for rel in PROTECTED:
        if rel not in expected:
            problems.append(f"missing from manifest: {rel}")
        elif expected[rel] != actual[rel]:
            problems.append(
                f"hash mismatch: {rel}\n  expected {expected[rel]}\n  actual   {actual[rel]}"
            )
    if problems:
        print("SECURITY CONTRACT CHECK FAILED", file=sys.stderr)
        for p in problems:
            print(" - " + p, file=sys.stderr)
        print(
            "\nAfter reviewing the diff and testing intentional changes, refresh locally with:\n"
            "  python3 scripts/security-contract-hash.py --write\n",
            file=sys.stderr,
        )
        return 1
    print(f"security contract check OK ({len(PROTECTED)} files)")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
