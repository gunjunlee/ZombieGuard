package me.zed_0xff.zombie_buddy;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Set;

/** Reject accidental direct agent startup. Only the external OS policy provides isolation. */
public final class SandboxGuard {
    private SandboxGuard() {}

    static void enforce() {
        var env = System.getenv();
        var home = Path.of(System.getProperty("user.home"));
        var backend = env.getOrDefault("SZB_SANDBOX_BACKEND", "");
        if (!"1".equals(env.get("SZB_SANDBOX_ACTIVE"))
                || !Set.of("mxc-seatbelt", "mxc-bubblewrap", "windows-appcontainer").contains(backend)
                || !env.getOrDefault("SZB_POLICY_SHA256", "").matches("[0-9a-f]{64}")
                || env.containsKey("SZB_HOST_SECRET")
                || !home.equals(Path.of(env.getOrDefault("HOME", "")))
                || !Files.isReadable(home.resolve("in.txt"))
                || Files.isReadable(home.resolveSibling("secret2.txt"))
                || Files.isWritable(home.resolveSibling("readonly"))) {
            System.err.println("[ZombieGuard] Close the game and start it from ZombieGuard. The safety check failed.");
            Runtime.getRuntime().halt(70);
        }
        System.out.println("[ZombieGuard] SandboxGuard passed (" + backend + ")");
    }
}
