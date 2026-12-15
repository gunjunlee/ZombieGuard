import java.io.ByteArrayInputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.HexFormat;
import java.util.zip.ZipInputStream;

import me.zed_0xff.zombie_buddy.KnownAuthors;
import me.zed_0xff.zombie_buddy.SteamWorkshop.SteamID64;
import me.zed_0xff.zombie_buddy.ZBSVerifier;
import me.zed_0xff.zombie_buddy.transformers.bytebuddy.ZB2Compat;
import net.bytebuddy.jar.asm.ClassReader;
import net.bytebuddy.jar.asm.ClassWriter;

/** Run only the fork's visitor. Never define a mod class or add a mod to the classpath. */
public final class ViewpointCompat extends ZB2Compat {
    private static final String EXPECTED = "912c196630a3d881f75aa393a211ee0b70637f5336aaa4cb023ca1338cddf3fa";

    private byte[] rewrite(byte[] input) {
        var writer = new ClassWriter(0);
        new ClassReader(input).accept(createVisitor(writer, input), 0);
        return isModified() ? writer.toByteArray() : null;
    }

    public static void main(String[] args) throws Exception {
        var jar = Path.of(args[0]);
        var sidecar = Path.of(jar + ".zbs");
        if (Files.size(jar) > 64L << 20 || Files.size(sidecar) > 512)
            throw new IllegalArgumentException("Unexpected input size");
        byte[] data = Files.readAllBytes(jar);
        var hash = HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(data));
        if (!EXPECTED.equals(hash) || !(ZBSVerifier.verify(jar, sidecar, hash,
                new SteamID64(76561198033634624L), KnownAuthors.loadAuthors()) instanceof ZBSVerifier.ValidSignature))
            throw new SecurityException("Viewpoint hash or publisher changed");

        int total = 0, changed = 0;
        try (var zip = new ZipInputStream(new ByteArrayInputStream(data))) {
            for (var entry = zip.getNextEntry(); entry != null; entry = zip.getNextEntry()) {
                if (!entry.getName().endsWith(".class")) continue;
                total++;
                var output = new ViewpointCompat().rewrite(zip.readAllBytes());
                if (output == null) continue;
                changed++;
                if (new ViewpointCompat().rewrite(output) != null)
                    throw new AssertionError("Legacy type reference survived remapping");
            }
        }
        System.out.printf("Viewpoint classes=%d remapped=%d%n", total, changed);
        if (total != 6304 || changed != 161) throw new AssertionError("Unexpected conversion counts");
    }
}
