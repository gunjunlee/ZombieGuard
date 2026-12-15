#!/usr/bin/env bash
# Offline helper for the current source tree. It never builds or installs.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

LAUNCHER="runtime/target/debug/szb-launch"
AGENT="java/build/jdk25/libs/ZombieBuddy.jar"

usage() {
  cat >&2 <<'USAGE'
usage: ./scripts/play-local.sh [individual_mod_directory ...]
       ./scripts/play-local.sh --smoke [individual_mod_directory ...]
       ./scripts/play-local.sh --check
USAGE
}

case "${1:-}" in
  --check)
    [ "$#" -eq 1 ] || { usage; exit 2; }
    mode=check
    shift
    ;;
  --smoke)
    mode=smoke
    shift
    ;;
  -h|--help)
    [ "$#" -eq 1 ] || { usage; exit 2; }
    usage
    exit 0
    ;;
  -*)
    usage
    exit 2
    ;;
  *)
    mode=run
    ;;
esac

for arg in "$@"; do
  case "$arg" in
    -*) usage; exit 2 ;;
  esac
done

missing=0
if [ -L "$LAUNCHER" ] || [ ! -f "$LAUNCHER" ] || [ ! -x "$LAUNCHER" ]; then
  printf 'play-local: missing executable %s\n' "$LAUNCHER" >&2
  printf 'play-local: build the launcher first: cargo build --manifest-path runtime/Cargo.toml --locked --bins\n' >&2
  missing=1
fi
if [ -L "$AGENT" ] || [ ! -f "$AGENT" ] || [ ! -r "$AGENT" ]; then
  printf 'play-local: missing built agent %s\n' "$AGENT" >&2
  printf 'play-local: build the agent first: java/gradlew -p java --no-daemon shadowJar\n' >&2
  missing=1
fi
[ "$missing" -eq 0 ] || exit 78

if [ "$mode" = check ]; then
  "$LAUNCHER" discover
  exec "$LAUNCHER" probe
fi

if [ "$mode" = smoke ]; then
  echo "play-local: smoke test saves are temporary." >&2
  exec "$LAUNCHER" smoke "$AGENT" "$@"
fi
echo "play-local: using ~/.zombieguard/profile for worlds and settings." >&2
exec "$LAUNCHER" run "$AGENT" "$@"
