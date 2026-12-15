"""Reject unexpected files in the fork's release JAR and embedded patches."""
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = "me/zed_0xff/zombie_buddy/"
DEPS = ("net/bytebuddy/", "org/objectweb/asm/", "zb/com/google/gson/",
        "zb/org/bouncycastle/", "com/google/errorprone/annotations/")
RESOURCES = {
    "authors.json": "authors.json",
    "META-INF/CREDITS.txt": "CREDITS.txt",
    "zb_icon.png": "42/icon_beta_128.png",
    "META-INF/LICENSE-ZombieBuddy.txt": "LICENSE.txt",
}
MANIFEST = "META-INF/MANIFEST.MF"
METADATA = {
    "META-INF/LICENSE", "META-INF/LICENSE.md", "META-INF/NOTICE", "META-INF/licenses/ASM",
    "META-INF/proguard/gson.pro", "META-INF/services/javax.annotation.processing.Processor",
    "META-INF/services/java.security.Provider",
    "zb/org/bouncycastle/x509/CertPathReviewerMessages.properties",
    "zb/org/bouncycastle/x509/CertPathReviewerMessages_de.properties",
} | {f"META-INF/maven/{dep}/pom.{ext}" for ext in ("xml", "properties") for dep in
     ("net.bytebuddy/byte-buddy", "com.google.code.gson/gson",
      "com.google.errorprone/error_prone_annotations")}


def inspect(jar, patches=False):
    names = set()
    prefix = (PACKAGE + "patches/",) if patches else (PACKAGE, *DEPS)
    for info in jar.infolist():
        name = info.filename
        if (name.startswith("/") or "\\" in name or ".." in name.split("/")
                or name in names or info.flag_bits & 1 or (info.external_attr >> 28) == 10):
            raise ValueError(f"Unsafe JAR entry: {name!r}")
        names.add(name)
        if info.is_dir() or name == MANIFEST:
            continue
        if name.endswith(".class") and name.startswith(prefix) and not name.startswith(PACKAGE + "patches/Patch_NetChecksum"):
            continue
        if not patches and (name in RESOURCES or name == "patches.jar" or name in METADATA):
            continue
        raise ValueError(f"Unexpected JAR entry: {name!r}")
    if jar.testzip() or not any(n.startswith(PACKAGE) and n.endswith(".class") for n in names):
        raise ValueError("Empty or corrupt fork JAR")


def audit_jar(path):
    with ZipFile(path) as jar:
        inspect(jar)
        version = (ROOT / "java/VERSION").read_text().strip()
        lines = jar.read(MANIFEST).decode().rstrip("\r\n").splitlines()
        for key, value in (("Manifest-Version", "1.0"),
                           ("Premain-Class", "me.zed_0xff.zombie_buddy.Agent"),
                           ("Can-Redefine-Classes", "true"), ("Can-Retransform-Classes", "true"),
                           ("Implementation-Version", version)):
            if f"{key}: {value}" not in lines:
                raise ValueError(f"Unexpected {key}")
            lines.remove(f"{key}: {value}")
        if lines and lines != ["Multi-Release: true"]:
            raise ValueError("Unexpected manifest attributes")
        for name in ("Agent", "SandboxGuard", "Loader"):
            jar.getinfo(PACKAGE + name + ".class")
        for name in ("META-INF/LICENSE", "META-INF/LICENSE.md", "META-INF/NOTICE", "META-INF/licenses/ASM"):
            if not jar.read(name).strip():
                raise ValueError(f"Empty license or notice: {name}")
        for name, source in RESOURCES.items():
            if jar.read(name) != (ROOT / source).read_bytes():
                raise ValueError(f"Stale resource: {name}")
        with ZipFile(BytesIO(jar.read("patches.jar"))) as patches:
            inspect(patches, patches=True)
            if patches.read(MANIFEST).rstrip(b"\r\n") != b"Manifest-Version: 1.0":
                raise ValueError("Unexpected patches manifest")
