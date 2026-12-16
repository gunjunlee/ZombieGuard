-- Build 42.23 split the keyboard and joypad callbacks. Older mods replace DoTileBuilding.
if not Events.OnDoTileBuilding2 and Events.OnDoTileBuilding_Keyboard then
    Events.OnDoTileBuilding2 = Events.OnDoTileBuilding_Keyboard
end

if ZombieBuddy and ZombieBuddy.LogOverlay then
    ZombieBuddy.LogOverlay.addFilter("[CleanUI] Skipping invalid")
    ZombieBuddy.LogOverlay.addFilter("\" overrides ")
    ZombieBuddy.LogOverlay.addFilter("action was null")
    ZombieBuddy.LogOverlay.addFilter("ATA2Tuning")
    ZombieBuddy.LogOverlay.addFilter("can't find map objects file")
    ZombieBuddy.LogOverlay.addFilter("can't find mod.info in mod dir")
    ZombieBuddy.LogOverlay.addFilter("feedingTrough")
    ZombieBuddy.LogOverlay.addFilter("fmod: FMOD")
    ZombieBuddy.LogOverlay.addFilter("ignoring invalid ItemPicker")
    ZombieBuddy.LogOverlay.addFilter("IngameState.")
    ZombieBuddy.LogOverlay.addFilter("ISExpBar")
    ZombieBuddy.LogOverlay.addFilter("MainScreenState.")
    ZombieBuddy.LogOverlay.addFilter("no room or building")
    ZombieBuddy.LogOverlay.addFilter("no such mesh")
    ZombieBuddy.LogOverlay.addFilter("no such sound")
    ZombieBuddy.LogOverlay.addFilter("no such texture")
    ZombieBuddy.LogOverlay.addFilter("not found in ZONE_MAP")
    ZombieBuddy.LogOverlay.addFilter("OreVein")
    ZombieBuddy.LogOverlay.addFilter("recursive require")
    ZombieBuddy.LogOverlay.addFilter("require(\"")
    ZombieBuddy.LogOverlay.addFilter("setGameSpeed")
    ZombieBuddy.LogOverlay.addFilter("skinningData is null")
    ZombieBuddy.LogOverlay.addFilter("TraitZ ")
end

if ZombieBuddy and ZombieBuddy.getVersion then
    print("[ZombieGuard] " .. ZombieBuddy.getVersion())
else
    print("[ZombieGuard] Close the game and press Play in the ZombieGuard app.")
end
