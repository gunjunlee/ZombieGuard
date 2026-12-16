"""Collect license texts from the locked, locally built Cargo graph."""
from collections import defaultdict
import json
from pathlib import Path
import subprocess


# These crate archives omit the workspace license. Pin the reviewed upstream
# revisions from .cargo_vcs_info.json so an update requires a new review.
WORKSPACES = {
    "ae2d36586f36726d268d634437ec23c701d941f2": "YARA-X",        # VirusTotal/yara-x
    "d666552e8d88074f337ac522973341221f5f15cb": "MXC",           # microsoft/mxc
    "4a166e807614dfd4fd21a7deff9b53983e1b7651": "Wasmtime",      # bytecodealliance/wasmtime
    "4d3c8b02da568d34daf977db7052a819ab4b18ec": "TraceLogging",  # microsoft/tracelogging
    "bdd914bd827ff6b9d6d65972d622834fdf04518a": "TraceLogging",
    "7e163021e59cca4f8e1e35a7c828b5c6b7915953": "Apache-2.0",    # google/flatbuffers
    "76927bf4bdbddf4b15f835c5eddfffbdfe3bdbd5": "Apache-2.0",    # bytecodealliance/wasm-tools
    "a20e5f7319c896737ad0f2557037817b91ad854f": "Apache-2.0",    # rusticata/asn1-rs
}


def license_files(root, crate):
    folder = Path(crate["manifest_path"]).parent
    files = [f for f in folder.iterdir() if f.name.upper().startswith(
        ("LICENSE", "LICENCE", "UNLICENSE", "COPYING", "NOTICE", "COPYRIGHT"))]
    if (crate["name"], crate["version"]) == ("junction", "2.1.0") and (folder / "COPYRIGHT").read_text().startswith("MIT License"):
        return [folder / "COPYRIGHT"]
    if not any(f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "UNLICENSE")) for f in files):
        if (crate["name"], crate["version"]) in {("ascii_tree", "0.1.1"), ("tinyzip", "0.4.0")} and crate["license"] == "MIT":
            name = "MIT-crates"
        else:
            vcs = folder / ".cargo_vcs_info.json"
            rev = json.loads(vcs.read_bytes())["git"]["sha1"] if vcs.is_file() else None
            name = WORKSPACES.get(rev)
            if not name:
                raise ValueError(f"Review missing license for {crate['name']} {crate['version']}")
        files.append(root / "licenses" / (name + ".txt"))
    if crate["name"] == "openssl-src":
        files.append(folder / "openssl/LICENSE.txt")
    return files


def render(root, metadata):
    groups = defaultdict(set)
    for crate in metadata["packages"]:
        if crate["id"] == metadata["resolve"]["root"]:
            continue
        label = f"{crate['name']} {crate['version']} ({crate['license']})"
        for path in license_files(root, crate):
            if path.is_symlink() or not path.is_file():
                raise ValueError(f"Invalid license file for {label}")
            text = path.read_text(encoding="utf-8").strip()
            if not text or "\0" in text:
                raise ValueError(f"Empty or invalid notice for {label}")
            groups[text].add(label)
    if not groups:
        raise ValueError("No launcher notices collected")
    lines = ["ZombieGuard launcher", "Third-party notices for the build and its dependencies"]
    for text, packages in sorted(groups.items(), key=lambda item: (sorted(item[1]), item[0])):
        lines.extend(["", "-" * 72, *sorted(packages), "", text])
    return ("\n".join(lines) + "\n").encode()


def collect(root, target=None):
    if not target:
        host = subprocess.check_output(["rustc", "-vV"], text=True)
        target = next(line[6:] for line in host.splitlines() if line.startswith("host: "))
        flags = []
    else:
        flags = ["--features", "openssl"] if "linux" in target else []
    data = subprocess.check_output(["cargo", "metadata", "--locked", "--offline",
                                    "--format-version", "1", "--filter-platform", target, *flags],
                                   cwd=root / "runtime")
    return render(root, json.loads(data))
