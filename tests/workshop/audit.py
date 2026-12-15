#!/usr/bin/env python3
"""Offline inspection of seven unmodified Workshop items. No game or mod code is run."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
ZED = "76561198043849998"
ITEMS = {
    "3809306528": ("Viewpoint", "76561198033634624"),
    "3854597699": ("MooGL", "76561198022059721"),
    "3622986450": ("ZBBetterFPS", ZED),
    "3684572876": ("ZBLuaPerfMon", ZED),
    "3718604798": ("ZBExhume41", ZED),
    "3619913448": ("ZBetterWorkshopUpload", ZED),
    "3842343091": ("NaturalDrive42", "76561198224225636"),
}
# Audit-only public key observations, never imported into loader trust or approvals.
KEYS = {
    "76561198033634624": "6fe350ceef06065e746664edb8d20b18e78f25c82b56707fe1f844b520e26f97",
    "76561198022059721": "0db36447678fc3cf6cbe3c95684366cf0122b7320a2e8f0af7a9502977b3e726",
    ZED: "c0fe7daaa1fbd1ee54096d96669a7bbb10cd0a2ad08949d664d4804c50e34db1",
}


def verify(sidecar, author, digest):
    if sidecar.is_symlink() or not sidecar.is_file() or sidecar.stat().st_size > 512:
        return False
    match = re.fullmatch(r"ZBS\nSteamID64:(\d{17})\nSignature:([0-9a-fA-F]{128})\n?",
                         sidecar.read_text(encoding="ascii"))
    if not match or match[1] != author or author not in KEYS:
        return False
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        (folder / "pub").write_bytes(bytes.fromhex("302a300506032b6570032100" + KEYS[author]))
        (folder / "sig").write_bytes(bytes.fromhex(match[2]))
        (folder / "msg").write_bytes(f"ZBS:{author}:{digest}".encode("ascii"))
        result = subprocess.run(["openssl", "pkeyutl", "-verify", "-rawin", "-pubin",
                                 "-keyform", "DER", "-inkey", "pub", "-sigfile", "sig",
                                 "-in", "msg"], cwd=tmp, capture_output=True, check=False)
        return result.returncode == 0


def audit(root, scanner):
    reports = {}
    for item, (name, author) in ITEMS.items():
        directory = root / item
        scan = subprocess.run([scanner, directory], capture_output=True, check=True)
        data = json.loads(scan.stdout)
        targets = {Path(t["path"]): t["sha256"] for t in data["targets"]}
        jars = {p: h for p, h in targets.items() if p.suffix.lower() == ".jar"}
        if not jars:
            raise ValueError(f"{item} has no JAR")
        signed = 0
        for jar, digest in jars.items():
            sidecar = jar.with_suffix(".jar.zbs")
            if sidecar in targets:
                if not verify(sidecar, author, digest):
                    raise ValueError(f"{item} signature or signer mismatch")
                signed += 1
        content = sorted((path.relative_to(directory).as_posix(), h) for path, h in targets.items())
        reports[item] = dict(mod=name, targets=len(targets), jars=len(jars), signed=signed,
                             lua=sum(p.suffix.lower() == ".lua" for p in targets),
                             scan_set_sha256=hashlib.sha256(json.dumps(content).encode()).hexdigest(),
                             findings=dict(Counter(f["rule"] for f in data["findings"])))
    return reports


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("workshop", type=Path, help="dedicated directory containing the seven item IDs")
    parser.add_argument("--scanner", type=Path, default=ROOT / "runtime/target/debug/szb-scan")
    parser.add_argument("--check", action="store_true", help="require the reviewed snapshot")
    args = parser.parse_args()
    report = audit(args.workshop.resolve(strict=True), args.scanner.resolve(strict=True))
    print(json.dumps(report, indent=2, sort_keys=True))
    if args.check and report != json.loads(Path(__file__).with_name("snapshot.json").read_text()):
        raise SystemExit("Workshop inputs or findings changed. Review required.")
