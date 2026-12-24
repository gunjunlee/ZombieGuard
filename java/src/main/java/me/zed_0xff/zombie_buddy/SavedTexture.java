package me.zed_0xff.zombie_buddy;

import java.nio.file.Path;
import java.util.regex.Pattern;

public final class SavedTexture {
    private static final Pattern MOD_TEXTURE = Pattern.compile(
            "/ZombieBuddy-[a-z0-9]+/fixtures/readonly/mods/[^/]+/(?:[^/]+/)?(media/textures/.+\\.png)\\z",
            Pattern.CASE_INSENSITIVE);

    private static final String HOME = System.getenv("HOME");

    public static String key(String name) {
        return key(name, HOME);
    }

    // InventoryItem saves Texture.getName(). Neither the workspace nor the catalog
    // slot is stable. Only use the game's active media key from the saved name.
    static String key(String name, String home) {
        if (home == null || name == null || name.indexOf("ZombieBuddy-") < 0) return null;
        String path = name.replace('\\', '/');
        if (!path.startsWith("/") && !(path.length() > 2 && path.startsWith(":/", 1))) return null;
        var match = MOD_TEXTURE.matcher(path);
        if (!match.find() || path.contains("..") || path.contains("/./")) return null;
        if (path.startsWith(Path.of(home).resolveSibling("readonly/mods").toString().replace('\\', '/') + "/"))
            return null;
        return match.group(1);
    }
}
