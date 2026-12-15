package me.zed_0xff.zombie_buddy;

import java.util.HashMap;
import java.util.Map;
import java.util.Set;

/**
 * Offline Steam Workshop identifiers and helpers.
 *
 * <p>This fork does not call the Steam Web API or Steam Community pages. Workshop
 * ban status and uploader identity are therefore reported as unknown; URL helpers
 * remain for UI links.
 */
public final class SteamWorkshop {
    public static final String PZ_APP_ID = "108600";
    public static final int DEFAULT_TIMEOUT = 5;

    /** Strongly-typed Steam account id. */
    public static record SteamID64(long value) {
        public SteamID64(String s) { this(Long.parseLong(s)); }
        @Override public String toString() { return Long.toString(value); }
    }

    /** Strongly-typed Steam Workshop item id ({@code publishedfileid}). */
    public static record WorkshopItemID(long value) {}

    public static String authorProfileUrl(SteamID64 steamId) {
        return steamId != null
            ? "https://steamcommunity.com/profiles/" + steamId.value() + "/"
            : "";
    }

    public static String authorWorkshopUrl(SteamID64 steamId) {
        return steamId != null
            ? "https://steamcommunity.com/profiles/" + steamId.value() + "/myworkshopfiles/?appid=" + PZ_APP_ID
            : "";
    }

    public static String workshopItemUrl(WorkshopItemID workshopItemId) {
        return workshopItemId != null
            ? "https://steamcommunity.com/sharedfiles/filedetails/?id=" + workshopItemId.value()
            : "";
    }

    private SteamWorkshop() {}

    /**
     * Ban status info for a Workshop item.
     * {@code status}: true = banned, false = not banned, null = unknown.
     */
    public record BanInfo(Boolean status, String reason) {
        public BanInfo {
            reason = reason != null ? reason : "";
        }

        public boolean statusKnown() {
            return status != null;
        }
    }

    /** Details for a Workshop item. */
    public record ItemDetails(BanInfo ban, SteamID64 creatorSteamId64) {
        /** True only when both ban status and uploader identity were available. */
        public boolean metadataKnown() {
            return ban != null && ban.statusKnown() && creatorSteamId64 != null;
        }
    }

    /**
     * Returns unknown details for the requested Workshop IDs without any network access.
     */
    public static Map<WorkshopItemID, ItemDetails> fetchItemDetails(
        Set<WorkshopItemID> workshopIds
    ) {
        Map<WorkshopItemID, ItemDetails> out = new HashMap<>();
        if (Utils.isBlank(workshopIds)) return out;

        Logger.debug("Steam Workshop network lookup disabled; returning unknown details for " + workshopIds.size() + " mod(s)");
        for (WorkshopItemID id : workshopIds) {
            if (id != null) {
                out.put(id, new ItemDetails(new BanInfo(null, "Steam API disabled (offline)"), null));
            }
        }
        return out;
    }

    /**
     * Get the creator SteamID64 for ZBS verification.
     * @return null if no workshop item or creator unavailable
     */
    public static SteamID64 getUploaderID(
        WorkshopItemID workshopItemId,
        Map<WorkshopItemID, ItemDetails> byId
    ) {
        if (workshopItemId == null) return null;
        ItemDetails d = byId != null ? byId.get(workshopItemId) : null;
        return d != null ? d.creatorSteamId64() : null;
    }

    /** Convert WorkshopItemID to string, or null. */
    public static String idToString(WorkshopItemID wid) {
        return wid != null ? Long.toString(wid.value()) : null;
    }
}
