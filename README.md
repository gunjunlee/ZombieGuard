# ZombieGuard

> **Discontinued · looking for a maintainer.** I no longer have time to work on this. There will be no more updates or security fixes, so do not rely on it to protect you from malicious mods. It was last tested with Project Zomboid 42.23.0. No packaged app was ever released, so you need to [build it from source](#build-and-test). Fork it freely under the [MIT license](LICENSE.txt). If you want to take over, [open an issue](https://github.com/gunjunlee/ZombieGuard/issues).
>
> **개발 중단 · 관리자를 찾습니다.** 더 이상 개발할 여유가 없습니다. 앞으로 업데이트와 보안 수정이 없으니 악성 모드를 막는 용도로 의존하지 마세요. Project Zomboid 42.23.0에서 마지막으로 테스트했습니다. 배포된 앱이 없어 [소스에서 직접 빌드](#build-and-test)해야 합니다. [MIT 라이선스](LICENSE.txt)에 따라 자유롭게 포크하세요. 이어서 맡고 싶다면 [이슈](https://github.com/gunjunlee/ZombieGuard/issues)를 남겨 주세요.

After [one-time setup · 한국어 / English](doc/PLAY.md), press **Play** in Steam to open **ZombieGuard**. Choose **Play** or **Import saves**. Windows 10 and 11 use experimental offline AppContainer isolation. Multiplayer and native shell installation are available only on macOS and Linux. Choose **Mods** in the game. For direct solo play, enable **Advanced → Skip launcher in Steam**.

**로컬 테스트용입니다.** 월드와 설정은 ZombieGuard에 따로 저장됩니다. Steam 친구 초대는 아직 지원하지 않습니다. [배포 및 검증 절차](doc/WORKSHOP.md)와 [플랫폼별 결과](ROADMAP.md)를 확인하세요.

Use the profile selector above **Play** to create or clone a profile with its own installed mods, settings and saves. The default profile keeps your original ZombieGuard data and in-game catalog. [Profile instructions · 한국어 / English](doc/PLAY.md#separate-profiles)

Based on [ZombieBuddy by Zed](https://github.com/zed-0xff/ZombieBuddy/tree/c404342fb616cf1227da3072d4167d90feef5e8d) under [MIT](LICENSE.txt). See [credits](CREDITS.txt) for attribution and changes. The mod ID, Java namespace and [Lua API](doc/LuaAPI.md) remain compatible. Use reviewed mods on a test system. See [security limits](SECURITY.md).

## Build and test

Use Rust 1.95, a C compiler, JDK 25 and a licensed Build 42 install. Set `JAVA_HOME` to the JDK, `SZB_GAME_DIR` to the install root (macOS uses the app's `Contents` directory) and `PZ_CLASSPATH` to its `projectzomboid.jar`. Use Git Bash on Windows. Never upload the game or a populated game directory.

```sh
cargo build --manifest-path runtime/Cargo.toml --locked --bins
runtime/target/debug/szb-launch probe
SZB_TEST_MXC=1 bash scripts/ci-java.sh
bash scripts/compat-check.sh
```

The licensed check builds the agent, executes the Java suites and runs an isolated game initialization smoke test. A missing sandbox, failed probe or scan error blocks startup. See [the maintenance guide](AGENTS.md) for tests without game files.

On a configured Mac, `./deploy --local` builds test ZIPs for this Mac, Windows and Linux without publishing. See [cross-build setup](doc/WORKSHOP.md). Extract the entire `-local.zip` for your OS and CPU. The bundled loader works before Workshop publication. A licensed game installation is required.

For an unattended desktop run, close the game and run `bash scripts/build-launcher.sh --test` after the [one-time setup](doc/WORKSHOP.md). It tests the launcher, builds and extracts a local ZIP, checks game startup, saves a temporary world and continues it in a fresh process. CI uses synthetic inputs only.

### Local macOS checks

Use a clean feature branch and a logged-in Mac desktop with Rust 1.95, JDK 25 and a C compiler. Review the commit before running it locally. Never run untrusted PRs on a personal Mac.

- `./ci-macos` tests a temporary copy of the committed tree without pushing or reporting.
- `./ci-macos --push` runs the checks, pushes that exact commit to the current feature branch on origin, then records the result with the repository owner's GitHub CLI account. Use this before opening a PR or updating one.
- `./ci-macos --record` tests and reports an already pushed commit. A running workflow does not recheck a late report. Use a full rerun to evaluate it again.

The PR checks the latest owner status for its head and compares the tested tree to the merge tree. Only an exact match on a same-repository PR skips the three hosted Mac jobs. The status is an owner assertion, not hardware attestation. Missing reports, forks and changed trees use hosted Macs. Manual and weekly runs include Metal. Protected master relies on the required PR checks instead of repeating CI on push. Linux and Windows still need Actions capacity.


```sh
runtime/target/debug/szb-launch discover
runtime/target/debug/szb-scan /path/to/mod
runtime/target/debug/szb-launch smoke java/build/jdk25/libs/ZombieBuddy.jar
runtime/target/debug/szb-launch run java/build/jdk25/libs/ZombieBuddy.jar /path/to/mod
```

Keep `szb-launch`, `szb-probe` and `szb-scan` from the same build together. Each scan needs a working sandbox backend (Bubblewrap on Linux). The standalone scanner reads the specified paths directly with read-only access and prints JSON with absolute paths.

Pass individual mod directories with a `mod.info` under the root, `42` or `common`. The launcher scans a read-only snapshot and enables the selected IDs for this session. Java approval still applies. Never pass the upstream agent, your home directory, a Steam library or an entire Workshop collection. Remove legacy Steam agent arguments before switching.

[Workshop inspection results](tests/workshop/README.md) · [Modding guide](doc/ModdingGuide.md) · [2.x migration](doc/Migrating2xTo3x.md) · [Offline signatures](doc/ModSigning.md)
