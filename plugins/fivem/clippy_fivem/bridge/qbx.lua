---@type ClippyBridge
return {
    getJob = function()
        return exports.qbx_core:GetPlayerData()?.job
    end,

    getGang = function()
        return exports.qbx_core:GetPlayerData()?.gang
    end,

    onDowned = function(cb)
        AddEventHandler('qbx_medical:client:onPlayerLaststand', function(attacker)
            -- There is no attacker when a downed player logs back in.
            if attacker then cb() end
        end)
    end,
}
