package me.zed_0xff.zombie_buddy;

import org.junit.jupiter.api.Test;

import java.util.Map;
import java.util.Set;

import static me.zed_0xff.zombie_buddy.SteamWorkshop.WorkshopItemID;
import static org.junit.jupiter.api.Assertions.*;

class SteamWorkshopTest {

    @Test
    void fetchItemDetails_returnsUnknownDetailsWithoutNetwork() {
        WorkshopItemID id = new WorkshopItemID(3709229404L);

        Map<WorkshopItemID, SteamWorkshop.ItemDetails> details =
            SteamWorkshop.fetchItemDetails(Set.of(id));

        assertTrue(details.containsKey(id));
        SteamWorkshop.ItemDetails item = details.get(id);
        assertNotNull(item);
        assertNotNull(item.ban());
        assertNull(item.ban().status());
        assertFalse(item.ban().statusKnown());
        assertNull(item.creatorSteamId64());
        assertFalse(item.metadataKnown());
        assertTrue(item.ban().reason().contains("disabled"));
    }
}
