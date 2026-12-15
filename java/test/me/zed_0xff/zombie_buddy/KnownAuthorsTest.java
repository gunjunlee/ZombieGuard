package me.zed_0xff.zombie_buddy;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.jupiter.api.Assertions.*;

class KnownAuthorsTest {

    @TempDir
    Path tempDir;

    private String previousConfigDir;

    @BeforeEach
    void setUp() {
        previousConfigDir = Agent.arguments.put("config_dir", tempDir.toString());
    }

    @AfterEach
    void tearDown() {
        if (previousConfigDir == null) {
            Agent.arguments.remove("config_dir");
        } else {
            Agent.arguments.put("config_dir", previousConfigDir);
        }
    }

    @Test
    void loadAuthors_withoutCache_usesBundledSnapshotAndDoesNotWrite() {
        var authors = KnownAuthors.loadAuthors();
        assertFalse(authors.isEmpty());
        assertTrue(authors.values().stream().anyMatch(a -> "Zed".equals(a.name)));
        assertFalse(Files.exists(tempDir.resolve(KnownAuthors.CACHE_FILE_NAME)));
    }

    @Test
    void duplicatePublisherRequiresIdenticalKeys() {
        var authors = KnownAuthors.loadAuthors();
        long id = 76561198033634624L;
        var publisher = new SteamWorkshop.SteamID64(id);
        var original = authors.get(publisher);
        KnownAuthors.addPublisher(authors, id, "same", original.keys.getFirst());
        assertSame(original, authors.get(publisher));
        KnownAuthors.addPublisher(authors, id, "changed", "0".repeat(64));
        assertFalse(authors.containsKey(publisher));
    }

    @Test
    void publishedIdentitiesDoNotAuthorizeUnsignedOrMismatchedInput() throws Exception {
        var authors = KnownAuthors.loadAuthors();
        var publisher = new SteamWorkshop.SteamID64(76561198033634624L);
        var other = new SteamWorkshop.SteamID64(76561198022059721L);
        assertEquals(1, authors.get(publisher).keys.size());
        assertEquals(1, authors.get(other).keys.size());
        var jar = tempDir.resolve("test.jar");
        var sig = tempDir.resolve("test.jar.zbs");
        var hash = "0".repeat(64);
        assertInstanceOf(ZBSVerifier.MissingSignature.class, ZBSVerifier.verify(jar, sig, hash, publisher, authors));
        Files.writeString(sig, "ZBS\nSteamID64:" + publisher.value() + "\nSignature:" + "0".repeat(128) + "\n");
        assertInstanceOf(ZBSVerifier.InvalidSignature.class, ZBSVerifier.verify(jar, sig, hash, other, authors));
        assertInstanceOf(ZBSVerifier.InvalidSignature.class, ZBSVerifier.verify(jar, sig, hash, publisher, authors));
    }

    @Test
    void loadAuthors_ignoresLocalCacheOverrideAndUsesBundledSnapshot() throws Exception {
        String cache = "{\"updated_at\":\"x\",\"authors\":[{\"id\":1,\"name\":\"A\",\"keys\":[]}],\"signature\":\"00\"}";
        Path cacheFile = tempDir.resolve(KnownAuthors.CACHE_FILE_NAME);
        Files.writeString(cacheFile, cache);

        var authors = KnownAuthors.loadAuthors();
        assertFalse(authors.isEmpty());
        assertTrue(authors.values().stream().anyMatch(a -> "Zed".equals(a.name)));
        assertEquals(cache, Files.readString(cacheFile));
    }
}
