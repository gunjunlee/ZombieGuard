#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
COMPAT="$ROOT/tests/compat"

if [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/javac" ]; then
  JDK_HOME="$JAVA_HOME"
elif command -v javac >/dev/null 2>&1; then
  JDK_HOME="$(cd "$(dirname "$(command -v javac)")/.." && pwd)"
else
  echo "FAIL: JDK 25 not found (set JAVA_HOME or put javac on PATH)" >&2
  exit 1
fi
JAVA="$JDK_HOME/bin/java"
JAVAC="$JDK_HOME/bin/javac"
JAR="$JDK_HOME/bin/jar"
for tool in "$JAVA" "$JAVAC" "$JAR"; do
  [ -x "$tool" ] || { echo "FAIL: missing $tool" >&2; exit 1; }
done
JAVAC_VERSION="$("$JAVAC" -version 2>&1)"
MAJOR="$(printf '%s\n' "$JAVAC_VERSION" | awk '{print $2}' | cut -d. -f1)"
if [ "${MAJOR:-0}" -lt 25 ]; then
  echo "FAIL: JDK 25+ required, found: $JAVAC_VERSION" >&2
  exit 1
fi

OS="$(uname -s)"
if [ "$OS" = Linux ]; then
  export LC_ALL=C.UTF-8
fi
COMPAT_TMP="$(mktemp -d "${TMPDIR:-/tmp}/zb-compat.XXXXXX")"
trap 'rm -rf "$COMPAT_TMP"' EXIT

"$JAVAC" -encoding UTF-8 -d "$COMPAT_TMP/ui" "$ROOT/launcher/Launcher.java" "$ROOT/tests/LauncherTest.java"
"$JAVA" -Djava.awt.headless=true -cp "$COMPAT_TMP/ui" LauncherTest

case "$OS" in
  MINGW*|MSYS*|CYGWIN*)
    CC="${CC:-gcc}"
    PLATFORM_INC=win32
    LIB="$COMPAT_TMP/native_math.dll"
    CFLAGS="-shared -O2"
    if [ "${RUNNER_ARCH:-}" = "ARM64" ]; then
      CC=clang
      CFLAGS="--target=aarch64-pc-windows-msvc -shared -O2"
    fi
    ;;
  Darwin)
    CC="${CC:-cc}"
    PLATFORM_INC=darwin
    LIB="$COMPAT_TMP/native_math.dylib"
    CFLAGS="-dynamiclib -fPIC -O2"
    ;;
  Linux)
    CC="${CC:-cc}"
    PLATFORM_INC=linux
    LIB="$COMPAT_TMP/native_math.so"
    CFLAGS="-shared -fPIC -O2"
    ;;
  *)
    echo "FAIL: unsupported OS: $OS" >&2
    exit 1
    ;;
esac
command -v "$CC" >/dev/null 2>&1 || { echo "FAIL: C compiler not found: $CC" >&2; exit 1; }
JDK_INC="$JDK_HOME/include"
LIB_FOR_JAVA="$LIB"
if [ -n "${MSYSTEM:-}" ] && command -v cygpath >/dev/null 2>&1; then
  JDK_INC="$(cygpath -m "$JDK_INC")"
  LIB_FOR_JAVA="$(cygpath -w "$LIB")"
fi

echo "== JDK: $JAVAC_VERSION ($JDK_HOME)"
echo "== C compiler: $CC ($OS)"

mkdir -p "$COMPAT_TMP/guard-classes" "$COMPAT_TMP/classes" "$COMPAT_TMP/agent-classes"
# Compile the actual production SandboxGuard directly from source with a minimal premain wrapper.
"$JAVAC" -d "$COMPAT_TMP/guard-classes" \
  "$ROOT/java/src/main/java/me/zed_0xff/zombie_buddy/SandboxGuard.java" \
  "$COMPAT/GuardPremain.java"
cat > "$COMPAT_TMP/guard.mf" <<'MF'
Premain-Class: me.zed_0xff.zombie_buddy.GuardPremain
MF
"$JAR" --create --file "$COMPAT_TMP/guard-agent.jar" --manifest "$COMPAT_TMP/guard.mf" -C "$COMPAT_TMP/guard-classes" .

