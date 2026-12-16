#!/usr/bin/env bash
# --test builds and exercises the local package on a licensed desktop.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${JAVA_HOME:?Set JAVA_HOME to JDK 25}"
if [ "${1:-}" = --test ]; then
  : "${PZ_CLASSPATH:?Set PZ_CLASSPATH to the installed projectzomboid.jar}"
  bash scripts/verify-security-tests.sh
  java/gradlew -p java --no-daemon unitTest --tests me.zed_0xff.zombie_buddy.ModdingGuideTest
  SZB_TEST_DESKTOP=1 bash scripts/ci-java.sh
  python3 scripts/prepare_workshop.py
fi
python3 scripts/workshop_meta.py --check
classes=$(mktemp -d)
trap 'rm -rf "$classes"' EXIT
"$JAVA_HOME/bin/javac" -encoding UTF-8 --release 25 -d "$classes" launcher/Launcher.java
"$JAVA_HOME/bin/jar" --create --file build/launcher-ui.jar --date=2000-01-01T00:00:00Z \
  --main-class Launcher -C "$classes" . -C 42 icon_beta_128.png -C launcher landscape.png
if [[ ${1:-} = --local || ${1:-} = --test ]]; then
  "$JAVA_HOME/bin/javac" -encoding UTF-8 --release 25 -cp build/workshop/Contents/mods/ZombieBuddy/libs/ZombieBuddy.jar \
    -d build/checks tests/world/LoadingClick.java
fi
SZB_UI_SHA256=$(python3 -c 'import hashlib; print(hashlib.sha256(open("build/launcher-ui.jar","rb").read()).hexdigest())')
export SZB_UI_SHA256
# Do not embed the maintainer's home or checkout path in Rust diagnostics.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/home/builder"$'\x1f'"--remap-path-prefix=$PWD=/src"
cargo build --manifest-path runtime/Cargo.toml --locked --release --bins
python3 scripts/package_launcher.py "$@"
