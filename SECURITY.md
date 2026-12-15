# Security policy

**Experimental preview. Do not run untrusted mods on a personal machine.** Report security issues privately to the maintainer through GitHub private vulnerability reporting. Omit personal paths, game files, keys and live mod samples.

## Boundary

The trusted host consists of the OS, launcher, companion probe, built agent, local game installation and bundled JVM. Supply these from trusted sources. A mod is untrusted even if signed. All mods share the JVM and can interfere with each other and with the disposable game session.

1. The launcher copies explicitly selected mod directories into a fresh snapshot. Links and nonregular files are rejected. It limits inputs to 50,000 entries and 2 GiB. Built-in YARA-X and bounded archive inspection reject critical findings and inspection errors. ASM reports selected API references inside the JVM. Neither a clean scan nor an author signature grants host access.
2. Before launching Java, [MXC](https://github.com/microsoft/mxc) runs a trusted probe under the requested filesystem, environment, UI and network policy. A missing capability, warning, timeout, invalid report or failed check blocks execution. The JVM receives the same grants and its own command and timeout. The digest correlates requests locally. It cannot authenticate binaries or prove OS enforcement.
3. The launcher grants read access to the installation and staged files, provides a temporary writable home, and requests no network, including host loopback. The probe checks access controls with disposable files and a real listener. The Java guard rejects accidental direct startup. Sandbox enforcement remains outside the JVM. Never use raw `-javaagent` as a launch method.

## Limits

- macOS uses a custom Seatbelt profile. Shell startup, the JVM, GUI services, shared memory and GPU access leave attack surface. Linux uses Bubblewrap. Windows uses ProcessContainer and needs PSEC. The denied-executable check covers a specific binary. No universal process, IPC, clipboard or screen-capture protection is claimed.
- Native code, graphics drivers, denial of service, concurrent modification of parent directories by another host process and coverage of unusual file formats remain review areas. The licensed smoke test uses only a local Lua fixture. A separate [Viewpoint session](tests/viewpoint/README.md) ran on an authorized Mac with two approved JAR hashes and two pinned native libraries after [static inspection](tests/workshop/README.md). No whole-system security guarantee is available.
- Offline Workshop identity and ban metadata can be unknown. The historical signed authors snapshot is extended by two reviewed offline publisher identities for Viewpoint and MooGL. These keys verify JAR signatures only. They grant no preload or author approvals and do not cover Lua or native files. Offline signatures do not establish current revocation status. Preloading requires both a valid JAR signature and a stored approval for its exact SHA-256. A preload configuration alone grants nothing. No upstream updater or author service is contacted. No real saves, multiplayer or persistent approval store are enabled.

## Change control

A same-branch hash manifest detects drift. The fork requires ten GitHub Actions checks and code owner review for protected paths on `master`, including administrator changes. Only repository administrators may create, move or delete tags. Keep administrator credentials out of automation. A proposal from automation is untrusted. The diagnosis workflow receives fixed job labels only for repair, never raw logs. Its optional proposal and isolated retest jobs have no publishing authority. No automatic distribution of this preview is permitted while OS and licensed tests are incomplete.
