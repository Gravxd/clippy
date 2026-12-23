local ESX = exports.es_extended:getSharedObject()

-- ESX has no last stand, so the built-in death event covers being downed.
---@type ClippyBridge
return {
    getJob = function()
        return ESX.GetPlayerData().job
    end,
}
