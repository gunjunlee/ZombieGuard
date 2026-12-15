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
