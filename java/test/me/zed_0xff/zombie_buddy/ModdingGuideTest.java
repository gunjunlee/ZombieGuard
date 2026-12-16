package me.zed_0xff.zombie_buddy;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashSet;
import java.util.List;
import java.util.regex.Pattern;
import java.util.spi.ToolProvider;
import me.zed_0xff.zombie_buddy.transformers.Pipeline;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import static org.junit.jupiter.api.Assertions.*;

class ModdingGuideTest {
    private static String block(String guide, String language) {
        var blocks = Pattern.compile("(?ms)^```" + language + "\\n(.+?)\\n```$")
                .matcher(guide).results().toList();
        assertEquals(1, blocks.size(), language);
        return blocks.getFirst().group(1);
    }

    @Test
    void compileAndValidateWithoutRunningMod(@TempDir Path root) throws Exception {
        String guide = Files.readString(Path.of("../doc/ZombieGuard-Modding.md")).replace("\r\n", "\n");
        Path source = root.resolve("src/example/hello/HelloPatch.java");
        Path version = root.resolve("HelloGuard/42");
        Path jar = version.resolve("media/java/HelloGuard.jar");
        Path classes = Files.createDirectory(root.resolve("classes"));
        Files.createDirectories(source.getParent());
        Files.createDirectories(jar.getParent());
        Files.writeString(source, block(guide, "java"));
        Files.writeString(version.resolve("mod.info"), block(guide, "ini"));
        assertEquals(0, ToolProvider.findFirst("javac").orElseThrow().run(System.out, System.err,
                "-proc:none", "--release", "25", "-cp", System.getProperty("guide.loader"),
                "-d", classes.toString(), source.toString()));
        assertEquals(0, ToolProvider.findFirst("jar").orElseThrow().run(System.out, System.err,
                "--create", "--file", jar.toString(), "-C", classes.toString(), "."));
        var info = JavaModInfo.parse(version);
        assertNotNull(info);
        assertTrue(Files.isSameFile(jar, info.jarPath()));
        var mod = Pipeline.transformPatchJar(jar, info.javaPkgName());
        assertEquals(List.of("example.hello.HelloPatch"), mod.patches());
        PatchEngine.validateMod(mod);
    }

    @Test
    void libraryHooksMatchPublishedTable() throws Exception {
        var documented = new HashSet<String>();
        for (String line : Files.readAllLines(Path.of("../doc/ZombieGuard-Modding.md"))) {
            if (!line.startsWith("| `")) continue;
            var cells = line.split("[|]");
            var type = cells[1].strip().replace("`", "");
            for (String name : cells[2].replace("`", "").split(",")) {
                String method = name.strip();
                assertTrue(documented.add(type + "." + method), line);
                assertTrue(PatchEngine.allowedTarget(type, method), line);
            }
        }
        assertEquals(PatchEngine.GAME_HOOKS, documented);
    }
}
