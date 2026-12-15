import hashlib
import importlib.util
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

AUDIT = pathlib.Path(__file__).resolve().parent / "workshop" / "audit.py"
AUTHOR = "76561198033634624"
PUBLIC = "5bf44c5a6d2e498b3a21319c7674979a1021cdcd55f03610c8b7408095cfecc2"
SIGNATURE = "e529b0ee995b293725dc635c7189b96db423bb30252459948deb33d20107a17950077b2080c76ffc2ece4880116ebd4046796f980f5fdd1b132812840507cf0c"
DIGEST = hashlib.sha256(b"jar-3809306528").hexdigest()
SCANNER = """#!/usr/bin/env python3
import hashlib, json, pathlib, sys
r = pathlib.Path(sys.argv[1])
if (r / "FAIL").exists(): sys.exit(2)
print(json.dumps({"targets": [{"path": str(p), "sha256": hashlib.sha256(p.read_bytes()).hexdigest()} for p in sorted(r.rglob("*")) if p.is_file() and p.name != "FAIL"], "findings": []}))
"""
spec = importlib.util.spec_from_file_location("workshop_audit", AUDIT)
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


def live_details():
    return [
        {"publishedfileid": item, "result": 1, "consumer_app_id": 108600,
         "creator": author, "visibility": 0, "banned": 0}
        for item, (_name, author) in audit.ITEMS.items()
    ]


def live_response(details):
    response = mock.MagicMock()
    response.__enter__.return_value = response
    response.read.return_value = json.dumps(
        {"response": {"publishedfiledetails": details}}
    ).encode()
    return response


class WorkshopAuditTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        tmp = pathlib.Path(self.tmp.name)
        self.scanner = tmp / "scanner.py"
        self.scanner.write_text(SCANNER, encoding="utf-8")
        self.scanner.chmod(0o755)
        self.root = tmp / "items"
        for item, (name, _author) in audit.ITEMS.items():
            directory = self.root / item
            directory.mkdir(parents=True)
            (directory / f"{name}.jar").write_bytes(f"jar-{item}".encode())
        self.sidecar = self.root / "3809306528" / "Viewpoint.jar.zbs"

    def write_sidecar(self, author, signature):
        self.sidecar.write_text(
            f"ZBS\nSteamID64:{author}\nSignature:{signature}\n", encoding="ascii"
        )

    def test_live_publishers_batches_all_seven_with_timeout(self):
        details = live_details()
        with mock.patch.object(
            audit.urllib.request, "urlopen", return_value=live_response(details)
        ) as urlopen:
            audit.live_publishers()
        request = urlopen.call_args.args[0]
        self.assertEqual(request.full_url, audit.STEAM_API)
        self.assertEqual(urlopen.call_args.kwargs["timeout"], 20)
        body = request.data.decode()
        self.assertIn("itemcount=7", body)
        for item in audit.ITEMS:
            self.assertIn(item, body)

    def test_live_publishers_rejects_bad_wrong_or_missing_uploader(self):
        mutations = [
            lambda d: d[0].update(result=0),
            lambda d: d[0].update(consumer_app_id=1),
            lambda d: d[0].update(visibility=1),
            lambda d: d[0].update(banned=1),
            lambda d: d[0].update(creator="76561198000000000"),
            lambda d: d[0].pop("creator"),
            lambda d: d.pop(),
            lambda d: d.__setitem__(1, dict(d[0])),
        ]
        for mutate in mutations:
            with self.subTest(mutate=mutate):
                details = live_details()
                mutate(details)
                with mock.patch.object(
                    audit.urllib.request, "urlopen", return_value=live_response(details)
                ):
                    with self.assertRaises(ValueError):
                        audit.live_publishers()

    def test_verify_accepts_and_rejects_signatures(self):
        self.write_sidecar(AUTHOR, SIGNATURE)
        with mock.patch.dict(audit.KEYS, {AUTHOR: PUBLIC}, clear=False):
            self.assertTrue(audit.verify(self.sidecar, AUTHOR, DIGEST))
            self.assertFalse(audit.verify(self.sidecar, AUTHOR, "b" * 64))
            self.assertFalse(audit.verify(self.sidecar, "76561198000000000", DIGEST))
            for bad in ("not-hex", "a" * 127, "z" * 128):
                self.write_sidecar(AUTHOR, bad)
                self.assertFalse(audit.verify(self.sidecar, AUTHOR, DIGEST))

    def test_audit_rejects_tampered_mismatched_and_malformed_sidecar(self):
        self.write_sidecar(AUTHOR, SIGNATURE)
        with mock.patch.dict(audit.KEYS, {AUTHOR: PUBLIC}, clear=False):
            self.assertEqual(audit.audit(self.root, self.scanner)["3809306528"]["signed"], 1)
            jar = self.root / "3809306528" / "Viewpoint.jar"
            jar.write_bytes(b"tampered")
            with self.assertRaisesRegex(ValueError, "signature or signer mismatch"):
                audit.audit(self.root, self.scanner)
            jar.write_bytes(b"jar-3809306528")
            self.write_sidecar("76561198000000000", SIGNATURE)
            with self.assertRaisesRegex(ValueError, "signature or signer mismatch"):
                audit.audit(self.root, self.scanner)
            self.write_sidecar(AUTHOR, "not-hex")
            with self.assertRaisesRegex(ValueError, "signature or signer mismatch"):
                audit.audit(self.root, self.scanner)

    def test_audit_uses_case_preserving_sidecar_path(self):
        item = self.root / "3809306528"
        (item / "Viewpoint.jar").unlink()
        jar = item / "Viewpoint.JAR"
        jar.write_bytes(b"jar-3809306528")
        sidecar = pathlib.Path(str(jar) + ".zbs")
        sidecar.write_text(
            f"ZBS\nSteamID64:{AUTHOR}\nSignature:{SIGNATURE}\n", encoding="ascii"
        )
        with mock.patch.dict(audit.KEYS, {AUTHOR: PUBLIC}, clear=False):
            report = audit.audit(self.root, self.scanner)
        self.assertEqual(report["3809306528"]["signed"], 1)

    def test_scanner_failure_and_snapshot_mismatch(self):
        (self.root / "3809306528" / "FAIL").write_text("fail", encoding="ascii")
        with self.assertRaises(subprocess.CalledProcessError):
            audit.audit(self.root, self.scanner)
        (self.root / "3809306528" / "FAIL").unlink()
        report = audit.audit(self.root, self.scanner)
        tmp = pathlib.Path(self.tmp.name)
        script = tmp / "audit.py"
        shutil.copyfile(AUDIT, script)
        snapshot = tmp / "snapshot.json"
        snapshot.write_text(json.dumps(report, sort_keys=True), encoding="utf-8")
        command = [sys.executable, str(script), str(self.root), "--scanner", str(self.scanner), "--check"]
        self.assertEqual(subprocess.run(command, capture_output=True, text=True).returncode, 0)
        report["3809306528"]["targets"] += 1
        snapshot.write_text(json.dumps(report, sort_keys=True), encoding="utf-8")
        failed = subprocess.run(command, capture_output=True, text=True)
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("Workshop inputs or findings changed. Review required.", failed.stderr)

    def test_cli_exposes_live_publishers_flag(self):
        result = subprocess.run(
            [sys.executable, str(AUDIT), "--help"], capture_output=True, text=True, check=True
        )
        self.assertIn("--live-publishers", result.stdout)
