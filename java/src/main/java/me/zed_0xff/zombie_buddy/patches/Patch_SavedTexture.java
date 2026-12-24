package me.zed_0xff.zombie_buddy.patches;

import me.zed_0xff.zombie_buddy.SavedTexture;
import me.zed_0xff.zombie_buddy.annotations.Patch;
import zombie.ZomboidFileSystem;

@Patch(className = "zombie.core.textures.Texture", methodName = "getSharedTextureInternal")
public class Patch_SavedTexture {
    @Patch.OnEnter
    public static void enter(@Patch.Argument(value = 0, readOnly = false) String name, @Patch.Argument(1) int flags) {
        String key = SavedTexture.key(name);
        if (key != null) {
            String current = ZomboidFileSystem.instance.getAbsolutePath(key);
            if (current != null) name = current;
        }
    }
}
