#!/usr/bin/env bash
# Verify that the protected security contract files match the recorded hashes.
# Updating CONTRACT.sha256 is a security-sensitive change and must be reviewed
# by a code owner (see .github/CODEOWNERS and SECURITY.md).
set -euo pipefail
cd "$(dirname "$0")/.."
python3 scripts/security-contract-hash.py --check
