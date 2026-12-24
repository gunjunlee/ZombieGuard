package me.zed_0xff.zombie_buddy;

import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;

class SavedTextureTest {
    private static final String HOME = "/tmp/ZombieBuddy-New123/fixtures/allowed";
    private static final String OLD = "/tmp/ZombieBuddy-Old123/fixtures/readonly/mods/zg-item-91/";
    private static final String ICON = "media/textures/icons/item_Bag.png";

    @Test
    void ignoresPreviousSlotAndVersion() {
        assertEquals(ICON, SavedTexture.key(OLD + "42.13/" + ICON, HOME));
        assertEquals(ICON, SavedTexture.key(("C:" + OLD + "common/" + ICON).replace('/', '\\'), HOME));
        assertEquals(ICON, SavedTexture.key(OLD + ICON, HOME));
    }

    @Test
    void leavesCurrentAndUnrelatedPathsAlone() {
        for (String name : new String[] {ICON, "Item_Bag", "relative" + OLD + ICON, OLD.replace("Old123", "New123") + ICON,
                "/tmp/Workshop/42/" + ICON, OLD + "42/media/lua/client.png", OLD + "../" + ICON,
                OLD + ICON + "/../../other.png", OLD + ICON + ".bak", OLD.replace("readonly", "allowed") + ICON})
            assertNull(SavedTexture.key(name, HOME), name);
    }
}
