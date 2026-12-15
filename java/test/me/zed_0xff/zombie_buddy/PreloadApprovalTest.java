package me.zed_0xff.zombie_buddy;

import static me.zed_0xff.zombie_buddy.ModFlags.MF_PRELOAD;
import static me.zed_0xff.zombie_buddy.ModFlags.MF_SIGNED;
import static me.zed_0xff.zombie_buddy.ModFlags.MF_VALID;
import static org.junit.jupiter.api.Assertions.*;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.jar.Attributes;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;
import java.util.jar.Manifest;

class PreloadApprovalTest {
    private static final String HASH_A = "a".repeat(64);
    private static final String HASH_B = "b".repeat(64);

    @TempDir
    Path tempDir;

    private String previousConfigDir;
    private boolean previousAllowUnsigned;

    @BeforeEach
    void setUp() {
        previousConfigDir = Agent.arguments.put("config_dir", tempDir.toString());
        previousAllowUnsigned = Loader.g_allowUnsignedMods;
    }

    @AfterEach
    void tearDown() {
        Loader.g_allowUnsignedMods = previousAllowUnsigned;
        if (previousConfigDir == null) {
            Agent.arguments.remove("config_dir");
        } else {
            Agent.arguments.put("config_dir", previousConfigDir);
        }
        Loader.initConfig();
    }

    @Test
    void missingApprovals_rejectsValidSignedPreload() {
        JarDecisionTable approvals = Loader.loadPreloadApprovalTable();

        assertTrue(approvals.isEmpty());
        assertFalse(Loader.isPreloadAllowed(validSigned(), approvals, HASH_A));
    }

    @Test
    void explicitTrueHashDecision_acceptsOnlyValidSignedPreload() {
        saveApproval(HASH_A, true);
        JarDecisionTable approvals = Loader.loadPreloadApprovalTable();

        assertTrue(Loader.isPreloadAllowed(validSigned(), approvals, HASH_A));
        assertFalse(Loader.isPreloadAllowed(validSigned(), approvals, HASH_B));
        assertFalse(Loader.isPreloadAllowed(unsignedValid(), approvals, HASH_A));
        assertFalse(Loader.isPreloadAllowed(signedButInvalid(), approvals, HASH_A));
        assertFalse(Loader.isPreloadAllowed(ZBSVerifier.CheckResult.DISABLED, approvals, HASH_A));
        assertFalse(Loader.isPreloadAllowed(null, approvals, HASH_A));
    }

    @Test
    void deniedHashDecision_rejectsValidSignedPreload() {
        saveApproval(HASH_A, false);
        JarDecisionTable approvals = Loader.loadPreloadApprovalTable();

        assertFalse(Loader.isPreloadAllowed(validSigned(), approvals, HASH_A));
    }

    @Test
    void changedJarHash_rejectsPreviouslyApprovedSignedPreload() {
        saveApproval(HASH_A, true);
        JarDecisionTable approvals = Loader.loadPreloadApprovalTable();

        assertFalse(Loader.isPreloadAllowed(validSigned(), approvals, HASH_B));
    }

    @Test
    void malformedApprovalFile_failsClosed() throws IOException {
        Files.writeString(
            tempDir.resolve(ModApprovalsStore.JSON_FILE_NAME),
            "{\"formatVersion\":2,\"mods\":[",
            StandardCharsets.UTF_8
        );

        JarDecisionTable approvals = Loader.loadPreloadApprovalTable();

        assertTrue(approvals.isEmpty());
        assertFalse(Loader.isPreloadAllowed(validSigned(), approvals, HASH_A));
    }

