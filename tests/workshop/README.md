# Workshop inspection · 2026-12-15

Two independent SteamCMD downloads from the official Workshop yielded the same [scan snapshot](snapshot.json). The scanner inspected 196 targets, including 16 JARs, 56 Lua files and two native libraries. None triggered the critical rejection rules. Every package had high-severity indicators. Counts include repeated compiler and library references and do not measure actual runtime behavior.

| Workshop item | JAR signatures verified | Observations |
| --- | ---: | --- |
| [Project Viewpoint](https://steamcommunity.com/sharedfiles/filedetails/?id=3809306528) 0.1.7.1 | 1/1 | Build 42.22–42.23, ZombieBuddy ≥2.3.0. Process references occur in Java version and GPU diagnostics. HTTP access occurs in the add-on downloader. File access includes settings, caches and a launcher configuration update path. Add-on code defines classes. |
| [MooGL](https://steamcommunity.com/sharedfiles/filedetails/?id=3854597699) 0.7.0 | 1/1 | Requires preload and two native libraries. The sidecar covers the loader JAR. Both arm64 libraries have ad hoc code signatures with no Team ID. Verify the libraries separately. |
| [Zed’s Better FPS](https://steamcommunity.com/sharedfiles/filedetails/?id=3622986450) | 7/7 | Includes several game and loader versions. Class loading indicators require context. |
| [ZBLuaPerfMon](https://steamcommunity.com/sharedfiles/filedetails/?id=3684572876) | 2/2 | Class references include compiler-generated bootstrap methods. Logging uses file APIs. |
| [Exhume 41](https://steamcommunity.com/sharedfiles/filedetails/?id=3718604798) | 2/2 | Preload required. Also declares ZModUnbork. |
| [Better Workshop Upload](https://steamcommunity.com/sharedfiles/filedetails/?id=3619913448) | 2/2 | Declares zdk. Upload functionality is outside the offline session. |
| [NaturalDrive 42](https://steamcommunity.com/sharedfiles/filedetails/?id=3842343091) 0.9.34 | 0/1 | Declares a ZombieBuddy minimum version. No sidecar. File APIs occur in driving logs and road caches. |

## What the checks establish

The audit binds Ed25519 signatures to JAR hashes and recorded Workshop uploader IDs. Keys were compared with the [Viewpoint](https://steamcommunity.com/profiles/76561198033634624) and [MooGL](https://steamcommunity.com/profiles/76561198022059721) publisher profiles and the bundled Zed key. The audit grants no approvals. An unsigned JAR gets no identity credit. A valid signature does not cover unrelated Lua or native files.

Viewpoint.jar SHA-256 is `912c196630a3d881f75aa393a211ee0b70637f5336aaa4cb023ca1338cddf3fa`. Its 41 Lua targets did not trigger these rules. Its JAR includes 6,304 class entries. Repeated MethodHandles references appear in compiler-generated code. The URL connection, process creation and dynamic class definition references merit independent review. Network denial, read-only game files and process restrictions can prevent features. This audit never executes mod code. See the separate [licensed game test](../viewpoint/README.md) for runtime results.

## Java compatibility

We checked direct ZombieBuddy symbol references in all 16 JARs against the fork. The current variants of Better FPS, LuaPerfMon, Exhume 41 and Better Workshop Upload had no missing direct symbols. Some legacy `-2x.jar` variants still reference removed APIs such as `Accessor`, `AdapterFactory` and old patch annotations. MooGL relies on the preload contract. Static checks cannot verify reflective calls or patch targets in the game.

For the pinned Viewpoint JAR, the fork's own ZBS verifier accepted the expected publisher. Its production `ZB2Compat` visitor rewrote 161 of 6,304 classes in memory. A second pass over the rewritten classes made no further changes. String literals used by add-on discovery are outside the type remapping contract. Reproduce with JDK 25 and a locally built fork agent. Keep the mod off the classpath.

```sh
java -Xmx512m -cp java/build/jdk25/libs/ZombieBuddy.jar tests/workshop/ViewpointCompat.java \
  "$RUNNER_TEMP/szb-workshop/items/steamapps/workshop/content/108600/3809306528/mods/Viewpoint/42/media/java/client/Viewpoint.jar"
```

## Repeat

Use OpenSSL 3+ and the locked Rust scanner on an isolated Linux runner. Supply a fresh absolute output directory. The weekly job downloads the packages and checks live public metadata for all seven item IDs, uploader IDs, app, visibility and ban status. Omit `--live-publishers` for a fully offline audit of previously fetched files. The audit compares selected file hashes, counts and rule findings. It omits media excluded by the scanner. Differences require review. Never upload game assets, Workshop packages, raw logs or private paths.

```sh
sudo apt-get update && sudo apt-get install -y bubblewrap
cargo build --locked --manifest-path runtime/Cargo.toml --bin szb-scan --bin szb-probe
bash tests/workshop/fetch.sh "$RUNNER_TEMP/szb-workshop"
python3 tests/workshop/audit.py "$RUNNER_TEMP/szb-workshop/items/steamapps/workshop/content/108600" --check --live-publishers
```

The [Viewpoint initialization gate](../viewpoint/README.md) is separate and requires an authorized game installation and GPU.
