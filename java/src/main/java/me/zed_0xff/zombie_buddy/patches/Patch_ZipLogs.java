package me.zed_0xff.zombie_buddy.patches;

import me.zed_0xff.zombie_buddy.annotations.Patch;
import java.io.IOException;
import java.nio.file.*;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/** ZipFS resolves inaccessible ancestors in AppContainer. Stream the session console directly. */
@Patch(className = "zombie.core.logger.ZipLogs", methodName = "addZipFile")
public class Patch_ZipLogs {
    @Patch.OnEnter(skipOn = true)
    public static boolean enter(@Patch.Argument(0) boolean exiting) {
        if (!"windows-appcontainer".equals(System.getenv("SZB_SANDBOX_BACKEND"))) return false;
        if (exiting) {
            try {
                Patch_ZipLogs.archive(Path.of(System.getenv("HOME"), "Zomboid"));
            } catch (IOException e) {
                System.err.println("ZombieGuard log archive failed: " + e);
            }
        }
        return true;
    }

    public static void archive(Path root) throws IOException {
        Path console = root.resolve("console.txt");
        try (var input = Files.newInputStream(console, LinkOption.NOFOLLOW_LINKS);
             var zip = new ZipOutputStream(Files.newOutputStream(root.resolve("logs.zip"),
                     StandardOpenOption.CREATE_NEW, LinkOption.NOFOLLOW_LINKS))) {
            zip.putNextEntry(new ZipEntry("console.txt"));
            input.transferTo(zip);
        }
    }
}
