package zombie.gameStates;

import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;

/** Independent CI stand-in at the launcher's entry point. Contains no game code. */
public final class MainScreenState {
    public static void main(String[] args) throws Exception {
        Path cache = Path.of(System.getProperty("user.home"), "Zomboid");
        try {
            verify(cache);
        } catch (Exception | AssertionError failure) {
            try (var out = new java.io.PrintWriter(Files.newBufferedWriter(cache.resolve("mod_storage/failure.txt")))) {
                failure.printStackTrace(out);
            }
            throw failure;
        }
    }

    private static void checkText(String file, String expected) throws Exception {
        String actual = Files.readString(Path.of(file)).strip();
        if (!expected.equals(actual)) throw new AssertionError(file + " expected " + expected + " got " + actual);
    }

    private static void verify(Path cache) throws Exception {
        if (System.getProperty("os.name").startsWith("Windows")) {
            Path natives = Path.of(System.getProperty("java.library.path"));
            if (!Files.isSameFile(natives, Path.of(".")) || !Files.isRegularFile(natives.resolve("ZGFixture.dll")))
                throw new AssertionError("Windows native search path must follow the active game copy");
        }
        if (System.getProperty("os.name").startsWith("Linux")) {
            String[] paths = System.getProperty("java.library.path").split(":");
            if (paths.length != 2 || !Files.isSameFile(Path.of(paths[0]), Path.of("."))
                    || !Files.isRegularFile(Path.of(paths[1], "ZGFixture.so")))
                throw new AssertionError("Linux native search path must include the game and natives directories");
        }
        Path save = cache.resolve("Saves/Sandbox/내 월드/check.txt");
        Path options = cache.resolve("options.ini");
        Path choice = cache.resolve("mods/default.txt");
        if (!Files.readString(choice).contains("mod = ZombieBuddy,") ||
                !Files.isReadable(cache.resolve("mods/ZombieBuddy/42/mod.info")))
            throw new AssertionError("missing mod");
        String installed = "";
        if (Files.exists(cache.resolve("mods/zg-item-0")))
            throw new AssertionError("unselected catalog exposed");
        for (String id : new String[]{"SampleA", "SampleB"}) {
            Path mod = cache.resolve("mods").resolve(id);
            if (Files.isDirectory(mod) != Files.readString(choice).contains("mod = " + id + ","))
                throw new AssertionError("unexpected installation");
            if (Files.isDirectory(mod))
                installed += id.equals("SampleA") ? "A" + Files.readString(mod.resolve("fixture.txt")) : "B";
        }
        Files.writeString(cache.resolve("mod_storage/fixture.txt"), installed);
        if (Boolean.getBoolean("zg.mod.reuse")) {
            Path parent = Path.of("").toAbsolutePath().getParent();
            Files.writeString(cache.resolve("mod_storage/reuse.txt"), parent.getFileName().toString());
        }
        String engine = "";
        for (String name : new String[]{"Camera", "Speed", "Plain"}) {
            String key = name.toLowerCase(java.util.Locale.ROOT);
            Path path = Path.of(name.equals("Camera") ? "media" : ".", key + ".txt");
            if (!name.equals("Plain")) {
                String option = System.getProperty("zg.mod." + key);
                String expected = name.equals("Camera") ? "enabled" : "fast";
                if (!java.util.Objects.equals(option, Files.exists(path) ? expected : null))
                    throw new AssertionError("unexpected launch option");
            }
            if (Files.exists(path)) {
                if (!Files.readString(path).strip().equalsIgnoreCase(name)) throw new AssertionError(name);
                engine += name;
            }
        }
        if (Files.exists(Path.of("shell.txt"))) {
            checkText("done.txt", "done");
            checkText("media/settings.txt", "private");
            checkText("shell.txt", "shell");
            if (Files.exists(Path.of("media/remove.txt")) || Files.exists(Path.of("media/omit.txt"))
                    || Files.exists(Path.of("zombieguard.remove")))
                throw new AssertionError("deleted file returned in game session");
            engine += "Shell";
        } else if (!engine.isEmpty() && !Files.readString(Path.of("media/settings.txt")).equals("original"))
            throw new AssertionError("profile changed with Steam source");
        if (!engine.isEmpty()) {
            Path lua = Path.of("media/lua/shared/fixture.lua");
            for (Path part = lua; part != null; part = part.getParent())
                if (Files.isSymbolicLink(part)) throw new AssertionError("linked Lua path " + part);
            if (!Files.readString(lua).equals("-- fixture")) throw new AssertionError("missing Lua asset");
        }
        if (engine.contains("Camera") != Files.isRegularFile(cache.resolve("mods/ToyCamera/42/mod.info"))
                || engine.contains("Camera") != Files.readString(choice).contains("mod = ToyCamera,"))
            throw new AssertionError("script mod mismatch");
        Files.writeString(cache.resolve("mod_storage/engine.txt"), engine);
        if (Files.notExists(save)) {
            Files.createDirectories(save.getParent());
            Files.writeString(save, "new", StandardOpenOption.CREATE_NEW);
            Files.writeString(options, "soundVolume=3\n");
        } else {
            if (!Files.readString(save).equals("new") || !Files.readString(options).equals("soundVolume=3\n"))
                throw new AssertionError("save or options changed");
            Files.writeString(save, "restored");
        }
    }
}
