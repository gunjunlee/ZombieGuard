# Verification and remaining work

## Preview baseline · 2026-12-15

Forked [ZombieBuddy at c404342](https://github.com/zed-0xff/ZombieBuddy/tree/c404342fb616cf1227da3072d4167d90feef5e8d) under MIT. The offline agent is built here. The legacy ID and API remain for existing Java and Lua mods. This fork does not follow upstream releases.

| Check | Evidence | Remaining |
| --- | --- | --- |
| Build and standalone JDK 25 | [Windows x64, Linux x64 and macOS Arm](https://github.com/gunjunlee/ZombieBuddy/actions/runs/49463792016) built the runtime and passed the standalone agent, reflection, JIT and JNI jobs | Public CI has no licensed game classes |
| OS isolation | [Linux, macOS and Windows 11 Arm](https://github.com/gunjunlee/ZombieBuddy/actions/runs/49463792016) passed the initial tests and 13 checks per probe. [Six isolation tests](https://github.com/gunjunlee/ZombieBuddy/actions/runs/49466162382) passed on all three. Windows Server blocked with exit 78 | Repeat Windows 11 PSEC on x64 |
| Sandboxed JVM | Linux x64 and macOS Arm passed both profiles. [Windows 11 Arm](https://github.com/gunjunlee/ZombieBuddy/actions/runs/49467198370/job/152278444295) passed the game UI profile after the canonical path fix. These checks cover the startup guard, instrumentation, reflection, JNI and JIT | Strict headless JVM startup still fails on Windows 11 Arm with `0xC0000142` (DLL initialization). Preserve the Win32k restriction and block release |
| Native GPU | Apple M4 Pro passed shader compilation and a Metal compute dispatch through JNI in the isolated game UI profile. A CPU-only library failed the Metal marker check | No world rendering or cross-platform graphics validation yet |
| Licensed game | macOS 26.5.2 Arm, Apple M4 Pro, Build 42.23.0, Steam 27379912, JRE 25.0.5.1. Unit 181/181 and vanilla 27/27. Patched 40/48 with 8 existing intentional aborts. [ZBSpec](tests/zbspec/README.md) 3/3 through game initialization. OpenGL 2.1 Metal. Lua require and sysctl warnings remain | Full world, other OSes, other builds and the eight unfinished tests |
| [Project Viewpoint](https://steamcommunity.com/sharedfiles/filedetails/?id=3809306528) | [Static inspection](tests/workshop/README.md) covered Viewpoint 0.1.7.1, [MooGL](https://github.com/awkay/project-zomboid-viewpoint-macos) 0.7.0 and five more Workshop items. The fork verified 15 of 16 JARs. NaturalDrive42 was unsigned. No third-party code was run | Disposable sessions cannot carry preload approvals across restarts. Verify [initialization](tests/viewpoint/README.md), OpenGL 4.3+, shaders, camera and world rendering on authorized GPU hosts |

## Next gates

1. Repeat the isolated JVM and GPU checks on supported desktop OS versions. Review native access, IPC, screen capture, path races and resource limits. Keep unsupported environments blocked.
2. Revalidate after any public Steam branch build change, including newly visible betas and RCs. Record the bundled JVM and game fingerprints each time. [Daily monitoring](https://github.com/gunjunlee/ZombieBuddy/actions/runs/49467205599) covers Workshop timestamps for Viewpoint and MooGL, selected libraries and OSV. [Weekly inspection](https://github.com/gunjunlee/ZombieBuddy/actions/runs/49467202307) compares the seven real Workshop releases with reviewed data. Weekly CI exercises runner updates. Private game branches and full OS advisories need separate coverage.
3. Keep repair opt-in and unprivileged. Require independent security and licensed game results for the same commit before authorizing automated merges or releases. Use [standard public runners](https://docs.github.com/en/billing/concepts/product-billing/github-actions) and no persistent personal host. Budget target is KRW 10,000 per month after stabilization. Paid compute and API usage require approval.
