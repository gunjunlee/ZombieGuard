package me.zed_0xff.zombie_buddy;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.jar.Attributes;
import java.util.jar.JarOutputStream;
import java.util.jar.Manifest;

import static org.junit.jupiter.api.Assertions.*;

class SelfUpdaterTest {

    @TempDir
    Path tempDir;

    @Test
    void performUpdate_isNoOpAndPreservesFiles() throws Exception {
        Path current = tempDir.resolve("ZombieBuddy.jar");
        Path replacement = tempDir.resolve("ZombieBuddy-new.jar");
        Files.writeString(current, "current");
        Files.writeString(replacement, "replacement");

        SelfUpdater.performUpdate(current, replacement, "9.9.9");

        assertEquals("current", Files.readString(current));
        assertFalse(Files.exists(tempDir.resolve("ZombieBuddy.jar.bak")));
        assertFalse(Files.exists(tempDir.resolve("ZombieBuddy.jar.new")));
        assertNull(SelfUpdater.getNewVersion());
    }

    @Test
    void checkAndUpdateIfNewer_returnsFalseAndDoesNotReplace() throws Exception {
        Path current = tempDir.resolve("ZombieBuddy.jar");
        Path candidate = tempDir.resolve("candidate.jar");
        Files.writeString(current, "current");
        Files.writeString(candidate, "candidate");

        assertFalse(SelfUpdater.checkAndUpdateIfNewer(candidate, current, "0.0.1", 2));
        assertEquals("current", Files.readString(current));
        assertNull(SelfUpdater.getNewVersion());
    }

    @Test
    void getExclusionReasonSuffix_reportsVersionWithoutReplacing() throws Exception {
        Path jar = tempDir.resolve("ZombieBuddy.jar");
        Manifest manifest = new Manifest();
        manifest.getMainAttributes().put(Attributes.Name.MANIFEST_VERSION, "1.0");
        manifest.getMainAttributes().putValue("Implementation-Version", "3.0.0-beta3");
        try (JarOutputStream out = new JarOutputStream(Files.newOutputStream(jar), manifest)) {
            // manifest-only jar
        }

        assertEquals(" (version 3.0.0-beta3)", SelfUpdater.getExclusionReasonSuffix(jar));
        assertEquals(" (null not found)", SelfUpdater.getExclusionReasonSuffix(null));
        assertTrue(SelfUpdater.getExclusionReasonSuffix(tempDir.resolve("missing.jar")).contains("not found"));
    }
}
