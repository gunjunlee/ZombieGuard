-- Only run with the generated test profile. Do not change the terms screen.
local input = getFileReader("phase.txt", false)
if not input then return end
local phase = input:readLine()
input:close()
if phase ~= "new" and phase ~= "continue" then return end

local function record(line)
    local out = getFileWriter("result.txt", true, true)
    out:write(line .. "\n")
    out:close()
end

local menu, started, done = false, false, false
local function attempt(fn)
    local ok = pcall(fn)
    if not ok then
        done = true
        record("FAIL")
        getCore():quitToDesktop()
    end
end

Events.OnPostUIDraw.Add(function()
    local screen = MainScreen.instance
    if menu or done or started or not screen or screen.inGame or not screen.bottomPanel or screen.delay > 0 then return end
    menu = true
    attempt(function()
        getCore():setOptionShowSurvivalGuide(false)
        if phase == "continue" then
            assert(screen.hasSaveFiles and screen.latestSaveOption:isVisible())
            record("CONTINUE " .. MainScreen.latestSaveWorld)
            screen.latestSaveOption:onMouseDown(1, 1)
            return
        end
        assert(not screen.hasSaveFiles)
        screen:setDefaultSandboxVars()
        getWorld():setGameMode(GameMode.SANDBOX)
        ActiveMods.getById("currentGame"):copyFrom(ActiveMods.getById("default"))
        doDebugScenarios()
        DebugScenarios.instance:launchScenario({
            name="Save check", startLoc={x=10835,y=10144,z=0},
            setSandbox=function() SandboxVars.Zombies=6 end,
            onStart=function() record("NEW") end
        })
    end)
end)

local function state(player)
    local marker = player:getModData().ZGCheck
    assert(marker and ModData.getOrCreate("ZGCheck").id == marker)
    local items = player:getInventory():getItems()
    for i=0,items:size()-1 do
        local item = items:get(i)
        if item:getFullType() == "Base.Pencil" and item:getModData().ZGCheck == marker then
            record("STATE " .. getWorld():getWorld() .. " " .. marker .. " " .. getGameTime():getWorldAgeHours())
            return
        end
    end
    error("missing marked item")
end

local frames, ticks = 0, 0
Events.OnGameStart.Add(function()
    started = true
    setGameSpeed(1)
end)
Events.OnTick.Add(function()
    if started then ticks = ticks + 1 end
end)
Events.OnPostRender.Add(function()
    local player = getPlayer()
    if not started or done or not player then return end
    frames = frames + 1
    attempt(function()
        if frames == 10 then
            if phase == "new" then
                local marker = "ZG-" .. ZombRand(100000000)
                player:getModData().ZGCheck = marker
                ModData.getOrCreate("ZGCheck").id = marker
                player:getInventory():AddItem("Base.Pencil"):getModData().ZGCheck = marker
            end
            state(player)
        elseif frames >= 180 and ticks >= 100 then
            state(player)
            record("LIVE " .. frames .. " " .. ticks)
            done = true
            MainScreen:quitToDesktop()
        end
    end)
end)
