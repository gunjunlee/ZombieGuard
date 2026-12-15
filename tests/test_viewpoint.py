import importlib.util
import pathlib
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "tests" / "viewpoint" / "run_viewpoint_init.py"


def load_module():
    spec = importlib.util.spec_from_file_location("viewpoint_init", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


vp = load_module()


def make_mod(root: pathlib.Path, name: str, mod_id: str, moogl: bool = False) -> pathlib.Path:
    mod = root / name
    (mod / "42").mkdir(parents=True)
    (mod / "42" / "mod.info").write_text(f"name={name}\nid={mod_id}\n", encoding="utf-8")
    if moogl:
        (mod / "42" / "media" / "java").mkdir(parents=True)
        (mod / "42" / "media" / "java" / "MooGLLoader.jar").write_bytes(b"stub")
        (mod / "libs").mkdir()
        (mod / "libs" / "libmoogl.dylib").write_bytes(b"stub")
        (mod / "libs" / "libglfw.dylib").write_bytes(b"stub")
    return mod


def make_root():
    tmp = tempfile.TemporaryDirectory()
    root = pathlib.Path(tmp.name)
    (root / "scripts").mkdir()
    wrapper = root / "scripts" / "run-t3-local.sh"
    wrapper.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
    wrapper.chmod(0o755)
    fixture = root / "tests" / "zbspec" / "fixture"
    (fixture / "42").mkdir(parents=True)
    (fixture / "42" / "mod.info").write_text("id=ZBSpecFixture\n", encoding="utf-8")
    agent = root / "java" / "build" / "jdk25" / "libs" / "ZombieBuddy.jar"
    agent.parent.mkdir(parents=True)
    agent.write_bytes(b"stub")
    return tmp, root, make_mod(root, "Viewpoint", "Viewpoint"), make_mod(root, "MooGL", "MooGL", moogl=True)


APPLE_PASS_LOG = """\
[MooGLLoader] opengl=/mods/MooGL/libs/libmoogl.dylib (set org.lwjgl.opengl.libname) glfw=/mods/MooGL/libs/libglfw.dylib (set org.lwjgl.glfw.libname)
[ZB] class com.fulcrologic.moogl.PreMain: method premain() invoked successfully
LOG  : General      f:0> GraphicsCard: Apple Apple M4 Pro
LOG  : General      f:0> OpenGL version: 4.6.0 Compatibility Profile MooGL
LOG  : General      f:0> [Viewpoint] loaded
LOG  : General      f:0> [ZB] class viewpoint.Main: method main() invoked successfully
LOG  : Mod          f:0> loading Viewpoint
LOG  : Lua          f:0> ZBSPEC_RESULT 3/0/0/sp
"""

LINUX_PASS_LOG = """\
LOG  : General      f:0> GraphicsCard: Test GPU
LOG  : General      f:0> OpenGL version: 4.3.0 Compatibility Profile
LOG  : General      f:0> [Viewpoint] loaded
LOG  : General      f:0> [ZB] class viewpoint.Main: method main() invoked successfully
LOG  : Mod          f:0> loading Viewpoint
LOG  : Lua          f:0> ZBSPEC_RESULT 3/0/0/sp
"""


class FakeProc:
    def __init__(self, returncode=0, stdout=""):
        self.returncode = returncode
        self.stdout = stdout


class ViewpointInitTests(unittest.TestCase):
    def test_apple_silicon_pass_and_wrapper_arguments(self):
        tmp, root, viewpoint, moogl = make_root()
        self.addCleanup(tmp.cleanup)
        calls = []

        def runner(cmd, **kwargs):
            calls.append((cmd, kwargs))
            return FakeProc(0, APPLE_PASS_LOG)

        code = vp.run(viewpoint, moogl, root=root, system="Darwin", machine="arm64", runner=runner)
        self.assertEqual(code, 0)
        self.assertEqual(
            calls[0][0],
            ["bash", str(root / "scripts" / "run-t3-local.sh"), "tests/zbspec/fixture", str(viewpoint), str(moogl)],
        )

    def test_linux_pass_without_moogl(self):
        tmp, root, viewpoint, _ = make_root()
        self.addCleanup(tmp.cleanup)
        code = vp.run(
            viewpoint, None, root=root, system="Linux", machine="x86_64",
            runner=lambda *a, **k: FakeProc(0, LINUX_PASS_LOG),
        )
        self.assertEqual(code, 0)

    def test_blocked_missing_prereqs_never_runs_wrapper(self):
        tmp, root, viewpoint, moogl = make_root()
        self.addCleanup(tmp.cleanup)
        called = []

        def runner(*args, **kwargs):
            called.append(True)
            return FakeProc(0, APPLE_PASS_LOG)

        self.assertEqual(
            vp.run(viewpoint, None, root=root, system="Darwin", machine="arm64", runner=runner), 78
        )
        self.assertEqual(
            vp.run(None, moogl, root=root, system="Darwin", machine="arm64", runner=runner), 78
        )
        self.assertFalse(called)

    def test_blocked_wrong_mod_id_or_missing_moogl_files(self):
        tmp, root, viewpoint, moogl = make_root()
        self.addCleanup(tmp.cleanup)
        bad = make_mod(root, "BadViewpoint", "NotViewpoint")
        self.assertIn(
            "Viewpoint mod.info id must be 'Viewpoint'",
            "\n".join(vp.prereq_errors(bad, moogl, root=root, system="Darwin", machine="arm64")),
        )
        (moogl / "libs" / "libmoogl.dylib").unlink()
        self.assertIn(
            "MooGL missing required file: libs/libmoogl.dylib",
            "\n".join(vp.prereq_errors(viewpoint, moogl, root=root, system="Darwin", machine="arm64")),
        )

    def test_failures_on_exit_markers_prefixes_renderer_opengl_viewpoint(self):
        cases = [
            (FakeProc(1, APPLE_PASS_LOG), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace("3/0/0/sp", "2/1/0/sp")), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace("LOG  : Lua          f:0> ZBSPEC_RESULT 3/0/0/sp\n", "")), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace("LOG  : Lua          f:0> ", "ZBSPEC_RESULT 3/0/0/sp\n# ")), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace("LOG  : Mod          f:0> loading Viewpoint", "LOG  : Mod          f:0> not loading Viewpoint")), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace("LOG  : Mod          f:0> loading Viewpoint", "loading Viewpoint")), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace("LOG  : General      f:0> GraphicsCard: Apple Apple M4 Pro\n", "")), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace("LOG  : General      f:0> GraphicsCard:", "GraphicsCard:")), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace("OpenGL version: 4.6.0", "OpenGL version: 4.2.0")), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace(" Compatibility Profile MooGL", "")), "Darwin", "arm64"),
            (FakeProc(0, APPLE_PASS_LOG.replace("[MooGLLoader] opengl=", "[MooGLLoader] dylib check failed opengl=")), "Darwin", "arm64"),
        ]
        for proc, system, machine in cases:
            with self.subTest(stdout=proc.stdout):
                tmp, root, viewpoint, moogl = make_root()
                self.addCleanup(tmp.cleanup)
                code = vp.run(
                    viewpoint, moogl, root=root, system=system, machine=machine,
                    runner=lambda *a, p=proc, **k: p,
                )
                self.assertEqual(code, 1)

    def test_missing_or_non_logged_viewpoint_loaded_marker_rejected(self):
        missing = APPLE_PASS_LOG.replace("LOG  : General      f:0> [Viewpoint] loaded\n", "")
        self.assertEqual(vp.evaluate(0, missing, apple_silicon=True), 1)
        wrong_prefix = APPLE_PASS_LOG.replace(
            "LOG  : General      f:0> [Viewpoint] loaded",
            "[Viewpoint] loaded",
        )
        self.assertEqual(vp.evaluate(0, wrong_prefix, apple_silicon=True), 1)

    def test_rejects_jvm_and_loader_failures_even_with_all_markers(self):
        failures = [
            "LOG  : General      f:0> class viewpoint.Main: error invoking main(): java.lang.UnsatisfiedLinkError: org.lwjgl.system.windows.WinBase.nGetModuleHandle",
            "LOG  : General      f:0> Caused by: java.lang.ExceptionInInitializerError: Exception java.lang.IllegalStateException: no /viewpoint/build.properties in the mod's JAR [in thread \"main\"]",
            "[MooGLLoader] no expected dylib hashes in the loader jar; not setting anything",
            "MGL GL Error in tex_buffer_impl: 0x505",
            "MGL: buffer texture binding table exhausted",
            "[MooGLLoader] cannot resolve loader jar location: java.lang.NullPointerException: Cannot invoke \"java.security.CodeSource.getLocation()\"",
            "LOG  : General      f:0> [Viewpoint] addons: the addon system could not start, no addon will run: java.lang.NoClassDefFoundError: Could not initialize class viewpoint.platform.Build",
            "java.lang.UnsatisfiedLinkError: org.lwjgl.system.windows.WinBase.nGetModuleHandle",
            "LOG  : General      f:0> [ZB] Failed to transform/load patch jar Viewpoint.jar: broken",
            "LOG  : General      f:0> [ZB] trying to load viewpoint.Main: null",
        ]
        for failure in failures:
            with self.subTest(failure=failure):
                self.assertEqual(
                    vp.evaluate(0, APPLE_PASS_LOG + failure + "\n", apple_silicon=True),
                    1,
                )

    def test_completion_markers_must_appear_exactly_once(self):
        main = vp.VIEWPOINT_MAIN_SUCCESS
        premain = vp.MOOGL_PREMAIN_SUCCESS
        cases = [
            (APPLE_PASS_LOG.replace(main + "\n", ""), True),
            (APPLE_PASS_LOG.replace(main + "\n", main + "\n" + main + "\n"), True),
            (APPLE_PASS_LOG.replace(premain + "\n", ""), True),
            (APPLE_PASS_LOG.replace(premain + "\n", premain + "\n" + premain + "\n"), True),
            (LINUX_PASS_LOG.replace(main + "\n", ""), False),
            (LINUX_PASS_LOG.replace(main + "\n", main + "\n" + main + "\n"), False),
        ]
        for log, apple in cases:
            with self.subTest(apple=apple, log=log):
                self.assertEqual(vp.evaluate(0, log, apple_silicon=apple), 1)

    def test_rejects_viewpoint_lua_stack_failure(self):
        failures = [
            "ERROR: General      f:0> Lua((MOD:Viewpoint)).start> Exception thrown",
            "\tLua((MOD:Viewpoint)).start(Viewpoint_Build.lua:241)",
        ]
        for failure in failures:
            with self.subTest(failure=failure):
                self.assertEqual(
                    vp.evaluate(0, APPLE_PASS_LOG + failure + "\n", apple_silicon=True),
                    1,
                )

    def test_software_renderer_rejected(self):
        log = APPLE_PASS_LOG.replace("Apple Apple M4 Pro", "llvmpipe")
        tmp, root, viewpoint, moogl = make_root()
        self.addCleanup(tmp.cleanup)
        code = vp.run(
            viewpoint, moogl, root=root, system="Darwin", machine="arm64",
            runner=lambda *a, **k: FakeProc(0, log),
        )
        self.assertEqual(code, 1)


if __name__ == "__main__":
    unittest.main()
