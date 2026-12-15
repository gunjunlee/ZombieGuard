package me.zed_0xff.zombie_buddy;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

import zombie.gameStates.ChooseGameInfo;

/** Tell the launcher which displayed mods are needed before PZ reads their media. */
final class ModCatalog {
    private static final Path HOME = Path.of(System.getProperty("user.home"));
    private static final Path STAGE = HOME.resolveSibling("readonly");
    private static final Set<String> ready = new HashSet<>();
    private static int batch;

    static synchronized void prepare(List<String> mods) {
        Path file = STAGE.resolve("catalog.txt");
        try {
            List<String> catalog = Files.readAllLines(file);
            var queue = new ArrayList<>(mods);
            var needed = new HashSet<String>();
            for (int i = 0; i < queue.size(); i++) {
                var mod = ChooseGameInfo.getAvailableModDetails(queue.get(i));
                if (mod != null && needed.add(mod.getId()) && mod.getRequire() != null)
                    queue.addAll(mod.getRequire());
            }
            needed.retainAll(catalog);
            needed.removeAll(ready);
            if (needed.isEmpty()) return;

            // Send only slot flags. The launcher owns all source and destination paths.
            byte[] flags = new byte[catalog.size()];
            for (int i = 0; i < flags.length; i++)
                if (needed.contains(catalog.get(i))) flags[i] = 1;
            Path temp = Files.createTempFile(HOME, "mods-", ".tmp");
            Files.write(temp, flags);
            Files.move(temp, HOME.resolve(".zg-request-" + batch), StandardCopyOption.ATOMIC_MOVE);
            Path done = STAGE.resolve(".zg-ready-" + batch);
            long started = System.nanoTime();
            while (!Files.exists(done)) {
                if (System.nanoTime() - started > 120_000_000_000L)
                    throw new IOException("Mod check timed out");
                Thread.sleep(40);
            }
            ready.addAll(needed);
            batch++;
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("Mod check interrupted", e);
        } catch (IOException e) {
            throw new IllegalStateException("Could not prepare mods", e);
        }
    }
}
