package me.zed_0xff.zombie_buddy.patches;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import me.zed_0xff.zombie_buddy.Agent;
import me.zed_0xff.zombie_buddy.annotations.Patch;

/** Offer text to the launcher for manual review. Never use the desktop clipboard here. */
@Patch(className = "zombie.core.Clipboard", methodName = "setClipboard")
public class Patch_Clipboard {
    @Patch.OnEnter(skipOn = true)
    public static boolean enter(@Patch.Argument(0) String text) {
        if (!Agent.arguments.containsKey("launcher_stop")) return false;
        Patch_Clipboard.offer(text);
        return true;
    }

    // Bypass the game's logging PrintStream. Keep the descriptor open for the whole JVM.
    private static final PrintStream pipe = new PrintStream(
        new FileOutputStream(FileDescriptor.out), true, StandardCharsets.US_ASCII);

    public static void offer(String text) {
        if (text == null || text.isBlank() || text.length() > 32768) return;
        byte[] bytes = text.getBytes(StandardCharsets.UTF_8);
        if (bytes.length <= 32768) pipe.println("ZG_COPY " + Base64.getEncoder().encodeToString(bytes));
    }
}
