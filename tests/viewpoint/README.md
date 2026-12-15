# Viewpoint init-only check

`run_viewpoint_init.py` is a short stdlib wrapper around
`scripts/run-t3-local.sh tests/zbspec/fixture` plus explicitly supplied
owner-provided mod paths. It is **init-only**: it checks launcher exit, exact
PZ log lines (`LOG  : Lua          f:0> ZBSPEC_RESULT 3/0/0/sp`,
`LOG  : Mod          f:0> loading Viewpoint`,
`LOG  : General      f:0> GraphicsCard: ...`, and
`LOG  : General      f:0> OpenGL version: ...` >= 4.3), and on Apple silicon
the actual `[MooGLLoader] ...` preload success line from upstream
`awkay/project-zomboid-viewpoint-macos` `PreMain.java`. Marker checks are
supplementary; this does not claim gameplay, world loading, saves, shaders, or
rendered-world compatibility.

Usage (licensed owner machine only; no downloads or auto-discovery):

```sh
python3 tests/viewpoint/run_viewpoint_init.py \
  --viewpoint /path/to/owner/Viewpoint \
  --moogl /path/to/owner/MooGL   # required on Apple silicon
```

Prerequisites: explicit Viewpoint mod `id=Viewpoint`, and on Apple silicon
explicit MooGL mod `id=MooGL` with `42/media/java/MooGLLoader.jar`,
`libs/libmoogl.dylib`, and `libs/libglfw.dylib`; locally built agent jar,
wrapper, and ZBSpec fixture. Missing or invalid prerequisites return `78`
BLOCKED. The script never grants trust, edits approvals/policy, bypasses the
launcher, or invokes the game in tests. Run offline tests with:

```sh
python3 -m unittest tests.test_viewpoint
```
