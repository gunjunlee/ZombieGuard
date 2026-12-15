# ZombieBuddy · isolated preview

This independent [MIT fork](LICENSE.txt) of [ZombieBuddy](https://github.com/zed-0xff/ZombieBuddy/tree/c404342fb616cf1227da3072d4167d90feef5e8d) builds the Java agent from source. It preserves the `ZombieBuddy` mod ID, the Java namespace, Byte Buddy patches, JNI and the [Lua API](doc/LuaAPI.md). No upstream Workshop subscription, loader download, signing plugin or update service is needed.

**Experimental, offline, temporary sessions only.** The launcher does not import your real saves or Workshop library. All session data is discarded on exit. See [security limits](SECURITY.md) and [platform results](ROADMAP.md) before use. Do not use this preview with untrusted mods on a personal machine.

## Build and test

Use Rust 1.95, a C compiler, JDK 25 and a licensed Build 42 install. Set `JAVA_HOME` to the JDK, `SZB_GAME_DIR` to the install root (macOS uses the app's `Contents` directory) and `PZ_CLASSPATH` to its `projectzomboid.jar`. Use Git Bash on Windows. Never upload the game or a populated game directory.

```sh
cargo build --manifest-path runtime/Cargo.toml --locked --bins
runtime/target/debug/szb-launch probe
SZB_TEST_MXC=1 bash scripts/ci-java.sh
bash scripts/compat-check.sh
```

The licensed check builds the agent, executes the Java suites and runs an isolated game initialization smoke test. A missing sandbox, failed probe or scan error blocks startup. See [the maintenance guide](AGENTS.md) for tests without game files.

```sh
runtime/target/debug/szb-launch discover
runtime/target/debug/szb-scan /path/to/mod
runtime/target/debug/szb-launch smoke java/build/jdk25/libs/ZombieBuddy.jar
runtime/target/debug/szb-launch run java/build/jdk25/libs/ZombieBuddy.jar /path/to/mod
```

Pass individual mod directories with a `mod.info` under the root, `42` or `common`. The launcher scans a read-only snapshot and enables the selected IDs for this session. Java approval still applies. Never pass the upstream agent, your home directory, a Steam library or an entire Workshop collection. Remove legacy Steam agent arguments before switching.

[Workshop inspection results](tests/workshop/README.md) · [Modding guide](doc/ModdingGuide.md) · [2.x migration](doc/Migrating2xTo3x.md) · [Offline signatures](doc/ModSigning.md)