    @Test
    void preloadMods_rejectsUnsignedJarEvenWithHashApprovalAndTrustedAuthor() throws IOException {
        Path modDir = tempDir.resolve("mods").resolve("testmod");
        Files.createDirectories(modDir);
        Path infPath = modDir.resolve("mod.info");
        Files.writeString(
            infPath,
            "name=Test Preload\njavaPkgName=testpkg\njavaJarFile=test.jar\n",
            StandardCharsets.UTF_8
        );
        Path jarPath = modDir.resolve("test.jar");
        writePreloadJar(jarPath);
        String hash = Utils.sha256Hex(jarPath);
        assertNotNull(hash);

        saveApproval(hash, true);
        Config config = new Config()
            .withPreloadMod("testmod", new Config.PreloadMod(infPath, jarPath))
            .withTrustedAuthor(new SteamWorkshop.SteamID64(76561198033634624L));
        Config.save(config);
        Loader.g_allowUnsignedMods = true;
        Loader.initConfig();

        Loader.preloadMods();

        assertFalse(Config.load().preload_mods().containsKey("testmod"));
        assertTrue(Loader.getActiveJavaMods().stream().noneMatch(
            state -> state.id().equals("testmod")
        ));
    }

    @Test
    void preloadWithoutPersistFlag_isNotScheduledForNextBoot() throws IOException {
        Loader.initConfig();
        Path modDir = tempDir.resolve("mods").resolve("testmod");
        Files.createDirectories(modDir);
        Path infPath = modDir.resolve("mod.info");
        Files.writeString(
            infPath,
            "name=Test Preload\njavaPkgName=testpkg\njavaJarFile=test.jar\n",
            StandardCharsets.UTF_8
        );
        Path jarPath = modDir.resolve("test.jar");
        writePreloadJar(jarPath);
        JarBatchApprovalProtocol.Entry entry = new JarBatchApprovalProtocol.Entry(
            "testmod", null, jarPath, infPath, "c".repeat(64), null, true,
            new ModFlags(MF_PRELOAD), "Test Preload",
            new JarBatchApprovalProtocol.Entry.ZBSignature(
                true, new SteamWorkshop.SteamID64(76561198033634624L), ""
            ),
            null
        );
        var decisions = new JarDecisionTable();
        Loader.applyBatchApprovalLines(List.of(entry), decisions);
        assertEquals(Boolean.TRUE, decisions.get(entry.sha256));
        Loader.g_allowUnsignedMods = true;
        Loader.preloadMods();
        assertFalse(Config.load().preload_mods().containsKey("testmod"));
        assertFalse(Files.exists(Config.jsonPath()));
    }

    private void saveApproval(String hash, boolean decision) {
        ModApprovalsStore.FileData data = new ModApprovalsStore.FileData();
        data.mods.add(new ModApprovalsStore.ModEntry(
            "testmod", null, hash, decision, null, null
        ));
        ModApprovalsStore.save(data);
    }

    private static ZBSVerifier.CheckResult validSigned() {
        return new ZBSVerifier.CheckResult(
            new ModFlags(MF_VALID | MF_SIGNED),
            new SteamWorkshop.SteamID64(76561198033634624L),
            null,
            "",
            null,
            null
        );
    }

    private static ZBSVerifier.CheckResult unsignedValid() {
        return ZBSVerifier.CheckResult.unsignedAllowed(null);
    }

    private static ZBSVerifier.CheckResult signedButInvalid() {
        return new ZBSVerifier.CheckResult(
            new ModFlags(MF_SIGNED),
            new SteamWorkshop.SteamID64(76561198033634624L),
            null,
            "",
            "invalid ZBS",
            null
        );
    }

    private static void writePreloadJar(Path jarPath) throws IOException {
        Manifest manifest = new Manifest();
        manifest.getMainAttributes().put(Attributes.Name.MANIFEST_VERSION, "1.0");
        manifest.getMainAttributes().putValue("ZB-Preload", "true");
        try (JarOutputStream out = new JarOutputStream(Files.newOutputStream(jarPath), manifest)) {
            out.putNextEntry(new JarEntry("testpkg/Marker.txt"));
            out.write("marker".getBytes(StandardCharsets.UTF_8));
            out.closeEntry();
        }
    }
}
