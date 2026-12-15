#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
log=$(mktemp)
trap 'rm -f "$log"' EXIT
scripts/run-t3-local.sh tests/zbspec/fixture | tee "$log"
test "$(grep -c ZBSPEC_RESULT "$log")" -eq 1
grep -Eq 'ZBSPEC_RESULT 3/0/0/sp[[:space:]]*$' "$log"
