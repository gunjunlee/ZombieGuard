#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --manifest-path runtime/Cargo.toml --bins --locked
exec runtime/target/debug/szb-launch smoke java/build/jdk25/libs/ZombieBuddy.jar "$@"
