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
