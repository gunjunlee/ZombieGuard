#!/usr/bin/env bash
# Verify that the protected security contract files match the recorded hashes.
# Review and test intentional changes before refreshing locally. CI only verifies.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 scripts/security-contract-hash.py --check
