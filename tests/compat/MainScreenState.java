package zombie.gameStates;

import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;

/** Independent CI stand-in at the launcher's entry point. Contains no game code. */
public final class MainScreenState {
    public static void main(String[] args) throws Exception {
        Path cache = Path.of(System.getProperty("user.home"), "Zomboid");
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
        if (!engine.isEmpty() && !Path.of("media/lua/shared/fixture.lua").toRealPath()
                .startsWith(Path.of(".").toRealPath()))
            throw new AssertionError("Lua real path outside game directory");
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