"$JAVAC" -d "$COMPAT_TMP/classes" \
  "$COMPAT/CompatTarget.java" "$COMPAT/NativeMath.java" "$COMPAT/CompatMain.java" "$COMPAT/HotProbe.java" "$COMPAT/SandboxJvmDriver.java"
"$JAVAC" -d "$COMPAT_TMP/agent-classes" "$COMPAT/CompatAgent.java"
cat > "$COMPAT_TMP/agent.mf" <<'MF'
Premain-Class: compat.CompatAgent
Can-Redefine-Classes: true
Can-Retransform-Classes: true
MF
"$JAR" --create --file "$COMPAT_TMP/compat-agent.jar" --manifest "$COMPAT_TMP/agent.mf" -C "$COMPAT_TMP/agent-classes" .

"$CC" $CFLAGS -I"$JDK_INC" -I"$JDK_INC/$PLATFORM_INC" -o "$LIB" "$COMPAT/native_math.c"

if [ "${SZB_TEST_DESKTOP:-0}" = 1 ]; then
  child="$COMPAT_TMP/Play Child"
  if [ "$PLATFORM_INC" = win32 ]; then child="$child.exe"; fi
  "$CC" -O2 "$COMPAT/play_child.c" -o "$child"
  "$JAVAC" -encoding UTF-8 -cp "$COMPAT_TMP/ui" -d "$COMPAT_TMP/ui" "$ROOT/tests/DesktopTest.java"
  cp "$ROOT/42/icon_beta_128.png" "$ROOT/launcher/landscape.png" "$COMPAT_TMP/ui/"
  "$JAVA" -Djava.awt.headless=false -cp "$COMPAT_TMP/ui" DesktopTest "$child" "$COMPAT_TMP"
fi

expect_guard_exit_70() {
  local out="$1"
  shift
  set +e
  ( unset SZB_SANDBOX_ACTIVE SZB_SANDBOX_BACKEND SZB_POLICY_SHA256 SZB_HOST_SECRET; "$@" ) >"$out" 2>&1
  local rc=$?
  set -e
  if [ "$rc" -ne 70 ]; then
    echo "FAIL: expected SandboxGuard exit 70, got $rc" >&2
    cat "$out" >&2
    exit 1
  fi
  if ! grep -Fq "[ZombieGuard] Close the game and start it from ZombieGuard. The safety check failed." "$out"; then
    echo "FAIL: SandboxGuard rejection message missing" >&2
    cat "$out" >&2
    exit 1
  fi
  if grep -q "COMPAT_MAIN" "$out"; then
    echo "FAIL: application main ran despite SandboxGuard rejection" >&2
    cat "$out" >&2
    exit 1
  fi
}

# 1. Actual production SandboxGuard rejects direct premain with exit 70 even with require_sandbox=false.
expect_guard_exit_70 "$COMPAT_TMP/guard.out" "$JAVA" -Dszb.require_sandbox=false \
  -javaagent:"$COMPAT_TMP/guard-agent.jar"=require_sandbox=false \
  -cp "$COMPAT_TMP/classes" compat.CompatMain guard
echo "PASS SandboxGuard direct premain rejected exit 70 (production SandboxGuard.java)"

# 1b. Also exercise the built production agent jar when present locally.
PROD_JAR="$ROOT/java/build/jdk25/libs/ZombieBuddy.jar"
if [ -f "$PROD_JAR" ]; then
  expect_guard_exit_70 "$COMPAT_TMP/prod-guard.out" "$JAVA" -Dszb.require_sandbox=false \
    -javaagent:"$PROD_JAR"=require_sandbox=false \
    -cp "$COMPAT_TMP/classes" compat.CompatMain guard
  echo "PASS production ZombieBuddy.jar Agent.premain rejected exit 70"
else
  echo "INFO built ZombieBuddy.jar not present; source SandboxGuard test covers standalone CI"
fi

