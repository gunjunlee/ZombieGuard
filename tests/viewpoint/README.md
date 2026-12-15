# Project Viewpoint verification

## Licensed Mac test · 2026-12-15

Apple M4 Pro, macOS 26.5.2 arm64, Project Zomboid 42.23.0 (Steam build 27379912), bundled Java 25.0.5.1. The tested [Workshop snapshot](../workshop/snapshot.json) includes Viewpoint 0.1.7.1 and MooGL 0.7.0.

A local test launcher staged the two approved signed JARs and pinned both MooGL libraries by SHA-256. It used the fork's MXC Seatbelt policy, a disposable home, network denial and a fresh Muldraugh game. The harness copied only the existing game terms version into the test profile. It automated the loading click and Viewpoint setup with default graphics. The normal launcher does not provision these approvals.

- The MooGL preloader returned. OpenGL reported 4.6.0. ZBSpec passed 3/3. Viewpoint found its build data and shader packs. Its setup window warned that macOS graphics are unsupported.
- The unmodified Workshop build had two startup errors. Viewpoint printed its load banner before its Windows FMOD lookup failed in `WinBase.nGetModuleHandle`. At game start `Viewpoint_Build.lua:241` tried to register `OnDoTileBuilding2`. This game build registers keyboard input under `OnDoTileBuilding_Keyboard`.
- The renderer took 55.4 seconds to initialize. First-person preparation took 78.6 seconds in total. The camera probe recorded 930 post-render callbacks with a player present. Captures at game frames 156, 226 and 310 showed the same location in first-person, third-person and isometric views. The harness used `Viewpoint.View.cycle()`. Its `next()` reports the next mode, so visible frames are necessary evidence.
- MooGL logged 242 buffer texture binding table errors (`tex_buffer_impl: 0x505`) during the captured run. The JVM exited 0. Compatibility remains **failed**. A frame counter and the build support flag `FrameCaps.active()` cannot establish graphics correctness or stability.

A separate in-memory diagnostic kept the game's audio initialization and mapped the mod's keyboard building callback to the current event. The Java entry point returned and the Lua cursor registered. All three views rendered again, with 116 MooGL errors. No diagnostic transformation ships with this fork. Audio output, actual building placement, multiplayer and long sessions remain unverified.

## Initialization check

```sh
python3 tests/viewpoint/run_viewpoint_init.py \
  --viewpoint /path/to/Viewpoint \
  --moogl /path/to/MooGL
```

Use a licensed installation, the locally built agent and explicit mod directories. Supply MooGL on Apple silicon. The wrapper invokes the normal launcher and grants no approvals. Missing prerequisites return 78. A blocked mod cannot pass this check.

Require the game's mod log, the Viewpoint banner, successful Java entry point returns, hardware OpenGL 4.3 or newer and the exact ZBSpec result. On Apple silicon also require MooGL's native loader output. Check for errors even on exit 0. The wrapper ends at initialization. A separate world run must verify player creation and visible camera transitions. Keep captures and game logs private.

Run the offline log tests with `python3 -m unittest discover -s tests -p test_viewpoint.py`.
