-- Disposable profile only. Exercise the game's selector without accepting terms.
local function record(line)
    local out = getFileWriter("zg-check.txt", true, true)
    out:write(line .. "\n")
    out:close()
end

local function check()
    local file = getFileReader("zg-mode.txt", false)
    local mode = file:readLine()
    file:close()
    local model = ModSelector.Model:new({updateView = function() end})
    model:reloadMods()
    model:filterMods("", "", false, false)
    record("LIST " .. #model.currentMods)
    local sample, base = model.mods.ZGCheckSample, model.mods.ZGCheckBase
    if not sample or not base or sample.name ~= "First priority" or base.name ~= "Test dependency"
        or not model.mods.ZGCheckLocal then error("missing entry or wrong priority") end
    -- A save can need a map before its mod is active in the main menu.
    local saveMods = ActiveMods.getById("ZGSaveCheck")
    saveMods:setModActive("ZGCheckLocal", true)
    local screen = {mapGroups = MapGroups.new()}
    local save = {mapName = "ZG Test Town;Muldraugh, KY", activeMods = saveMods}
    if not LoadGameScreen.checkMapsAvailable(screen, save) or model:isModActive("ZGCheckLocal") then
        error("save map unavailable or its mod was activated")
    end
    if LoadGameScreen.checkMapsAvailable(screen, {mapName = "ZG Missing Town", activeMods = saveMods}) then
        error("accepted a missing map")
    end
    local expected = mode == "loaded" or mode == "disable"
    if model:isModActive("ZGCheckSample") ~= expected or model:isModActive("ZGCheckBase") ~= expected
        or (ZGCheckLoaded == true) ~= expected or (ZGCheckDependency == true) ~= expected then
        error("wrong selection or missing script after reload")
    end
    if mode == "loaded" or mode == "verify" then
        record("PASS " .. mode)
        getCore():quitToDesktop()
        return
    end
    if not ISTermsOfServiceUI.instance then error("missing first screen") end
    local enable = mode == "enable"
    model:forceActivateMods(enable and sample.modInfo or base.modInfo, enable)
    if model:isModActive("ZGCheckSample") ~= enable or model:isModActive("ZGCheckBase") ~= enable then
        error("dependency toggle failed")
    end
    saveModsFile()
    local nextMode = getFileWriter("zg-mode.txt", true, false)
    nextMode:write(enable and "loaded" or "verify")
    nextMode:close()
    record("TOGGLED " .. mode)
    getCore():ResetLua("default", "modsChanged")
end

local frames = 0
Events.OnPostUIDraw.Add(function()
    frames = frames + 1
    if frames ~= 90 then return end
    local ok, err = pcall(check)
    if not ok then record("FAIL " .. tostring(err)) getCore():quitToDesktop() end
end)