# 2. Separate harmless test agent cannot bypass production guard.
expect_guard_exit_70 "$COMPAT_TMP/combined-guard.out" "$JAVA" -Dszb.require_sandbox=false \
  -javaagent:"$COMPAT_TMP/compat-agent.jar" \
  -javaagent:"$COMPAT_TMP/guard-agent.jar"=require_sandbox=false \
  -cp "$COMPAT_TMP/classes" compat.CompatMain guard
echo "PASS production guard still rejects exit 70 with separate test agent loaded"

# 3. Reflection + JDK classfile API + JNI native arithmetic.
"$JAVA" --enable-native-access=ALL-UNNAMED -Dnative.lib="$LIB_FOR_JAVA" \
  -cp "$COMPAT_TMP/classes" compat.CompatMain base > "$COMPAT_TMP/base.out"
grep -q "BASE_OK reflection=ok classfile-api=ok jni-add=42" "$COMPAT_TMP/base.out"
cat "$COMPAT_TMP/base.out"
echo "PASS Reflection, JDK classfile API, JNI native arithmetic"

# 4. Harmless separate test agent instrumentation.
"$JAVA" --enable-native-access=ALL-UNNAMED -javaagent:"$COMPAT_TMP/compat-agent.jar" \
  -cp "$COMPAT_TMP/classes" compat.CompatMain agent > "$COMPAT_TMP/agent.out"
grep -q "\[compat-agent\] premain installed" "$COMPAT_TMP/agent.out"
grep -q "COMPAT_AGENT_OK value=4242" "$COMPAT_TMP/agent.out"
cat "$COMPAT_TMP/agent.out"
echo "PASS separate test agent instrumentation (CompatTarget.value -> 4242)"

# 5. JIT compilation observed from JVM output.
"$JAVA" -Xbatch -XX:+PrintCompilation -cp "$COMPAT_TMP/classes" compat.HotProbe > "$COMPAT_TMP/jit.out" 2>&1
grep -q "JIT_SUM=990000000" "$COMPAT_TMP/jit.out"
if ! grep -Eq 'compat\.HotProbe::hotSum' "$COMPAT_TMP/jit.out"; then
  echo "FAIL: JIT compilation of compat.HotProbe::hotSum not observed" >&2
  cat "$COMPAT_TMP/jit.out" >&2
  exit 1
fi
echo "PASS JIT compilation observed (compat.HotProbe::hotSum)"

native_path() {
  if [ -n "${MSYSTEM:-}" ] && command -v cygpath >/dev/null 2>&1; then
    cygpath -w "$1"
  else
    printf '%s\n' "$1"
  fi
}

if [ "${SZB_TEST_METAL:-0}" = "1" ]; then
  if [ "$OS" != Darwin ]; then
    echo "BLOCKED: Metal requires macOS" >&2
    exit 78
  fi
  export SZB_TEST_MXC=1
  export SZB_TEST_METAL_LIB="$COMPAT_TMP/native_metal.dylib"
  /usr/bin/clang -dynamiclib -fobjc-arc -framework Metal -framework AppKit \
    -I"$JDK_INC" -I"$JDK_INC/darwin" "$COMPAT/native_metal.m" -o "$SZB_TEST_METAL_LIB"
fi

if [ "${SZB_TEST_MXC:-0}" = "1" ]; then
  export SZB_TEST_MXC=1
  export SZB_TEST_JDK="$(native_path "$JDK_HOME")"
  export SZB_TEST_FIXTURES="$(native_path "$COMPAT_TMP")"
  export SZB_TEST_NATIVE_LIB="$LIB_FOR_JAVA"
  MANIFEST="$(native_path "$ROOT/runtime/Cargo.toml")"
  echo "== Running sandboxed JVM integration under MXC"
  result=0
  cargo test --locked --manifest-path "$MANIFEST" --test jvm_compat -- --ignored --test-threads=1 || result=$?
  if [ "${SZB_TEST_METAL:-0}" != 1 ]; then
    python=python3
    if [ "$PLATFORM_INC" = win32 ]; then python=python; fi
    "$python" "$ROOT/scripts/check_platform.py" --session || result=$?
  fi
  if [ "$result" != 0 ]; then exit "$result"; fi
fi

echo "ALL JAVA COMPAT TESTS PASSED"
