package me.zed_0xff.zombie_buddy;

import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.cert.Certificate;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;
import java.util.jar.Manifest;

/**
 * Legacy self-update API. Self-replacement is disabled in this fork:
 * {@link #performUpdate} and {@link #checkAndUpdateIfNewer} keep their public
 * signatures but never modify files on disk. JAR signature inspection helpers
 * remain available for callers that only need verification.
 */
public final class SelfUpdater {
    private SelfUpdater() {}

    private static final String pendingNewVersion = null;

    public static String getNewVersion() {
        return pendingNewVersion;
    }

    public static String getExclusionReasonSuffix(Path jarPath) {
        if (jarPath == null) {
            return " (null not found)";
        }
        if (!Files.isRegularFile(jarPath)) {
            return " (" + jarPath.toAbsolutePath() + " not found)";
        }

        StringBuilder sb = new StringBuilder();
        Manifest manifest = getJarManifest(jarPath);
        if (manifest != null) {
            String manifestVersion = manifest.getMainAttributes().getValue("Implementation-Version");
            if (manifestVersion != null) {
                sb.append(" (version ").append(manifestVersion).append(")");
            }
        }
        return sb.toString();
    }

    /** Kept for source compatibility; self-replacement is disabled and this is a no-op. */
    public static void performUpdate(Path currentJarPath, Path newJarPath, String newVersion) {
        Logger.warn("Self-update disabled; ignoring request to replace " + currentJarPath
            + " with " + newJarPath + (newVersion != null ? " (version " + newVersion + ")" : ""));
    }

    /** Kept for source compatibility; never checks for or applies updates. */
    public static boolean checkAndUpdateIfNewer(Path jarPath, Path currentJarPath, String currentVersion, int verbosity) {
        return false;
    }

    public static Certificate[] verifyJarAndGetCerts(Path jarPath) throws Exception {
        Manifest mf = getJarManifest(jarPath);
        if (mf == null) {
            return null;
        }

        try (JarFile jar = new JarFile(jarPath.toFile(), true)) {
            Certificate[] signer = null;

            var entries = jar.entries();
            while (entries.hasMoreElements()) {
                JarEntry e = entries.nextElement();
                if (e.isDirectory()) continue;

                try (InputStream is = jar.getInputStream(e)) {
                    is.readAllBytes();
                }

                String name = e.getName();
                boolean isMeta = name.startsWith("META-INF/");
                Certificate[] certs = e.getCertificates();
                if (certs == null || certs.length == 0) {
                    if (!isMeta) {
                        throw new SecurityException("Unsigned entry: " + name);
                    }
                } else if (signer == null) {
                    signer = certs;
                }
            }

            if (signer == null) {
                throw new SecurityException("No signed entries found");
            }

            return signer;
        }
    }

    public static Manifest getJarManifest(Path jarPath) {
        if (jarPath == null) {
            return null;
        }
        try (JarFile jar = new JarFile(jarPath.toFile(), true)) {
            return jar.getManifest();
        } catch (Exception e) {
            Logger.error("Error getting JAR manifest: " + e);
            return null;
        }
    }
}
