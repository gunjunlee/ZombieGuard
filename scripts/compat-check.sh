#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${PZ_CLASSPATH:?Set PZ_CLASSPATH to the licensed projectzomboid.jar}"
cargo build --manifest-path runtime/Cargo.toml --bins --locked
runtime/target/debug/szb-launch discover
java/gradlew -p java --no-daemon unitTest test_vanilla test_patched
if [ "$#" -eq 0 ]; then exec tests/zbspec/run-smoke.sh; fi
exec scripts/run-t3-local.sh "$@"
