-- Observe the first screen in a fresh session. Never accept or dismiss terms.
Events.OnGameStateEnter.Add(function(state)
    if not instanceof(state, "TermsOfServiceState") then return end
    local frames = 0
    Events.OnPostUIDraw.Add(function()
        if not ISTermsOfServiceUI.instance then return end
        frames = frames + 1
        if frames == 90 then
            print("SZB_RENDER frames=90")
            getCore():quitToDesktop()
        end
    end)
end)
